//! The document editor (`BookGrid.svelte`'s modal): the reader's title, the author chips and the cover
//! choice, in one dialog with two groups and two saves (R16, R31, R32).
//!
//! The drafts the reader is building and the values the store already holds are kept apart, so "is
//! there something to save" has an answer (R18). Every rule — what a chip is, what a page field means,
//! whether two page fields are the same cover — comes from `mirk-library-model`; this module holds the
//! draft and states what the dialog says.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, img, point, prelude::*, px, svg, AnchoredPositionMode, AnyElement,
    App, Entity, FocusHandle, IntoElement, MouseButton, ObjectFit, ScrollHandle, SharedString,
    Window,
};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    add_author_chip, author_choices, author_editor, cover_editor, cover_page_from_input,
    cover_page_text, editor_entry, remove_author_chip, same_cover_page, title_editor,
    CoverPageChoice, CoverSource, LibraryEntry,
};

use crate::actions::StrAction;
use crate::covers::CoverCache;
use crate::library_screen::WindowAction;
use crate::modal::{Modal, ModalSize};
use crate::popover::{self, PopoverKey};
use crate::text_input::{
    self, FieldInput, FieldKey, FieldKeyAction, FieldLink, FieldPointerAction, FieldState,
};
use crate::theme;

const ICON_CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");
const ICON_CANCEL: &[u8] = include_bytes!("../assets/icons/close.svg");
const ICON_TRASH: &[u8] = include_bytes!("../assets/icons/trash.svg");
const ICON_UNDO: &[u8] = include_bytes!("../assets/icons/undo.svg");
const ICON_IMAGE: &[u8] = include_bytes!("../assets/icons/image.svg");

/// The editor's drafts and the values the store holds, with no window in them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditorState {
    /// The entry the editor opened on, kept as the fallback when the listing no longer names it.
    pub opened: LibraryEntry,
    /// The title field's draft.
    pub draft: String,
    /// The title field's caret and selection (T15).
    pub draft_edit: FieldState,
    /// The author chips, in the reader's order.
    pub author_chips: Vec<String>,
    /// The field where the next author arrives; not the value, so it is empty between names.
    pub author_input: String,
    /// The author field's caret and selection (T15).
    pub author_edit: FieldState,
    /// The cover page field's draft, one-based.
    pub cover_page_draft: String,
    /// The cover page field's caret and selection (T15).
    pub cover_page_edit: FieldState,
    /// Whether the document has an image of the reader's to remove.
    pub cover_has_image: bool,
    /// Whether that image is the cover in force (R19).
    pub cover_is_image: bool,
    /// The title the store holds, what Save is compared against (R18).
    pub saved_title: String,
    /// The chips the store holds.
    pub saved_chips: Vec<String>,
    /// The cover page the store holds, as the field spells it.
    pub saved_page: String,
    /// The title group's error sentence, if the last attempt failed.
    pub title_error: Option<String>,
    /// The cover group's error sentence.
    pub cover_error: Option<String>,
    /// Whether the author field's list of offered names is open.
    pub suggestions_open: bool,
    /// The offered name the arrow keys are on, or `-1` for none.
    pub highlighted: i64,
    /// Whether the restore confirmation is open over the editor.
    pub restore_open: bool,
    /// Whether saving the editor writes the changes into the PDF file (S1).
    pub write_to_file: bool,
    /// Whether the document has stored original file metadata and hashes (S4).
    pub has_file_original: bool,
    /// Whether the file-revert confirmation is open over the editor.
    pub file_revert_open: bool,
    /// Whether the discard-and-close confirmation is open over the editor.
    pub close_confirm_open: bool,
}

impl EditorState {
    /// Seeds the editor from the current listing entry rather than the card's snapshot (R32).
    pub fn seed(entries: &[LibraryEntry], opened: &LibraryEntry) -> Self {
        let current = editor_entry(entries, opened);
        let title = title_editor(current);
        let authors = author_editor(current);
        let cover = cover_editor(current);
        let mut state = Self {
            opened: current.clone(),
            draft: title.value.clone(),
            draft_edit: FieldState::new(),
            author_chips: authors.chips.clone(),
            author_input: String::new(),
            author_edit: FieldState::new(),
            cover_page_draft: cover.page.clone(),
            cover_page_edit: FieldState::new(),
            cover_has_image: cover.has_image,
            cover_is_image: cover.source == CoverSource::Image,
            saved_title: title.value,
            saved_chips: authors.chips,
            saved_page: cover.page,
            title_error: None,
            cover_error: None,
            suggestions_open: false,
            highlighted: -1,
            restore_open: false,
            write_to_file: false,
            has_file_original: false,
            file_revert_open: false,
            close_confirm_open: false,
        };
        // A field that opens with text already in it takes the caret after it, so typing appends.
        state.draft_edit.jump_to_end(&state.draft);
        state.cover_page_edit.jump_to_end(&state.cover_page_draft);
        state
    }

    /// The document the editor is about.
    pub fn id(&self) -> i64 {
        self.opened.id
    }

    /// The entry the editor shows: the current listing row when it is there, the opened one otherwise.
    pub fn shown<'a>(&'a self, entries: &'a [LibraryEntry]) -> &'a LibraryEntry {
        editor_entry(entries, &self.opened)
    }

    /// Whether the editor holds changes that closing would lose: unsaved text or cover page
    /// drafts, including a typed-but-not-added author.
    pub fn has_unsaved_changes(&self) -> bool {
        self.text_dirty() || !same_cover_page(Some(&self.cover_page_draft), Some(&self.saved_page))
    }

    /// Whether the text group has something to save or discard (R18).
    pub fn text_dirty(&self) -> bool {
        self.draft != self.saved_title
            || self.author_chips != self.saved_chips
            || !self.author_input.trim().is_empty()
    }

    /// Whether the cover group has something to save (R19, R20).
    #[cfg(test)]
    pub fn cover_dirty(&self) -> bool {
        !same_cover_page(Some(&self.cover_page_draft), Some(&self.saved_page))
            || self.cover_is_image
    }

    /// The names the author field offers while the reader types (R16).
    pub fn choices(&self, known: &[String]) -> Vec<String> {
        author_choices(known, &self.author_input, &self.author_chips)
    }

    /// Adds one name to the chips; only an accepted name clears the field.
    pub fn add_author(&mut self, name: &str) {
        let result = add_author_chip(&self.author_chips, name);
        if result.added {
            self.author_chips = result.chips;
            self.author_input.clear();
            self.author_edit.reset();
        }
    }

    /// Takes one offered name: adds it as a chip and leaves the list unhighlighted.
    pub fn pick_author(&mut self, name: &str) {
        self.add_author(name);
        self.highlighted = -1;
    }

    /// Removes one chip, keeping the rest in order.
    pub fn remove_author(&mut self, name: &str) {
        self.author_chips = remove_author_chip(&self.author_chips, name);
    }

