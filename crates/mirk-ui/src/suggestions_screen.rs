//! Sugerencias: the suggestion queue as a screen of its own (`SuggestionsScreen.svelte`).
//!
//! It is composed like Biblioteca — a way back, a heading, a count, one row of controls, a paginated
//! grid of cards — because a suggestion is the same kind of object as a library document: a cover and a
//! name. What it deliberately does NOT carry is any of Biblioteca's editing surface: a suggestion can be
//! decided or located, and nothing about it can be edited.
//!
//! Every rule the screen states — the queue's three states, the filter, the order, the title, the
//! detector's sentence, the history notice and the page size — comes from `mirk-library-model` or
//! `mirk-ui-model::window`; this module only keeps the controls the reader is holding and draws them.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    div, prelude::*, px, relative, svg, AnyElement, App, Entity, FocusHandle, ScrollHandle,
    SharedString, TextRun, Window,
};
use mirk_i18n::Translate;
use mirk_library_model::library::{paginate, LibraryPage};
use mirk_library_model::suggestions::{
    describe_history_failure, describe_no_suggestion_matches, describe_suggestions,
    filter_suggestions, sort_suggestions, suggestion_title, DetectorBelief, Suggestion,
    SuggestionSort, SUGGESTION_SORTS,
};
use mirk_ui_model::window::{interface_font_size, library_page_size, WindowLayout};

use crate::actions::{PairAction, StrAction, ValueAction};
use crate::book_grid;
use crate::library_screen::{self, WindowAction};
use crate::popover::PopoverKey;
use crate::suggestion_cover::{self, CoverPreview};
use crate::text_input::{self, FieldInput, FieldKeyAction, FieldPointerAction, FieldState};
use crate::theme;

const ICON_BACK: &[u8] = include_bytes!("../assets/icons/arrow_left.svg");

/// The screen's own controls and page, held as local view state.
///
/// Filter, order and page are a view of the queue and not a property of it, so they live here: the
/// query and the order compose over the whole queue in one pipeline and the page is cut afterwards, so
/// no control can apply to a different set than the one on screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SuggestionsControls {
    /// What the reader typed into the search field.
    pub query: String,
    /// The order the sort selector holds; most recently opened first is the default.
    pub sort: SuggestionSort,
    /// The page the reader asked for; `paginate` clamps it into range.
    pub page: i64,
}

impl SuggestionsControls {
    /// The screen as it opens: the whole queue, most recent first, on the first page.
    pub fn new() -> Self {
        Self {
            query: String::new(),
            sort: SuggestionSort::Recent,
            page: 1,
        }
    }

    /// The whole queue filtered and ordered: text first, then the order.
    pub fn visible(&self, suggestions: &[Suggestion], locale: &str) -> Vec<Suggestion> {
        sort_suggestions(
            &filter_suggestions(suggestions, &self.query),
            self.sort,
            locale,
        )
    }

    /// The page of the queue the reader is looking at, cut at the layout's own page size.
    pub fn paged(
        &self,
        suggestions: &[Suggestion],
        locale: &str,
        layout: WindowLayout,
    ) -> LibraryPage<Suggestion> {
        let visible = self.visible(suggestions, locale);
        paginate(&visible, self.page, library_page_size(layout))
    }

    /// Turns to `page`, keeping every filter and the order.
    pub fn turn_to(&mut self, page: i64) {
        self.page = page.max(1);
    }

    /// Returns to the controls the screen opens with, as a screen opened afresh does.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Default for SuggestionsControls {
    fn default() -> Self {
        Self::new()
    }
}

/// What the screen says instead of the list, in the Svelte screen's own precedence.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SuggestionsBody {
    /// The queue itself could not be read; it keeps `suggestion.readError`.
    ReadError(String),
    /// A decision was not recorded; it keeps `suggestion.error`.
    DecisionError(String),
    /// Still reading, genuinely empty, or no detector at all — the model's own sentence.
    Message(String),
    /// There is a queue to render.
    Content,
}

/// Decides which of the four bodies the screen draws.
///
/// A read that failed is not a decision that was attempted, so the read failure wins and says its own
/// sentence; the queue's own state (`describe_suggestions`) comes last and only when neither failed.
pub fn suggestions_body(
    suggestions: Option<&[Suggestion]>,
    read_error: Option<&str>,
    decision_error: Option<&str>,
    detector: DetectorBelief,
    t: &Translate,
) -> SuggestionsBody {
    if let Some(message) = read_error {
        return SuggestionsBody::ReadError(t.with("suggestion.readError", &[("message", message)]));
    }
    if let Some(message) = decision_error {
        return SuggestionsBody::DecisionError(t.with("suggestion.error", &[("message", message)]));
    }
    match describe_suggestions(suggestions, t, detector) {
        Some(line) => SuggestionsBody::Message(line),
        None => SuggestionsBody::Content,
    }
}

/// The count under the heading: the whole number, or the narrowed fraction when something hides
/// suggestions.
pub fn count_line(total: usize, shown: usize, t: &Translate) -> String {
    if shown == total {
        t.with("suggestions.countAll", &[("total", &total.to_string())])
    } else {
        t.with(
            "library.count",
            &[("shown", &shown.to_string()), ("total", &total.to_string())],
        )
    }
}

/// The width the order selector's list draws at, matching the field it hangs from.
///
/// Windowed layouts put the search on its own row and the order fills the row below it, so the list is
/// as wide as the content; full screen puts the two side by side with the search taking twice the room.
pub fn sort_menu_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let available = library_screen::content_width(layout, window_width);
    if library_screen::controls_share_row(layout) {
        let root = interface_font_size(layout) as f32;
        let gap = 0.5 * root;
        ((available - gap) / 3.0).max(0.0)
    } else {
        available
    }
}

/// The width the order field needs to state its widest option whole: the label, the field's own
/// horizontal padding (0.55 root each side), the gap before the caret, the caret and its two 1 px
/// borders.
pub fn order_field_width(widest_label: f32, root: f32) -> f32 {
    widest_label + 2.0 * 0.55 * root + 7.0 + 12.0 + 2.0
}

/// How the suggestion screen places its order selector against the search field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlsArrangement {
    /// One row, the search taking twice the room of the order: the full-screen share.
    SideBySide,
    /// The search on its own row and the order under it, so the order label reads whole.
    Stacked,
}

/// The arrangement the two controls take: side by side only where the layout shares the row and the
/// order's one-of-three share still holds its widest option label without an ellipsis.
pub fn controls_arrangement(
    layout: WindowLayout,
    window_width: Option<f64>,
    widest_label: f32,
    root: f32,
) -> ControlsArrangement {
    let available = library_screen::content_width(layout, window_width);
    let gap = 0.5 * root;
    let share = (available - gap) / 3.0;
    if library_screen::controls_share_row(layout) && share >= order_field_width(widest_label, root)
    {
        ControlsArrangement::SideBySide
    } else {
        ControlsArrangement::Stacked
    }
}

/// The controls the screen is holding, its field's focus, and the previews asked for so far.
pub struct SuggestionsState {
    /// The reader's filter, order and page.
    pub controls: SuggestionsControls,
    /// Whether the order selector's list is open.
    pub sort_open: bool,
    /// The search field's focus handle.
    pub search_focus: FocusHandle,
    /// The search field's caret and selection (T15).
    pub search_edit: FieldState,
    /// The search field's text-input adapter (T15).
    pub search_input: Entity<FieldInput>,
    /// The order the open selector's arrows are on (T15).
    pub sort_highlight: Option<usize>,
    /// The open order selector's own focus handle, so its arrows and Escape reach it (T15).
    pub sort_focus: FocusHandle,
    /// Keeps the open order selector's highlighted option scrolled into view (T15).
    pub sort_scroll: ScrollHandle,
    /// One answered preview per document path; a path that is absent has not answered yet.
    pub covers: HashMap<String, CoverPreview>,
    /// The paths whose preview has been asked for and not answered yet, so it is asked only once.
    pub cover_requests: HashSet<String>,
}