    /// What one keystroke in the author field does; Enter adds a name and never saves the form.
    pub fn author_key(&mut self, key: &FieldKey, known: &[String]) {
        match key {
            FieldKey::Up | FieldKey::Down => {
                let up = key == &FieldKey::Up;
                let count = self.choices(known).len();
                let open = self.suggestions_open && count > 0;
                if !up {
                    self.suggestions_open = true;
                }
                let current = (open && self.highlighted >= 0).then_some(self.highlighted as usize);
                let arrow = if up { PopoverKey::Up } else { PopoverKey::Down };
                self.highlighted = if up && !open {
                    -1
                } else {
                    popover::step(current, count, arrow)
                        .map(|index| index as i64)
                        .unwrap_or(-1)
                };
            }
            FieldKey::Escape => {
                self.suggestions_open = false;
                self.highlighted = -1;
            }
            FieldKey::Enter => {
                let choices = self.choices(known);
                let open = self.suggestions_open && !choices.is_empty();
                let choice = if open && self.highlighted >= 0 {
                    choices.get(self.highlighted as usize).cloned()
                } else {
                    None
                };
                match choice {
                    Some(name) => self.pick_author(&name),
                    None => {
                        let typed = self.author_input.clone();
                        self.add_author(&typed);
                    }
                }
                self.suggestions_open = true;
            }
            FieldKey::Insert(_)
            | FieldKey::Backspace
            | FieldKey::Delete
            | FieldKey::Left
            | FieldKey::Right
            | FieldKey::SelectLeft
            | FieldKey::SelectRight
            | FieldKey::Home
            | FieldKey::End
            | FieldKey::SelectHome
            | FieldKey::SelectEnd
            | FieldKey::SelectAll => {
                self.author_edit.apply(&mut self.author_input, key);
            }
            FieldKey::Copy | FieldKey::Cut | FieldKey::Paste | FieldKey::None => {}
        }
    }

    /// What one keystroke in the title field does.
    pub fn title_key(&mut self, key: &FieldKey) {
        self.draft_edit.apply(&mut self.draft, key);
    }

    /// What one keystroke in the cover page field does.
    pub fn page_key(&mut self, key: &FieldKey) {
        self.cover_page_edit.apply(&mut self.cover_page_draft, key);
    }

    /// The title and chips to send, or `None` when the title is blank, with the sentence set.
    pub fn title_to_save(&mut self, t: &Translate) -> Option<(String, Vec<String>)> {
        let value = self.draft.trim().to_string();
        if value.is_empty() {
            self.title_error = Some(t.get("card.titleBlank"));
            return None;
        }
        Some((value, self.author_chips.clone()))
    }

    /// Records a title the store accepted, moving the baseline (R18).
    pub fn accept_title(&mut self, title: String) {
        self.saved_title = title;
        self.saved_chips = self.author_chips.clone();
        // Guardar keeps the editor open, but the author suggestions were a typing affordance,
        // never a result of saving.
        self.dismiss_suggestions();
    }

    /// Closes the author suggestions while leaving the typed name and the editor untouched.
    pub fn dismiss_suggestions(&mut self) {
        self.suggestions_open = false;
        self.highlighted = -1;
    }

    /// Flips the opt-in that writes saved changes into the PDF file (S1).
    pub fn toggle_write_to_file(&mut self) {
        self.write_to_file = !self.write_to_file;
    }

    /// Puts the text group's draft back to what the store holds, keeping the editor open (test helper).
    #[cfg(test)]
    pub fn discard_text(&mut self) {
        self.draft = self.saved_title.clone();
        self.draft_edit.jump_to_end(&self.draft);
        self.author_chips = self.saved_chips.clone();
        self.author_input.clear();
        self.author_edit.reset();
        self.title_error = None;
        self.suggestions_open = false;
    }

    /// The page choice the cover page field means, or `None` when it is refused, with the sentence set.
    pub fn cover_page_choice(&mut self, t: &Translate) -> Option<Option<u32>> {
        match cover_page_from_input(Some(&self.cover_page_draft)) {
            CoverPageChoice::Page(page) => Some(page),
            CoverPageChoice::Invalid => {
                self.cover_error = Some(t.get("card.coverPageInvalid"));
                None
            }
        }
    }

    /// Records the page the store accepted, in the field's canonical spelling (R20).
    pub fn accept_cover_page(&mut self, page: Option<u32>) {
        let accepted = cover_page_text(page);
        self.saved_page = accepted.clone();
        self.cover_page_draft = accepted;
        self.cover_page_edit.jump_to_end(&self.cover_page_draft);
        self.cover_is_image = false;
    }

    /// Records what a cover image action left behind.
    pub fn accept_cover_image(&mut self, has: bool, active: bool) {
        self.cover_has_image = has;
        self.cover_is_image = active;
    }

    /// Records what the native image chooser left behind (`choose_cover_image`, R32).
    ///
    /// Cancelling is a normal answer: the modal stays open, no error stands and nothing else changes.
    /// A chosen image was already installed by the caller, so the editor shows it as the cover in force
    /// without choosing the file again; a failure keeps its sentence on the cover group.
    pub fn finish_cover_image(&mut self, outcome: Result<bool, String>) {
        match outcome {
            // Cancelling: the modal stays open, nothing became the cover and no error stands.
            Ok(false) => {}
            // The image was installed by the caller, so it is the cover in force now.
            Ok(true) => self.accept_cover_image(true, true),
            Err(message) => {
                self.cover_error = Some(message);
                return;
            }
        }
        self.cover_error = None;
    }

    /// The sentence that says what the cover IS before saying how to change it (R18).
    #[cfg(test)]
    pub fn cover_current_line(&self, t: &Translate) -> String {
        if self.cover_is_image {
            return t.get("card.coverCurrentImage");
        }
        let saved = self.saved_page.trim();
        let page = if saved.is_empty() { "1" } else { saved };
        t.with("card.coverCurrentPage", &[("page", page)])
    }
}

/// How the editor's three text fields reach the state the shell edits (T15).
pub struct EditorLinks {
    /// The title field's text-input adapter.
    pub title: FieldLink,
    /// The author field's text-input adapter.
    pub author: FieldLink,
    /// The cover page field's text-input adapter.
    pub page: FieldLink,
}

/// The editor as the shell holds it: the state, its fields' focus handles and their input adapters.
pub struct Editor {
    /// The drafts and the store's baselines.
    pub state: EditorState,
    /// The dialog's own focus handle, so Escape reaches it.
    pub modal_focus: FocusHandle,
    /// The restore confirmation's focus handle.
    pub restore_focus: FocusHandle,
    /// The file-revert confirmation's focus handle.
    pub file_revert_focus: FocusHandle,
    /// The discard-and-close confirmation's focus handle.
    pub close_confirm_focus: FocusHandle,
    /// The title field's focus handle.
    pub title_focus: FocusHandle,
    /// The author field's focus handle.
    pub author_focus: FocusHandle,
    /// The cover page field's focus handle.
    pub page_focus: FocusHandle,
    /// The title field's text-input adapter (T15).
    pub title_input: Entity<FieldInput>,
    /// The author field's text-input adapter (T15).
    pub author_input_field: Entity<FieldInput>,
    /// The cover page field's text-input adapter (T15).
    pub page_input: Entity<FieldInput>,
    /// Keeps the highlighted offered name scrolled into view (T15).
    pub choices_scroll: ScrollHandle,
}