impl SuggestionsState {
    /// The screen as it opens, with a focus handle for its search field and no previews asked.
    pub fn new(cx: &mut App, link: text_input::FieldLink) -> Self {
        let search_focus = cx.focus_handle();
        let search_input = cx.new(|_| FieldInput::new(link, search_focus.clone()));
        Self {
            controls: SuggestionsControls::new(),
            sort_open: false,
            search_focus,
            search_edit: FieldState::new(),
            search_input,
            sort_highlight: None,
            sort_focus: cx.focus_handle(),
            sort_scroll: ScrollHandle::new(),
            covers: HashMap::new(),
            cover_requests: HashSet::new(),
        }
    }

    /// Returns the screen's controls to how they open, closed selector included; the previews stay,
    /// because they are a fact about the documents and not about the reader's controls (L60).
    pub fn reset(&mut self) {
        self.controls.reset();
        self.search_edit.reset();
        self.sort_open = false;
        self.sort_highlight = None;
    }
}

/// What the screen's controls do in the shell.
pub struct SuggestionsActions {
    /// Returns to Biblioteca.
    pub back: WindowAction,
    /// Accepts or discards one suggestion; `true` accepts.
    pub decide: PairAction<i64, bool>,
    /// Opens the folder that holds a suggested document.
    pub open_folder: StrAction,
    /// Focuses the search field.
    pub search_focus: WindowAction,
    /// One keystroke in the search field.
    pub search_key: FieldKeyAction,
    /// One pointer gesture in the search field.
    pub search_pointer: FieldPointerAction,
    /// One keystroke in the order selector's open option list.
    pub sort_key: ValueAction<PopoverKey>,
    /// Toggles the order selector's option list.
    pub toggle_sort: WindowAction,
    /// Chooses one order from the selector.
    pub choose_sort: ValueAction<SuggestionSort>,
    /// Turns to one page.
    pub turn_to: ValueAction<i64>,
}

/// Renders the suggestion queue over the facts the shell holds.
#[allow(clippy::too_many_arguments)]
pub fn render(
    state: &SuggestionsState,
    suggestions: Option<&[Suggestion]>,
    read_error: Option<&str>,
    decision_error: Option<&str>,
    history_error: Option<&str>,
    detector: DetectorBelief,
    deciding: bool,
    layout: WindowLayout,
    window_width: Option<f64>,
    locale: &str,
    t: Translate,
    actions: &SuggestionsActions,
    window: &mut Window,
) -> AnyElement {
    let root = interface_font_size(layout) as f32;
    let body = suggestions_body(suggestions, read_error, decision_error, detector, &t);
    let list = suggestions.unwrap_or(&[]);
    let visible = state.controls.visible(list, locale);
    let paged = paginate(&visible, state.controls.page, library_page_size(layout));

    let back = actions.back.clone();
    let back_label = t.get("suggestions.backLabel");
    let back_text = t.get("suggestions.back");
    let mut screen = div()
        .flex()
        .flex_col()
        .gap(px(0.75 * root))
        .w_full()
        .child(
            div()
                .id("suggestions-back")
                .group("suggestions-back-icon")
                .flex()
                .flex_none()
                .self_start()
                .items_center()
                .gap(px(0.3 * root))
                .px(px(0.6 * root))
                .py(px(0.35 * root))
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_sm())
                .bg(theme::surface_1())
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .aria_label(SharedString::from(back_label))
                .on_click(move |_event, window, cx| back(window, cx))
                .child(
                    svg()
                        .data(ICON_BACK)
                        .size(px(13.0))
                        .text_color(theme::fg_muted())
                        .group_hover("suggestions-back-icon", |style| {
                            style.text_color(theme::fg())
                        }),
                )
                .child(SharedString::from(back_text)),
        )
        .child(heading(&t));

    // The count says something only when it says something new: the whole number is stated once, and
    // the filtered fraction appears only when a search or a page actually hides suggestions.
    if body == SuggestionsBody::Content && !list.is_empty() {
        screen = screen.child(
            div()
                .mt(px(-0.35 * root))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(count_line(list.len(), paged.total, &t))),
        );
    }

    match body {
        SuggestionsBody::ReadError(line) | SuggestionsBody::DecisionError(line) => {
            screen = screen.child(state_line(line, true));
        }
        SuggestionsBody::Message(line) => {
            // The source failing is stated beside the state of the queue, never instead of it.
            if let Some(notice) = describe_history_failure(history_error, detector, &t) {
                screen = screen.child(state_line(notice, true));
            }
            screen = screen.child(state_line(line, false));
        }
        SuggestionsBody::Content => {
            if let Some(notice) = describe_history_failure(history_error, detector, &t) {
                screen = screen.child(state_line(notice, true));
            }
            screen = screen.child(controls_row(
                state,
                layout,
                window_width,
                root,
                &t,
                actions,
                window,
            ));

            if visible.is_empty() {
                // A search that emptied the grid names what was typed; a blank one says nothing.
                if let Some(line) = describe_no_suggestion_matches(&state.controls.query, &t) {
                    screen = screen.child(state_line(line, false));
                }
            } else {
                // The page controls sit above and below the grid, so reaching them never costs a page
                // of scrolling; one renderer draws both copies.
                let pagination_label = t.get("suggestions.pagination");
                if paged.page_count > 1 {
                    screen = screen.child(library_screen::pager(
                        "suggestions",
                        "top",
                        &paged,
                        layout,
                        root,
                        pagination_label.clone(),
                        &t,
                        &actions.turn_to,
                    ));
                }
                let geometry = book_grid::grid_geometry(layout, window_width);
                let mut grid = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_stretch()
                    .gap(px(geometry.gap));
                for suggestion in &paged.items {
                    grid = grid.child(suggestion_card(
                        suggestion,
                        geometry.card_width,
                        root,
                        state.covers.get(&suggestion.path),
                        deciding,
                        &t,
                        actions,
                    ));
                }
                screen = screen.child(grid);
                if paged.page_count > 1 {
                    screen = screen.child(library_screen::pager(
                        "suggestions",
                        "bottom",
                        &paged,
                        layout,
                        root,
                        pagination_label,
                        &t,
                        &actions.turn_to,
                    ));
                }
            }
        }
    }

    screen.into_any_element()
}

/// The screen's title in the display face.
fn heading(t: &Translate) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(t.get("suggestion.heading")))
}

/// One of the screen's state sentences: muted, or the danger colour for a failure.
fn state_line(text: String, is_error: bool) -> impl IntoElement {
    div()
        .w_full()
        .text_size(theme::text_base())
        .text_color(if is_error {
            theme::danger()
        } else {
            theme::fg_muted()
        })
        .child(SharedString::from(text))
}