impl Editor {
    /// Opens the editor for one card, seeding from the current listing entry.
    pub fn open(
        entries: &[LibraryEntry],
        opened: &LibraryEntry,
        file_modified: bool,
        cx: &mut App,
        links: EditorLinks,
    ) -> Self {
        let title_focus = cx.focus_handle();
        let author_focus = cx.focus_handle();
        let page_focus = cx.focus_handle();
        let title_input = cx.new(|_| FieldInput::new(links.title, title_focus.clone()));
        let author_input_field = cx.new(|_| FieldInput::new(links.author, author_focus.clone()));
        let page_input = cx.new(|_| FieldInput::new(links.page, page_focus.clone()));
        let mut state = EditorState::seed(entries, opened);
        state.has_file_original = file_modified;
        Self {
            state,
            modal_focus: cx.focus_handle(),
            restore_focus: cx.focus_handle(),
            file_revert_focus: cx.focus_handle(),
            close_confirm_focus: cx.focus_handle(),
            title_focus,
            author_focus,
            page_focus,
            title_input,
            author_input_field,
            page_input,
            choices_scroll: ScrollHandle::new(),
        }
    }

    /// What one keystroke in the author field does, keeping the highlighted name in view (T15).
    pub fn author_key(&mut self, key: &FieldKey, known: &[String]) {
        self.state.author_key(key, known);
        if self.state.suggestions_open && self.state.highlighted >= 0 {
            self.choices_scroll
                .scroll_to_item(self.state.highlighted as usize);
        }
    }
}

/// What the editor's controls do in the shell.
pub struct EditorActions {
    /// Closes the editor, or asks before discarding unsaved edits.
    pub close: WindowAction,
    /// Focuses the title field.
    pub title_focus: WindowAction,
    /// One keystroke in the title field.
    pub title_key: FieldKeyAction,
    /// One pointer gesture in the title field.
    pub title_pointer: FieldPointerAction,
    /// Saves the title and the chips in one command.
    pub save_title: WindowAction,
    /// Dismisses the discard-and-close confirmation.
    pub cancel_close: WindowAction,
    /// Confirms closing the editor, discarding unsaved edits.
    pub confirm_close: WindowAction,
    /// Asks before restoring the document's own title.
    pub ask_restore: WindowAction,
    /// Dismisses the restore confirmation.
    pub cancel_restore: WindowAction,
    /// Confirms the restore.
    pub confirm_restore: WindowAction,
    /// Flips the opt-in that writes saved changes into the PDF file (S1).
    pub toggle_write_to_file: WindowAction,
    /// Asks before reverting the changes written into the PDF file (S4).
    pub ask_revert_file: WindowAction,
    /// Dismisses the file-revert confirmation.
    pub cancel_revert_file: WindowAction,
    /// Confirms the file revert.
    pub confirm_revert_file: WindowAction,
    /// Focuses the author field and opens its list.
    pub author_focus: WindowAction,
    /// One keystroke in the author field.
    pub author_key: FieldKeyAction,
    /// One pointer gesture in the author field.
    pub author_pointer: FieldPointerAction,
    /// Adds one offered name from the list.
    pub pick_author: StrAction,
    /// Closes the author suggestions after a click outside the author field.
    pub dismiss_suggestions: WindowAction,
    /// Removes one chip.
    pub remove_author: StrAction,
    /// Focuses the cover page field.
    pub page_focus: WindowAction,
    /// One keystroke in the cover page field.
    pub page_key: FieldKeyAction,
    /// One pointer gesture in the cover page field.
    pub page_pointer: FieldPointerAction,
    /// Saves the cover page.
    pub save_page: WindowAction,
    /// Brings the stored image back as the cover.
    pub use_image: WindowAction,
    /// Opens the native image chooser and installs the image the reader picks (R32).
    pub choose_image: WindowAction,
    /// Removes the stored image.
    pub remove_image: WindowAction,
}

/// The width the editor's dialog takes at one measured window width.
///
/// The dialog caps at [`ModalSize::Wide`] (544 px) and the backdrop pads both sides by 16 px, so the
/// dialog is the window less the backdrop, up to the cap.
pub fn dialog_width(window_width: Option<f64>) -> f32 {
    let window = window_width.unwrap_or(634.0).max(0.0) as f32;
    let backdrop = (window - 2.0 * theme::space_4().as_f32()).max(0.0);
    backdrop.min(ModalSize::Wide.max_width())
}

/// Whether the artboard's compact sheet layout applies (window 510 px or narrower).
pub fn sheet_is_stacked(window_width: Option<f64>) -> bool {
    window_width.unwrap_or(634.0) <= 510.0
}

/// The width of the metadata column inside the dialog at one measured window width.
///
/// The wide sheet is a 152 px cover plus a 24 px gap inside 24 px padding; the compact sheet stacks
/// the cover over the metadata inside 16 px padding.
pub fn dialog_content_width(window_width: Option<f64>) -> f32 {
    let width = dialog_width(window_width);
    if sheet_is_stacked(window_width) {
        (width - 2.0 * theme::space_4().as_f32()).max(0.0)
    } else {
        let inner = (width - 2.0 * theme::space_6().as_f32()).max(0.0);
        (inner - 152.0 - theme::space_6().as_f32()).max(0.0)
    }
}

/// The shell state the editor's modals draw from for one frame.
pub struct ModalsView<'a> {
    pub editor: &'a Editor,
    pub entries: &'a [LibraryEntry],
    pub known_authors: &'a [String],
    pub covers: &'a CoverCache,
    pub window_width: Option<f64>,
    pub t: Translate,
    pub actions: &'a EditorActions,
    pub window: &'a Window,
}

/// The dialogs the editor draws, in painting order: the form, and the restore confirmation over it
/// when the reader asked for one.
pub fn modals(view: ModalsView<'_>) -> Vec<AnyElement> {
    let ModalsView {
        editor,
        entries,
        known_authors,
        covers,
        window_width,
        t,
        actions,
        window,
    } = view;
    let state = &editor.state;
    let shown = state.shown(entries);
    let title = title_editor(shown);
    let authors = author_editor(shown);
    let content_width = dialog_content_width(window_width);
    let stacked = sheet_is_stacked(window_width);
    let viewport_height = window.viewport_size().height.to_f64();
    let max_height_f32 = ((viewport_height - 32.0).max(2.0)) as f32;
    let max_height = px(max_height_f32);
    let content_max_height = px(max_height_f32 - 2.0);

    let modal = Modal::new(
        "document-editor",
        t.get("card.documentEditor"),
        ModalSize::Wide,
        editor.modal_focus.clone(),
    );

    let header_pad = if stacked {
        theme::space_4()
    } else {
        theme::space_6()
    };
    let close = actions.close.clone();
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::space_2())
        .w_full()
        .flex_none()
        .px(header_pad)
        .pt(header_pad)
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(theme::display())
                .line_height(px(34.5))
                .text_color(theme::fg())
                .child(SharedString::from(t.get("card.documentEditor"))),
        )
        .child(
            div()
                .id("editor-close")
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded(theme::r_sm())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .aria_label(SharedString::from(t.get("card.editorClose")))
                .on_click(move |_event, window, cx| close(window, cx))
                .child(
                    svg()
                        .data(ICON_CANCEL)
                        .size(px(20.0))
                        .text_color(theme::fg_muted()),
                ),
        );

    // ---- the text group: title and authors, committed together (R16, R31, R42) ----
    let title_label_key = if title.yours {
        "card.titleLabelYours"
    } else {
        "card.titleLabel"
    };
    let title_label = t.get(title_label_key);
    let title_focused = editor.title_focus.is_focused(window);
    let title_field = text_input::render_field(
        SharedString::from("editor-title"),
        &state.draft,
        &state.draft_edit,
        &editor.title_input,
        None,
        SharedString::from(title_label.clone()),
        &editor.title_focus,
        title_focused,
        text_input::FieldLook::Standard,
        actions.title_focus.clone(),
        actions.title_key.clone(),
        actions.title_pointer.clone(),
    )
    .w_full()
    .h(px(40.0))
    .px(px(12.0))
    .rounded(theme::r_md())
    .bg(theme::surface_1())
    .border_color(if title_focused {
        theme::line_focus()
    } else {
        theme::line_strong()
    })
    .text_size(theme::text_base());
    let mut title_block = div()
        .flex()
        .flex_col()
        .gap(theme::space_2())
        .child(field_label(title_label))
        .child(title_field);
    if let Some(error) = state.title_error.clone() {
        title_block = title_block.child(alert_line(error));
    }

    // The author chips ARE the value (R42/U30): the field below only says how the next one gets in.
    let author_label_key = if authors.yours {
        "card.authorLabelYours"
    } else {
        "card.authorLabel"
    };
    let author_focused = editor.author_focus.is_focused(window);
    let mut authors_field = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(theme::space_2())
        .px(theme::space_2())
        .py(px(6.0))
        .min_h(px(40.0))
        .w_full()
        .border_1()
        .border_color(if author_focused {
            theme::line_focus()
        } else {
            theme::line_strong()
        })
        .rounded(theme::r_md())
        .bg(theme::surface_1());
    for (index, name) in state.author_chips.iter().enumerate() {
        let remove = actions.remove_author.clone();
        let remove_name = name.clone();
        let remove_label = t.with("card.authorRemove", &[("author", name)]);
        authors_field = authors_field.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::space_1())
                .pl(px(10.0))
                .pr(px(2.0))
                .py(px(1.0))
                .rounded_full()
                .bg(theme::surface_3())
                .text_size(theme::text_sm())
                .text_color(theme::fg())
                .child(SharedString::from(name.clone()))
                .child(
                    div()
                        .id(SharedString::from(format!("editor-chip-remove-{index}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(24.0))
                        .rounded_full()
                        .text_color(theme::fg_muted())
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                        .aria_label(SharedString::from(remove_label))
                        .on_click(move |_event, window, cx| remove(&remove_name, window, cx))
                        .child(
                            svg()
                                .data(ICON_CANCEL)
                                .size(px(13.0))
                                .text_color(theme::fg_muted()),
                        ),
                ),
        );
    }
    let author_placeholder = t.get("card.authorAddPlaceholder");
    let author_field = text_input::render_field(
        SharedString::from("editor-author"),
        &state.author_input,
        &state.author_edit,
        &editor.author_input_field,
        Some(&author_placeholder),
        SharedString::from(t.get("card.authorAdd")),
        &editor.author_focus,
        author_focused,
        text_input::FieldLook::Standard,
        actions.author_focus.clone(),
        actions.author_key.clone(),
        actions.author_pointer.clone(),
    )
    .flex_1()
    .min_w(px(100.0))
    .h(px(26.0))
    .px(px(2.0))
    .border_0()
    .rounded(px(0.0))
    .bg(gpui::transparent_black())
    .text_size(theme::text_sm());
    authors_field = authors_field.child(author_field);

    let mut combobox = div()
        .relative()
        .w_full()
        .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
            cx.stop_propagation()
        })
        .child(authors_field);
    let choices = state.choices(known_authors);
    if state.suggestions_open
        && !choices.is_empty()
        && !state.restore_open
        && !state.file_revert_open
        && !state.close_confirm_open
    {
        let mut list = div()
            .id("editor-author-choices")
            .flex()
            .flex_col()
            .gap(px(1.6))
            .p(px(3.2))
            .w(px(content_width))
            .max_h(px(144.0))
            .overflow_y_scroll()
            .track_scroll(&editor.choices_scroll)
            .border_1()
            .border_color(theme::glass_border())
            .rounded(theme::r_md())
            .bg(theme::menu_bg())
            .shadow(theme::menu_shadow())
            .occlude();
        for (index, choice) in choices.iter().enumerate() {
            let pick = actions.pick_author.clone();
            let name = choice.clone();
            let highlighted = index as i64 == state.highlighted;
            let mut row = div()
                .id(SharedString::from(format!("editor-author-choice-{index}")))
                .px(px(8.8))
                .py(px(5.6))
                .rounded(theme::r_xs())
                .text_size(theme::text_sm())
                .text_color(theme::fg())
                .cursor_pointer()
                .aria_selected(highlighted)
                .hover(|style| style.bg(theme::menu_row_hover()))
                .on_click(move |_event, window, cx| pick(&name, window, cx))
                .child(SharedString::from(choice.clone()));
            if highlighted {
                row = row.bg(theme::menu_row_hover());
            }
            list = list.child(row);
        }
        combobox = combobox.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(0.0), px(4.0)))
                .snap_to_window_with_margin(px(8.0))
                .child(list),
        ));
    }

    let author_block = div()
        .flex()
        .flex_col()
        .gap(theme::space_2())
        .child(field_label(t.get(author_label_key)))
        .child(combobox);

    // ---- the cover group (R32) ----
    let preview: AnyElement = match covers.path(shown) {
        Some(path) => img(path)
            .w_full()
            .h_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .h_full()
            .text_size(theme::text_xs())
            .text_color(theme::fg_subtle())
            .text_center()
            .child(SharedString::from(t.get("card.cover")))
            .into_any_element(),
    };
    let figure_width = if stacked { 112.0 } else { 152.0 };
    let caption = match shown.pages {
        Some(pages) => {
            let count = pages.to_string();
            t.with("card.coverPages", &[("count", count.as_str())])
        }
        None => t.get("card.coverFormat"),
    };
    let figure = div()
        .flex()
        .flex_col()
        .items_center()
        .flex_none()
        .w(px(figure_width))
        .child(
            div()
                .id("editor-cover-preview")
                .w_full()
                .aspect_ratio(2.0 / 3.0)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_xs())
                .bg(theme::surface_1())
                .aria_label(SharedString::from(t.get("card.coverPreview")))
                .child(preview),
        )
        .child(
            div()
                .mt(theme::space_3())
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(caption)),
        );

    let page_active = !state.cover_is_image;
    let image_active = state.cover_is_image;
    let page_segment_click = if page_active {
        actions.page_focus.clone()
    } else {
        actions.save_page.clone()
    };
    let image_segment_click: WindowAction = if image_active {
        Rc::new(|_: &mut Window, _: &mut App| {})
    } else if state.cover_has_image {
        actions.use_image.clone()
    } else {
        actions.choose_image.clone()
    };
    let source_options = div()
        .id("editor-cover-source")
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::space_1())
        .p(px(3.0))
        .min_h(px(40.0))
        .w_full()
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_md())
        .bg(theme::glass())
        .child(source_segment(
            "editor-cover-source-page",
            t.get("card.coverPageSection"),
            page_active,
            page_segment_click,
        ))
        .child(source_segment(
            "editor-cover-source-image",
            t.get("card.coverImageSection"),
            image_active,
            image_segment_click,
        ));
    let mut cover_section = div()
        .flex()
        .flex_col()
        .child(
            div()
                .mb(theme::space_2())
                .child(field_label(t.get("card.coverEditor"))),
        )
        .child(source_options);
    if let Some(error) = state.cover_error.clone() {
        cover_section = cover_section.child(div().mt(theme::space_2()).child(alert_line(error)));
    }

    if page_active {
        let page_label = t.get("card.coverPageLabel");
        let page_focused = editor.page_focus.is_focused(window);
        let page_field = text_input::render_field(
            SharedString::from("editor-cover-page"),
            &state.cover_page_draft,
            &state.cover_page_edit,
            &editor.page_input,
            None,
            SharedString::from(page_label.clone()),
            &editor.page_focus,
            page_focused,
            text_input::FieldLook::Standard,
            actions.page_focus.clone(),
            actions.page_key.clone(),
            actions.page_pointer.clone(),
        )
        .flex_none()
        .w(px(64.0))
        .h(px(32.0))
        .px(px(8.0))
        .rounded(theme::r_md())
        .bg(theme::surface_1())
        .border_color(if page_focused {
            theme::line_focus()
        } else {
            theme::line_strong()
        })
        .text_size(theme::text_sm());
        let mut page_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::space_2())
            .child(
                div()
                    .text_size(theme::text_sm())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(page_label)),
            )
            .child(page_field);
        if let Some(total) = shown.pages {
            let total_text = total.to_string();
            page_row = page_row.child(
                div()
                    .text_size(theme::text_sm())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.with(
                        "card.coverPageTotal",
                        &[("total", total_text.as_str())],
                    ))),
            );
        }
        let mut page_control = div()
            .flex()
            .flex_col()
            .gap(theme::space_2())
            .mt(theme::space_3())
            .child(page_row);
        let page_dirty = !same_cover_page(Some(&state.cover_page_draft), Some(&state.saved_page));
        if page_dirty || state.cover_has_image {
            let mut page_actions = div().flex().flex_row().flex_wrap().gap(theme::space_2());
            if page_dirty {
                page_actions = page_actions.child(action_button(
                    "editor-save-cover-page",
                    t.get("card.coverPageSave"),
                    ICON_CHECK,
                    ActionKind::Secondary,
                    actions.save_page.clone(),
                ));
            }
            if state.cover_has_image {
                page_actions = page_actions.child(action_button(
                    "editor-use-cover-image",
                    t.get("card.coverUseImage"),
                    ICON_CHECK,
                    ActionKind::Secondary,
                    actions.use_image.clone(),
                ));
            }
            page_control = page_control.child(page_actions);
        }
        cover_section = cover_section.child(page_control);
    } else {
        let mut image_control = div()
            .flex()
            .flex_col()
            .gap(theme::space_2())
            .mt(theme::space_3())
            .child(upload_button(
                "editor-choose-cover-image",
                t.get("card.coverChooseImage"),
                actions.choose_image.clone(),
            ));
        if state.cover_has_image {
            image_control = image_control.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(theme::space_2())
                    .child(action_button(
                        "editor-remove-cover-image",
                        t.get("card.coverRemoveImage"),
                        ICON_TRASH,
                        ActionKind::Danger,
                        actions.remove_image.clone(),
                    )),
            );
        }
        cover_section = cover_section.child(image_control);
    }

    let mut metadata = div().flex().flex_col().gap(px(20.0));
    metadata = if stacked {
        metadata.w_full()
    } else {
        metadata.flex_1().min_w(px(0.0))
    };
    // ---- opt-in write into the PDF file (S1) ----
    let toggle_write_to_file = actions.toggle_write_to_file.clone();
    let write_checked = state.write_to_file;
    let mut write_checkbox = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .border_1()
        .border_color(if write_checked {
            theme::brand_mid()
        } else {
            theme::line_strong()
        })
        .rounded(theme::r_xs())
        .bg(if write_checked {
            theme::brand_mid()
        } else {
            theme::surface_2()
        });
    if write_checked {
        write_checkbox = write_checkbox.child(
            svg()
                .data(ICON_CHECK)
                .size(px(12.0))
                .text_color(theme::fg_on_loud()),
        );
    }
    let file_write_section = div()
        .id("editor-write-file")
        .flex()
        .flex_col()
        .gap(theme::space_2())
        .p(theme::space_3())
        .border_1()
        .border_color(if write_checked {
            theme::brand_mid()
        } else {
            theme::line()
        })
        .rounded(theme::r_sm())
        .bg(theme::surface_1())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()))
        .aria_label(SharedString::from(t.get("card.fileWriteLabel")))
        .aria_selected(write_checked)
        .on_click(move |_event, window, cx| toggle_write_to_file(window, cx))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::space_2())
                .child(write_checkbox)
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .text_color(theme::fg())
                        .child(SharedString::from(t.get("card.fileWriteLabel"))),
                ),
        )
        .child(
            div()
                .pl(px(26.0))
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("card.fileWriteHint"))),
        );
    let file_write_section = if state.has_file_original {
        file_write_section.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                    cx.stop_propagation()
                })
                .child(quiet_action_button(
                    "editor-revert-file",
                    t.get("card.fileRevert"),
                    ICON_UNDO,
                    actions.ask_revert_file.clone(),
                )),
        )
    } else {
        file_write_section
    };
    let metadata = metadata
        .child(title_block)
        .child(author_block)
        .child(cover_section)
        .child(file_write_section);

    let sheet = if stacked {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::space_4())
            .p(theme::space_4())
    } else {
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(theme::space_6())
            .p(theme::space_6())
    };
    let sheet = sheet.child(figure).child(metadata);

    let footer_pad = if stacked {
        theme::space_4()
    } else {
        theme::space_6()
    };
    let mut footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::space_2())
        .w_full()
        .flex_none()
        .border_t_1()
        .border_color(theme::line())
        .px(footer_pad)
        .py(theme::space_4());
    let mut quiet_actions = div().flex().flex_row().items_center().gap(theme::space_1());
    if title.yours {
        quiet_actions = quiet_actions.child(quiet_action_button(
            "editor-restore",
            t.get("card.titleRestore"),
            ICON_UNDO,
            actions.ask_restore.clone(),
        ));
    }
    let mut footer_actions = div().flex().flex_row().items_center().gap(theme::space_2());
    footer_actions = footer_actions.child(footer_button(
        "editor-discard-text",
        t.get("card.titleCancel"),
        ICON_CANCEL,
        false,
        actions.close.clone(),
    ));
    if state.text_dirty() {
        footer_actions = footer_actions.child(footer_button(
            "editor-save-text",
            t.get("card.titleSave"),
            ICON_CHECK,
            true,
            actions.save_title.clone(),
        ));
    }
    footer = footer
        .justify_between()
        .child(quiet_actions)
        .child(footer_actions);

    let body = div()
        .id("document-editor-body")
        .flex_auto()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .child(sheet);
    let dismiss_suggestions = actions.dismiss_suggestions.clone();
    let content = div()
        .flex()
        .flex_col()
        .w_full()
        .max_h(content_max_height)
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            dismiss_suggestions(window, cx);
        })
        .child(header)
        .child(body)
        .child(footer);

    let close_editor = actions.close.clone();
    let mut rendered = vec![modal
        .render_frame(
            move |window, cx| close_editor(window, cx),
            Some(max_height),
            content,
        )
        .into_any_element()];

    if state.restore_open {
        let restore = Modal::new(
            "document-restore",
            t.get("card.restoreConfirmTitle"),
            ModalSize::Narrow,
            editor.restore_focus.clone(),
        );
        let restore_body = div()
            .flex()
            .flex_col()
            .gap(px(9.6))
            .child(
                div()
                    .text_size(theme::text_sm())
                    .line_height(px(19.5))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("card.restoreConfirmBody"))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.4))
                    .child(action_button(
                        "editor-cancel-restore",
                        t.get("card.titleCancel"),
                        ICON_CANCEL,
                        ActionKind::Secondary,
                        actions.cancel_restore.clone(),
                    ))
                    .child(action_button(
                        "editor-confirm-restore",
                        t.get("card.restoreConfirmAction"),
                        ICON_CHECK,
                        ActionKind::Primary,
                        actions.confirm_restore.clone(),
                    )),
            );
        let close_restore = actions.cancel_restore.clone();
        rendered.push(
            restore
                .render(move |window, cx| close_restore(window, cx), restore_body)
                .into_any_element(),
        );
    }

    if state.file_revert_open {
        let revert = Modal::new(
            "document-file-revert",
            t.get("card.fileRevertTitle"),
            ModalSize::Narrow,
            editor.file_revert_focus.clone(),
        );
        let revert_body = div()
            .flex()
            .flex_col()
            .gap(px(9.6))
            .child(
                div()
                    .text_size(theme::text_sm())
                    .line_height(px(19.5))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("card.fileRevertBody"))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.4))
                    .child(action_button(
                        "editor-cancel-file-revert",
                        t.get("card.fileRevertCancel"),
                        ICON_CANCEL,
                        ActionKind::Secondary,
                        actions.cancel_revert_file.clone(),
                    ))
                    .child(action_button(
                        "editor-confirm-file-revert",
                        t.get("card.fileRevertConfirm"),
                        ICON_CHECK,
                        ActionKind::Primary,
                        actions.confirm_revert_file.clone(),
                    )),
            );
        let close_revert = actions.cancel_revert_file.clone();
        rendered.push(
            revert
                .render(move |window, cx| close_revert(window, cx), revert_body)
                .into_any_element(),
        );
    }

    if state.close_confirm_open {
        let confirm = Modal::new(
            "document-close-confirm",
            t.get("card.discardConfirmTitle"),
            ModalSize::Narrow,
            editor.close_confirm_focus.clone(),
        );
        let confirm_body = div()
            .flex()
            .flex_col()
            .gap(px(9.6))
            .child(
                div()
                    .text_size(theme::text_sm())
                    .line_height(px(19.5))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("card.discardConfirmBody"))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.4))
                    .child(action_button(
                        "editor-cancel-close",
                        t.get("card.titleCancel"),
                        ICON_CANCEL,
                        ActionKind::Secondary,
                        actions.cancel_close.clone(),
                    ))
                    .child(action_button(
                        "editor-confirm-close",
                        t.get("card.discardConfirmAction"),
                        ICON_TRASH,
                        ActionKind::Primary,
                        actions.confirm_close.clone(),
                    )),
            );
        let cancel_close = actions.cancel_close.clone();
        rendered.push(
            confirm
                .render(move |window, cx| cancel_close(window, cx), confirm_body)
                .into_any_element(),
        );
    }

    rendered
}