/// The two controls: the search field and the order selector.
///
/// Biblioteca's arrangement minus the author selector, which a suggestion has no reason to offer: the
/// controls share one row (the search taking twice the room) only where that share still holds the
/// order's widest option label whole; otherwise the search owns its row and the order sits under it.
#[allow(clippy::too_many_arguments)]
fn controls_row(
    state: &SuggestionsState,
    layout: WindowLayout,
    window_width: Option<f64>,
    root: f32,
    t: &Translate,
    actions: &SuggestionsActions,
    window: &mut Window,
) -> AnyElement {
    let sort_options: Vec<(String, String)> = SUGGESTION_SORTS
        .iter()
        .map(|key| {
            (
                key.as_str().to_string(),
                t.get(&format!("suggestions.sort.{}", key.as_str())),
            )
        })
        .collect();
    let widest = widest_option_width(&sort_options, window);
    let side_by_side =
        controls_arrangement(layout, window_width, widest, root) == ControlsArrangement::SideBySide;
    // The open list hangs from the field: as wide as the row's order share when the two share the
    // row, and as wide as the content when the order owns its row.
    let menu_width = if side_by_side {
        sort_menu_width(layout, window_width)
    } else {
        library_screen::content_width(layout, window_width)
    };

    let filter_label = t.get("suggestions.filterLabel");
    let placeholder = t.get("suggestions.filterPlaceholder");
    let search = text_input::render_field(
        SharedString::from("suggestions-search"),
        &state.controls.query,
        &state.search_edit,
        &state.search_input,
        Some(&placeholder),
        SharedString::from(filter_label.clone()),
        &state.search_focus,
        state.search_focus.is_focused(window),
        text_input::FieldLook::Standard,
        actions.search_focus.clone(),
        actions.search_key.clone(),
        actions.search_pointer.clone(),
    );
    let mut search_label = div()
        .flex()
        .flex_col()
        .gap(px(0.25 * root))
        .min_w(px(0.0))
        .child(library_screen::field_label(filter_label))
        .child(search);
    search_label = if side_by_side {
        search_label
            .flex_basis(px(0.0))
            .flex_grow(2.0)
            .flex_shrink(1.0)
    } else {
        search_label.flex_basis(relative(1.0)).flex_grow_0()
    };

    let toggle_sort = actions.toggle_sort.clone();
    let choose_sort = actions.choose_sort.clone();
    let sort_field = library_screen::selector(
        "suggestions-sort",
        t.get("suggestions.sortLabel"),
        t.get(&format!(
            "suggestions.sort.{}",
            state.controls.sort.as_str()
        )),
        state.controls.sort.as_str(),
        sort_options,
        state.sort_open,
        if state.sort_open {
            state.sort_highlight
        } else {
            None
        },
        &state.sort_focus,
        &state.sort_scroll,
        menu_width,
        root,
        Rc::new(move |window, cx| toggle_sort(window, cx)),
        actions.sort_key.clone(),
        Rc::new(move |value: &str, window, cx| {
            if let Some(key) = SUGGESTION_SORTS
                .iter()
                .copied()
                .find(|key| key.as_str() == value)
            {
                choose_sort(key, window, cx);
            }
        }),
    );

    let mut row = div()
        .flex()
        .flex_row()
        .items_end()
        .gap(px(0.5 * root))
        .w_full()
        .child(search_label)
        .child(library_screen::grow_selector(sort_field));
    if !side_by_side {
        row = row.flex_wrap();
    }
    row.into_any_element()
}