/// The small label above one field.
fn field_label(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .child(SharedString::from(text))
}

/// One group's error sentence.
fn alert_line(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .text_color(theme::danger())
        .child(SharedString::from(text))
}

/// One half of the cover-source choice.
fn source_segment(
    id: &str,
    label: String,
    active: bool,
    on_click: WindowAction,
) -> impl IntoElement {
    let base = div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(theme::space_2())
        .border_1()
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .aria_label(SharedString::from(label.clone()))
        .aria_selected(active)
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(SharedString::from(label));
    if active {
        base.bg(theme::brand_mid_soft())
            .border_color(theme::brand_mid())
            .text_color(theme::fg())
    } else {
        base.border_color(gpui::transparent_black())
            .text_color(theme::fg_muted())
            .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
    }
}

/// The full-width image upload control inside the image source mode.
fn upload_button(id: &str, label: String, on_click: WindowAction) -> impl IntoElement {
    div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(theme::space_2())
        .w_full()
        .min_h(px(40.0))
        .px(theme::space_3())
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_md())
        .bg(theme::surface_1())
        .text_size(theme::text_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(
            svg()
                .data(ICON_IMAGE)
                .size(px(16.0))
                .text_color(theme::fg_muted()),
        )
        .child(SharedString::from(label))
}

/// One footer control: quiet Cancel or the one loud save action.
fn footer_button(
    id: &str,
    label: String,
    icon: &'static [u8],
    loud: bool,
    on_click: WindowAction,
) -> impl IntoElement {
    let icon_color = if loud {
        theme::fg_on_loud()
    } else {
        theme::fg_muted()
    };
    let base = div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .min_h(px(36.0))
        .px(px(if loud { 16.0 } else { 12.0 }))
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(svg().data(icon).size(px(14.0)).text_color(icon_color))
        .child(SharedString::from(label));
    if loud {
        base.bg(theme::fg())
            .text_color(theme::fg_on_loud())
            .font_weight(theme::weight_semibold())
            .hover(|style| style.bg(theme::primary_hover()))
    } else {
        base.text_color(theme::fg_muted())
            .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
    }
}

/// A quiet icon-and-word action on the footer's left group.
fn quiet_action_button(
    id: &str,
    label: String,
    icon: &'static [u8],
    on_click: WindowAction,
) -> impl IntoElement {
    let group = SharedString::from(format!("{id}-icon"));
    div()
        .id(SharedString::from(id.to_string()))
        .group(group.clone())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .min_h(px(36.0))
        .px(theme::space_2())
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(
            svg()
                .data(icon)
                .size(px(14.0))
                .text_color(theme::fg_muted())
                .group_hover(group, |style| style.text_color(theme::fg())),
        )
        .child(SharedString::from(label))
}

/// The three weights an editor button carries.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionKind {
    /// A secondary action: it sits on its own surface.
    Secondary,
    /// The one loud control in the dialog.
    Primary,
    /// A removal, which reads in the danger colour.
    Danger,
}