/// The width the widest of one selector's option labels takes, in the interface's own face at the
/// small type size the options draw in.
fn widest_option_width(options: &[(String, String)], window: &Window) -> f32 {
    let face = gpui::font(theme::FONT_SANS);
    let text_system = window.text_system();
    options
        .iter()
        .map(|(_, label)| {
            let run = TextRun {
                len: label.len(),
                font: face.clone(),
                color: theme::fg().into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            text_system
                .shape_line(
                    SharedString::from(label.clone()),
                    theme::text_sm(),
                    &[run],
                    None,
                )
                .width()
                .as_f32()
        })
        .fold(0.0, f32::max)
}

/// One suggestion's card: the cover with its two decisions, the preset title and the path.
///
/// The title is the file's own name, set as text and never in a field, and the path is both the card's
/// context datum and the control that opens the folder holding the file.
#[allow(clippy::too_many_arguments)]
fn suggestion_card(
    suggestion: &Suggestion,
    width: f32,
    root: f32,
    preview: Option<&CoverPreview>,
    deciding: bool,
    t: &Translate,
    actions: &SuggestionsActions,
) -> AnyElement {
    let title = suggestion_title(&suggestion.path);
    let open_folder = actions.open_folder.clone();
    let target = suggestion.path.clone();
    let folder_label = t.with("suggestion.openFolder", &[("path", &suggestion.path)]);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .min_w(px(0.0))
        .gap(px(0.4 * root))
        .child(suggestion_cover::render(
            suggestion,
            preview,
            deciding,
            root,
            t,
            &actions.decide,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(0.2 * root))
                .min_w(px(0.0))
                .child(
                    div()
                        .line_clamp(2)
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_semibold())
                        .line_height(px(15.6))
                        .text_color(theme::fg())
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .id(SharedString::from(format!(
                            "suggestion-path-{}",
                            suggestion.id
                        )))
                        .whitespace_normal()
                        .text_size(theme::text_xs())
                        .text_color(theme::fg_muted())
                        .cursor_pointer()
                        .hover(|style| style.text_color(theme::fg()).underline())
                        .aria_label(SharedString::from(folder_label))
                        .on_click(move |_event, window, cx| {
                            open_folder(target.as_str(), window, cx)
                        })
                        .child(SharedString::from(suggestion.path.clone())),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn suggestion(id: i64, path: &str, history_at: Option<i64>) -> Suggestion {
        Suggestion {
            id,
            path: path.to_string(),
            seen_count: 1,
            first_seen_at: 1_000,
            history_at,
        }
    }

    #[test]
    fn states_the_queue_count_as_a_whole_or_as_a_fraction_only_when_something_is_hidden() {
        let t = english();
        assert_eq!(count_line(12, 12, &t), "12 suggestions");
        assert_eq!(count_line(12, 5, &t), "5 of 12");
    }

    #[test]
    fn takes_the_four_bodies_in_the_screens_own_precedence() {
        let t = english();
        let queue = vec![suggestion(1, "/docs/uno.pdf", None)];
        // The read failure is its own sentence, never the decision's.
        assert_eq!(
            suggestions_body(None, Some("disk"), None, DetectorBelief::Unknown, &t),
            SuggestionsBody::ReadError("The suggestions could not be read: disk".to_string())
        );
        assert_eq!(
            suggestions_body(
                Some(&queue),
                Some("disk"),
                Some("denied"),
                DetectorBelief::Unknown,
                &t
            ),
            SuggestionsBody::ReadError("The suggestions could not be read: disk".to_string())
        );
        // A decision that was not recorded keeps the decision sentence and wins over the queue state.
        assert_eq!(
            suggestions_body(
                Some(&queue),
                None,
                Some("denied"),
                DetectorBelief::Unknown,
                &t
            ),
            SuggestionsBody::DecisionError(
                "The decision could not be recorded: denied".to_string()
            )
        );
        // Still reading is not "nothing waiting"; an unsupported detector is its own sentence.
        assert_eq!(
            suggestions_body(None, None, None, DetectorBelief::Unknown, &t),
            SuggestionsBody::Message("Checking for documents opened outside Mirk…".to_string())
        );
        assert_eq!(
            suggestions_body(Some(&[]), None, None, DetectorBelief::Unsupported, &t),
            SuggestionsBody::Message(
                "This system cannot tell which documents are open, so this list cannot fill."
                    .to_string()
            )
        );
        assert_eq!(
            suggestions_body(Some(&[]), None, None, DetectorBelief::Unknown, &t),
            SuggestionsBody::Message("No document is waiting for a decision.".to_string())
        );
        // Items always win over the detector's context.
        assert_eq!(
            suggestions_body(Some(&queue), None, None, DetectorBelief::Unsupported, &t),
            SuggestionsBody::Content
        );
    }

    #[test]
    fn filters_orders_and_pages_the_queue_with_the_models_own_rules() {
        let listing = vec![
            suggestion(1, "/docs/Anónimo.pdf", Some(100)),
            suggestion(2, "/docs/Zebra.pdf", None),
            suggestion(3, "/docs/alfa.pdf", Some(300)),
        ];
        let mut controls = SuggestionsControls::new();
        assert_eq!(controls.sort, SuggestionSort::Recent);
        assert_eq!(controls.page, 1);

        // The default is the history's own date, newest first, with undated rows after every dated one.
        assert_eq!(
            controls
                .visible(&listing, "es")
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [3, 1, 2]
        );

        // The search folds accents and answers to the path when the title does not.
        controls.query = "anonimo".to_string();
        assert_eq!(
            controls
                .visible(&listing, "es")
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [1]
        );
        controls.query = "docs/zebra".to_string();
        assert_eq!(
            controls
                .visible(&listing, "es")
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [2]
        );

        // The order selector's alternatives are the inverse and the title, never the absence flipped.
        controls.query.clear();
        controls.sort = SuggestionSort::Oldest;
        assert_eq!(
            controls
                .visible(&listing, "es")
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [1, 3, 2]
        );
        controls.sort = SuggestionSort::Title;
        assert_eq!(
            controls
                .visible(&listing, "es")
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [3, 1, 2]
        );

        // A blank query is not a failed search: it keeps the whole queue in the chosen order.
        controls.query = "   ".to_string();
        assert_eq!(controls.visible(&listing, "es").len(), 3);
    }

    #[test]
    fn cuts_a_page_at_the_size_the_layout_names_and_keeps_the_filters_when_turning() {
        let listing: Vec<Suggestion> = (0..30)
            .map(|index| {
                suggestion(
                    index as i64 + 1,
                    &format!("/docs/Document {index:02}.pdf"),
                    Some(1_000 + index as i64),
                )
            })
            .collect();
        let mut controls = SuggestionsControls::new();

        for (layout, expected) in [(WindowLayout::Columns3, 12), (WindowLayout::Auto, 14)] {
            let page = controls.paged(&listing, "en", layout);
            assert_eq!(page.items.len(), expected, "{layout:?}");
            assert_eq!(page.total, 30);
            assert_eq!(page.page, 1);
        }

        controls.turn_to(2);
        let page = controls.paged(&listing, "en", WindowLayout::Columns3);
        assert_eq!(page.page, 2);
        assert_eq!(page.page_count, 3);
        assert_eq!(page.items.len(), 12);

        // A filter narrows the whole queue before the cut, and the requested page is clamped into the
        // pages that remain rather than emptying the screen.
        controls.query = "Document 1".to_string();
        let page = controls.paged(&listing, "en", WindowLayout::Columns3);
        assert_eq!(page.total, 10);
        assert_eq!(page.page, 1);
        assert_eq!(page.items.len(), 10);

        // Turning never goes below the first page, and the screen reopens from the top.
        controls.turn_to(0);
        assert_eq!(controls.page, 1);
        controls.sort = SuggestionSort::Title;
        controls.query = "doc".to_string();
        controls.turn_to(3);
        controls.reset();
        assert_eq!(controls, SuggestionsControls::new());
    }

    #[test]
    fn keeps_the_order_label_whole_beside_the_search_only_when_its_share_holds_it() {
        // The field needs the label, 0.55 root of padding each side, the 7 px gap, the 12 px caret
        // and its two 1 px borders.
        assert!((order_field_width(167.0, 18.0) - 207.8).abs() < 0.01);

        // At 634 px the content is 546 px (window less rail and paddings), so the full-screen share
        // gives the order a third of 538 px (179.3 px), less than a 167 px label needs: the order
        // keeps its own row rather than cutting the label to an ellipsis.
        assert_eq!(
            controls_arrangement(WindowLayout::Auto, Some(634.0), 167.0, 18.0),
            ControlsArrangement::Stacked
        );
        // Once the window is wide enough for the widest option, the two share the row again.
        assert_eq!(
            controls_arrangement(WindowLayout::Auto, Some(900.0), 167.0, 18.0),
            ControlsArrangement::SideBySide
        );
        assert_eq!(
            controls_arrangement(WindowLayout::Auto, Some(1440.0), 167.0, 18.0),
            ControlsArrangement::SideBySide
        );
        // Windowed layouts never put the two on one row, however wide the window is.
        assert_eq!(
            controls_arrangement(WindowLayout::Columns3, Some(1920.0), 40.0, 16.0),
            ControlsArrangement::Stacked
        );
    }

    #[test]
    fn hangs_the_order_list_from_the_width_of_its_own_field() {
        // Windowed: the order sits alone on the row below the search, so its list takes the whole
        // 546 px content width (634 px minus the rail and two 16 px paddings).
        let stacked = sort_menu_width(WindowLayout::Columns3, Some(634.0));
        assert!((stacked - 546.0).abs() < 0.01, "{stacked}");
        // Full screen: the search takes twice the room of the order, with one 8 px gap between them.
        let row = sort_menu_width(WindowLayout::Auto, Some(634.0));
        assert!((row - 179.333).abs() < 0.01, "{row}");
    }
}