/// One button of the editor: a drawing and a word, so the five actions need not be read to be told
/// apart.
fn action_button(
    id: &str,
    label: String,
    icon: &'static [u8],
    kind: ActionKind,
    on_click: WindowAction,
) -> impl IntoElement {
    let icon_color = match kind {
        ActionKind::Secondary => theme::fg(),
        ActionKind::Primary => theme::fg_on_loud(),
        ActionKind::Danger => theme::danger(),
    };
    let base = div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .min_h(px(40.0))
        .gap(px(5.6))
        .px(px(11.2))
        .py(px(6.4))
        .border_1()
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(svg().data(icon).size(px(13.0)).text_color(icon_color))
        .child(SharedString::from(label));
    match kind {
        ActionKind::Secondary => base
            .border_color(theme::line())
            .bg(theme::surface_1())
            .text_color(theme::fg())
            .hover(|style| {
                style
                    .bg(theme::surface_2())
                    .border_color(theme::line_strong())
            }),
        ActionKind::Primary => base
            .border_color(gpui::transparent_black())
            .bg(theme::fg())
            .text_color(theme::fg_on_loud())
            .font_weight(theme::weight_medium())
            .hover(|style| style.bg(theme::primary_hover())),
        ActionKind::Danger => base
            .border_color(theme::line())
            .bg(theme::surface_1())
            .text_color(theme::danger())
            .hover(|style| {
                style
                    .border_color(theme::danger_hover_border())
                    .bg(theme::danger_hover_bg())
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_library_model::library::CoverSource;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn document(id: i64, title: &str) -> LibraryEntry {
        LibraryEntry {
            id,
            path: format!("/library/{id}.pdf"),
            title: title.to_string(),
            user_title: None,
            authors: vec!["Ursula K. Le Guin".to_string()],
            reader_authors: Vec::new(),
            pages: Some(200),
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        }
    }

    #[test]
    fn seeds_from_the_current_listing_entry_and_starts_clean() {
        let fresh = document(7, "The Dispossessed");
        // The card's snapshot is stale: another screen already set a title, a chip and a cover page.
        let mut snapshot = fresh.clone();
        snapshot.title = "The Dispossessed".to_string();
        let mut current = fresh.clone();
        current.title = "Los desposeídos".to_string();
        current.user_title = Some("Los desposeídos".to_string());
        current.reader_authors = vec!["Ursula K. Le Guin".to_string(), "Ada".to_string()];
        current.cover_page = Some(3);
        current.cover_source = Some(CoverSource::Page);

        let state = EditorState::seed(&[current.clone()], &snapshot);
        assert_eq!(state.draft, "Los desposeídos");
        assert_eq!(state.author_chips, ["Ursula K. Le Guin", "Ada"]);
        assert_eq!(state.cover_page_draft, "4");
        assert_eq!(state.saved_page, "4");
        assert!(!state.cover_is_image);
        assert!(!state.cover_has_image);
        // R18: untouched is clean, whether opened by a click or seeded by a test.
        assert!(!state.text_dirty());
        assert!(!state.cover_dirty());
        assert_eq!(state.shown(&[current]).cover_page, Some(3));
    }

    #[test]
    fn keeps_the_opened_entry_when_the_listing_no_longer_names_it() {
        let opened = document(7, "Opened");
        let state = EditorState::seed(&[], &opened);
        assert_eq!(state.shown(&[document(8, "Other")]).id, 7);
    }

    #[test]
    fn seeds_no_chip_for_an_explicitly_cleared_author_list() {
        let opened = document(7, "Opened");
        let mut cleared = opened.clone();
        cleared.authors.clear();
        cleared.reader_authors.clear();

        let state = EditorState::seed(std::slice::from_ref(&cleared), &cleared);
        assert!(state.author_chips.is_empty());
        assert!(state.saved_chips.is_empty());
        assert!(!state.text_dirty());
    }

    #[test]
    fn refuses_a_blank_title_with_the_sentence_and_keeps_the_draft() {
        let t = english();
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);

        state.draft = "   ".to_string();
        assert_eq!(state.title_to_save(&t), None);
        assert_eq!(
            state.title_error,
            Some("A title cannot be empty.".to_string())
        );
        assert_eq!(state.saved_title, "Original");
        assert!(state.text_dirty());

        // The trimmed title and the chips travel together in one answer.
        state.draft = "  Mine  ".to_string();
        state.add_author("Ada");
        assert_eq!(
            state.title_to_save(&t),
            Some((
                "Mine".to_string(),
                vec!["Ursula K. Le Guin".to_string(), "Ada".to_string()]
            ))
        );
        state.draft = "Mine".to_string();
        state.accept_title("Mine".to_string());
        assert!(!state.text_dirty());
        assert_eq!(state.saved_title, "Mine");
    }

    #[test]
    fn refuses_a_blank_and_a_duplicate_author_and_keeps_what_was_typed() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.author_chips = vec!["Ada".to_string()];
        state.saved_chips = vec!["Ada".to_string()];
        // A duplicate compared trimmed and case-insensitively is refused, and the field keeps the text.
        state.author_input = "  ada ".to_string();
        state.add_author(&state.author_input.clone());
        assert_eq!(state.author_chips, ["Ada"]);
        assert_eq!(state.author_input, "  ada ");

        // A blank is refused the same way.
        state.author_input = "   ".to_string();
        state.add_author("   ");
        assert_eq!(state.author_chips, ["Ada"]);
        assert_eq!(state.author_input, "   ");

        // An accepted name arrives trimmed, appends at the end and clears the field.
        state.author_input = "  Ursula K. Le Guin ".to_string();
        state.add_author("  Ursula K. Le Guin ");
        assert_eq!(state.author_chips, ["Ada", "Ursula K. Le Guin"]);
        assert!(state.author_input.is_empty());
        assert!(state.text_dirty());

        // Removing keeps the rest in order; an empty chip list is a legitimate value.
        state.remove_author("Ada");
        assert_eq!(state.author_chips, ["Ursula K. Le Guin"]);
        state.remove_author("Ursula K. Le Guin");
        assert!(state.author_chips.is_empty());
        assert!(state.text_dirty());
    }

    #[test]
    fn narrows_the_offered_names_and_offers_a_removed_name_again() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        let known = vec![
            "Ada".to_string(),
            "Ursula K. Le Guin".to_string(),
            "Carl Sagan".to_string(),
        ];
        // A name already on the list is not offered: the seeded chip is the document's own author.
        assert_eq!(state.choices(&known), ["Ada", "Carl Sagan"]);
        state.author_input = "sa".to_string();
        assert_eq!(state.choices(&known), ["Carl Sagan"]);
        state.author_input.clear();
        // Choosing removes it from the list; removing the chip offers it again (L70).
        state.pick_author("Ada");
        assert_eq!(state.author_chips, ["Ursula K. Le Guin", "Ada"]);
        assert_eq!(state.choices(&known), ["Carl Sagan"]);
        state.remove_author("Ada");
        assert!(state.choices(&known).contains(&"Ada".to_string()));
    }

    #[test]
    fn takes_the_highlighted_name_with_the_arrows_and_enter() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        let known = vec!["Ada".to_string(), "Carl Sagan".to_string()];

        // An arrow key opens the list and lands on its first name.
        assert!(!state.suggestions_open);
        state.author_key(&FieldKey::Down, &known);
        assert!(state.suggestions_open);
        assert_eq!(state.highlighted, 0);
        state.author_key(&FieldKey::Down, &known);
        assert_eq!(state.highlighted, 1);
        state.author_key(&FieldKey::Down, &known);
        assert_eq!(state.highlighted, 1);
        state.author_key(&FieldKey::Enter, &known);
        assert_eq!(state.author_chips, ["Ursula K. Le Guin", "Carl Sagan"]);
        assert!(state.suggestions_open);

        // With no highlight, Enter adds what the reader typed.
        state.author_key(&FieldKey::Escape, &known);
        assert!(!state.suggestions_open);
        assert_eq!(state.highlighted, -1);
        state.author_key(&FieldKey::Insert("Typed".to_string()), &known);
        state.author_key(&FieldKey::Enter, &known);
        assert_eq!(
            state.author_chips,
            ["Ursula K. Le Guin", "Carl Sagan", "Typed"]
        );
        assert!(state.suggestions_open);
    }

    #[test]
    fn discards_the_draft_and_keeps_the_editor_open() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.draft = "Changed".to_string();
        state.author_chips = vec!["Mine".to_string()];
        state.author_input = "half".to_string();
        state.title_error = Some("boom".to_string());
        state.suggestions_open = true;

        state.discard_text();
        assert_eq!(state.draft, "Original");
        assert_eq!(state.author_chips, ["Ursula K. Le Guin"]);
        assert!(state.author_input.is_empty());
        assert!(state.title_error.is_none());
        assert!(!state.suggestions_open);
        assert!(!state.text_dirty());
    }

    #[test]
    fn typed_author_input_alone_makes_the_text_group_dirty_and_discard_clears_it() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        assert!(!state.text_dirty());

        state.author_input = "   ".to_string();
        assert!(!state.text_dirty(), "whitespace is not pending text");

        state.author_input = "Ada Lovelace".to_string();
        assert!(
            state.text_dirty(),
            "pending author text shows Cancel and Save"
        );

        state.discard_text();
        assert!(state.author_input.is_empty());
        assert_eq!(state.author_chips, ["Ursula K. Le Guin"]);
        assert!(!state.text_dirty());
    }

    #[test]
    fn refuses_a_page_that_is_not_a_positive_whole_number() {
        let t = english();
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);

        for bad in ["0", "abc", "-2", "3.5"] {
            state.cover_page_draft = bad.to_string();
            assert_eq!(state.cover_page_choice(&t), None, "{bad}");
            assert_eq!(
                state.cover_error,
                Some("A page is a whole number from 1.".to_string()),
                "{bad}"
            );
        }
        // Empty is the default cover, a legitimate choice rather than an error.
        state.cover_page_draft.clear();
        assert_eq!(state.cover_page_choice(&t), Some(None));
        state.cover_page_draft = "03".to_string();
        assert_eq!(state.cover_page_choice(&t), Some(Some(2)));
    }

    #[test]
    fn canonicalises_the_accepted_page_and_clears_the_page_button() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        // The default cover is the first page, which the field states as "1" and compares as a cover.
        assert_eq!(state.cover_page_draft, "1");
        assert_eq!(state.saved_page, "1");
        assert!(!state.cover_dirty());

        state.cover_page_draft = "03".to_string();
        assert!(state.cover_dirty());
        state.accept_cover_page(Some(2));
        assert_eq!(state.cover_page_draft, "3");
        assert_eq!(state.saved_page, "3");
        assert!(!state.cover_dirty());

        // Back to the default: the store's choice is the first page and the field is empty.
        state.cover_page_draft = "1".to_string();
        state.accept_cover_page(None);
        assert_eq!(state.saved_page, "");
        assert_eq!(state.cover_page_draft, "");
        assert!(!state.cover_dirty());
    }

    #[test]
    fn offers_the_page_again_while_the_image_is_the_cover() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        // The image is stored AND is the cover: the page button is worth offering (R19).
        state.accept_cover_image(true, true);
        assert!(state.cover_has_image);
        assert!(state.cover_is_image);
        assert!(state.cover_dirty());
        // Accepting a page makes the page the cover; the image is still stored.
        state.accept_cover_page(Some(4));
        assert!(state.cover_has_image);
        assert!(!state.cover_is_image);
        assert!(!state.cover_dirty());
        // Removing the image leaves neither fact standing.
        state.accept_cover_image(false, false);
        assert!(!state.cover_has_image);
        assert!(!state.cover_is_image);
    }

    #[test]
    fn measures_the_editor_dialog_and_its_metadata_column() {
        // The dialog caps at 544 px; the backdrop only pads it by 32 px.
        assert!((dialog_width(Some(634.0)) - 544.0).abs() < 0.01);
        assert!((dialog_width(Some(1920.0)) - 544.0).abs() < 0.01);
        assert!((dialog_width(Some(430.0)) - 398.0).abs() < 0.01);
        // Wide sheet: 544 less 48 px padding, the 152 px cover and the 24 px gap.
        assert!((dialog_content_width(Some(634.0)) - 320.0).abs() < 0.01);
        assert!((dialog_content_width(Some(1920.0)) - 320.0).abs() < 0.01);
        // Compact sheet stacks the metadata inside 16 px padding.
        assert!(sheet_is_stacked(Some(430.0)));
        assert!((dialog_content_width(Some(430.0)) - 366.0).abs() < 0.01);
    }

    #[test]
    fn applies_removed_and_added_authors_in_the_save_payload() {
        let t = english();
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.remove_author("Ursula K. Le Guin");
        state.add_author("Ada");
        assert!(state.text_dirty());
        assert_eq!(
            state.title_to_save(&t),
            Some(("Original".to_string(), vec!["Ada".to_string()]))
        );
        state.accept_title("Original".to_string());
        assert_eq!(state.saved_chips, ["Ada"]);
        assert!(!state.text_dirty());
    }

    #[test]
    fn saving_closes_the_author_selector_without_closing_the_editor() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.suggestions_open = true;
        state.highlighted = 2;

        state.accept_title("Original".to_string());

        assert!(!state.suggestions_open);
        assert_eq!(state.highlighted, -1);
    }

    #[test]
    fn clicking_outside_closes_the_author_selector_but_keeps_the_typed_name() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.author_input = "Ada Lovelace".to_string();
        state.suggestions_open = true;
        state.highlighted = 1;

        state.dismiss_suggestions();

        assert!(!state.suggestions_open);
        assert_eq!(state.highlighted, -1);
        assert_eq!(state.author_input, "Ada Lovelace");
    }

    #[test]
    fn states_which_cover_is_in_force() {
        let t = english();
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        // The default page is stated as page 1.
        assert_eq!(state.cover_current_line(&t), "Now: page 1 of the document.");
        state.accept_cover_page(Some(3));
        assert_eq!(state.cover_current_line(&t), "Now: page 4 of the document.");
        state.accept_cover_image(true, true);
        assert_eq!(state.cover_current_line(&t), "Now: an image of yours.");
    }

    #[test]
    fn opens_with_write_to_file_unchecked_and_keeps_it_across_saves() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        assert!(!state.write_to_file);
        assert!(!state.has_file_original);
        assert!(!state.file_revert_open);

        state.toggle_write_to_file();
        assert!(state.write_to_file);
        // Saving the app side keeps the opt-in while the editor stays open.
        state.accept_title("Changed".to_string());
        state.accept_cover_page(Some(2));
        assert!(state.write_to_file);

        state.toggle_write_to_file();
        assert!(!state.write_to_file);
        // A fresh open starts unchecked every time (S1).
        let reopened = EditorState::seed(std::slice::from_ref(&opened), &opened);
        assert!(!reopened.write_to_file);
    }

    #[test]
    fn unsaved_changes_cover_text_and_cover_page_drafts() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        assert!(!state.has_unsaved_changes());
        state.draft.push('!');
        assert!(state.has_unsaved_changes());
        state.discard_text();
        assert!(!state.has_unsaved_changes());
        state.add_author("Someone");
        assert!(state.has_unsaved_changes());
        state.discard_text();
        state.cover_page_draft = "3".to_string();
        assert!(state.has_unsaved_changes());
    }

    #[test]
    fn choosing_a_cover_image_cancels_silently_installs_it_or_states_the_failure() {
        let opened = document(7, "Original");
        let mut state = EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.cover_error = Some("a previous failure".to_string());

        // Cancelling is a normal answer: nothing becomes the cover and no error stands.
        state.finish_cover_image(Ok(false));
        assert!(!state.cover_has_image);
        assert!(!state.cover_is_image);
        assert_eq!(state.cover_error, None);

        // A chosen image was already installed, so the editor shows it as the cover in force.
        state.finish_cover_image(Ok(true));
        assert!(state.cover_has_image);
        assert!(state.cover_is_image);
        assert_eq!(state.cover_error, None);
        assert!(
            state.cover_dirty(),
            "the stored image differs from the page baseline"
        );

        // A failure keeps its sentence and leaves the cover facts as they were.
        state.finish_cover_image(Err("not an image".to_string()));
        assert!(state.cover_has_image);
        assert!(state.cover_is_image);
        assert_eq!(state.cover_error.as_deref(), Some("not an image"));
    }
}
