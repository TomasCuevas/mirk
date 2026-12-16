//! Biblioteca: the continue-reading band, the recent row, the three filters, the pager and the grid
//! (`LibraryScreen.svelte`).
//!
//! Every rule the screen states — which rows are visible, what the count says, what a filtered
//! nothing says, how many documents a page holds, where the band and the pager sit — comes from
//! `mirk-library-model` or `mirk-ui-model::window`; this module only keeps the controls the reader
//! is holding and draws them.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, img, point, prelude::*, px, relative, svg, AnchoredPositionMode,
    AnyElement, App, Entity, FocusHandle, IntoElement, ObjectFit, ScrollHandle, SharedString,
    Window,
};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    author_filter, continue_reading, describe_authors, describe_library_message,
    describe_no_matches, describe_progress_view, display_title, filter_authors, filter_by_author,
    filter_entries, library_view, page_window, paginate, recent_works, sort_entries,
    ContinueReading, FailureReason, LibraryEntry, LibraryPage, LibraryView, PageSlot, SortKey,
    ALL_AUTHORS, RECENT_LIMIT, SORT_KEYS,
};
use mirk_ui_model::window::{
    interface_font_size, library_page_size, nav_mode, NavMode, WindowLayout,
};

pub use crate::actions::WindowAction;
use crate::actions::{StrAction, ValueAction};
use crate::book_card::{self, CardAction, CardActions};
use crate::book_grid;
use crate::covers::CoverCache;
use crate::navbar::SIDEBAR_WIDTH;
use crate::popover::{self, PopoverKey};
use crate::text_input::{self, FieldInput, FieldKeyAction, FieldPointerAction, FieldState};
use crate::theme;

const ICON_PREV: &[u8] = include_bytes!("../assets/icons/chevron_left.svg");
const ICON_NEXT: &[u8] = include_bytes!("../assets/icons/chevron_right.svg");
const ICON_CARET: &[u8] = include_bytes!("../assets/icons/chevron_down.svg");
const ICON_CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");

/// Which selector's list is open, or that both are closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectKind {
    Author,
    Sort,
}

/// The screen's three controls and its page, held as local view state (S3/L19).
///
/// The query, the author selector and the order compose over the whole listing in one pipeline, and
/// the page is cut afterwards, so changing any of them cannot drop another's effect.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LibraryControls {
    /// What the reader typed into the search field.
    pub query: String,
    /// The order the sort selector holds.
    pub sort: SortKey,
    /// The page the reader asked for; `paginate` clamps it into range.
    pub page: i64,
    /// The author selector's own value, where [`ALL_AUTHORS`] means "all".
    pub author_choice: String,
}

impl LibraryControls {
    /// The screen as it opens: everything, in title order, on the first page.
    pub fn new() -> Self {
        Self {
            query: String::new(),
            sort: SortKey::Title,
            page: 1,
            author_choice: ALL_AUTHORS.to_string(),
        }
    }

    /// The authors the selector offers: the ones the cards show, in the reader's locale (R39/S2).
    pub fn authors(&self, entries: &[LibraryEntry], locale: &str) -> Vec<String> {
        filter_authors(entries, locale)
    }

    /// The author the listing actually filters by: a chosen author who left the library falls back to
    /// "all" silently (R39/S4).
    pub fn chosen_author(&self, entries: &[LibraryEntry], locale: &str) -> String {
        author_filter(&self.authors(entries, locale), &self.author_choice)
    }

    /// The whole listing filtered and ordered: text first, then author, then order (R39/S3).
    pub fn visible(&self, entries: &[LibraryEntry], locale: &str) -> Vec<LibraryEntry> {
        let chosen = self.chosen_author(entries, locale);
        let matching = filter_entries(entries, &self.query);
        let by_author = filter_by_author(&matching, &chosen);
        sort_entries(&by_author, self.sort, locale)
    }

    /// The page of the listing the reader is looking at, cut at the layout's own page size (L11).
    pub fn paged(
        &self,
        entries: &[LibraryEntry],
        locale: &str,
        layout: WindowLayout,
    ) -> LibraryPage<LibraryEntry> {
        let visible = self.visible(entries, locale);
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

impl Default for LibraryControls {
    fn default() -> Self {
        Self::new()
    }
}

/// What the screen says under its heading, and nothing else.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LibraryBody {
    /// The loader's sentence; it wins over a failure while the first read is still running.
    Loading(String),
    /// The listing's failure, translated by the code the store classified.
    Error(String),
    /// The library is empty and nothing is in flight.
    Empty(String),
    /// There is a listing to show.
    Content,
}

/// Decides which of the four bodies the screen draws, in the Svelte screen's own precedence:
/// loading first, then the failure, then the empty listing, then the library itself.
pub fn library_body(
    entries: &[LibraryEntry],
    in_flight: bool,
    error: Option<&FailureReason>,
    t: &Translate,
) -> LibraryBody {
    let view = library_view(entries, in_flight);
    if view == LibraryView::Loading {
        return LibraryBody::Loading(t.get("library.loading"));
    }
    if let Some(failure) = error {
        let message = t.error_sentence(failure.reason_code.as_deref());
        return LibraryBody::Error(t.with("library.error", &[("message", &message)]));
    }
    match view {
        LibraryView::Empty => LibraryBody::Empty(
            describe_library_message(entries, t).unwrap_or_else(|| t.get("library.empty")),
        ),
        _ => LibraryBody::Content,
    }
}

/// The count under the heading: the whole number, or the narrowed fraction when something hides
/// documents (R15).
pub fn count_line(total: usize, shown: usize, t: &Translate) -> String {
    if shown == total {
        t.with("library.countAll", &[("total", &total.to_string())])
    } else {
        t.with(
            "library.count",
            &[("shown", &shown.to_string()), ("total", &total.to_string())],
        )
    }
}

/// The sentence for a listing filtered into nothing, or `None` when nothing was filtered (R39/S5).
pub fn no_matches_line(query: &str, author: &str, t: &Translate) -> Option<String> {
    describe_no_matches(query, author, t)
}

/// The suggestions entry's label as Biblioteca draws it, or `None` when no entry is drawn (T23).
///
/// While suggestions are disabled the entry is not drawn at all — there is no way in, because the
/// route falls back to Biblioteca — not even as a count of zero.
pub fn suggestions_entry_label(
    suggestions_enabled: bool,
    count: Option<usize>,
    t: &Translate,
) -> Option<String> {
    if !suggestions_enabled {
        return None;
    }
    Some(suggestions_label(count, t))
}

/// The suggestions entry's own words in its three states (S8): "not answered", "nothing waiting",
/// and the count.
pub fn suggestions_label(count: Option<usize>, t: &Translate) -> String {
    match count {
        None => t.get("library.suggestions"),
        Some(0) => t.get("library.suggestionsNone"),
        Some(count) => t.with(
            "library.suggestionsPending",
            &[("count", &count.to_string())],
        ),
    }
}

/// Whether the two opening sections share one band (L11: from three per row).
pub fn band_is_wide(layout: WindowLayout) -> bool {
    layout != WindowLayout::Columns2
}

/// Whether the pager follows the content to the right edge (L11).
pub fn pager_is_right(layout: WindowLayout) -> bool {
    layout != WindowLayout::Columns2
}

/// Whether the pager draws in the larger full-screen scale.
pub fn pager_is_large(layout: WindowLayout) -> bool {
    layout == WindowLayout::Auto
}

/// Whether the three filters share one row (L11: only where the window has the width).
pub(crate) fn controls_share_row(layout: WindowLayout) -> bool {
    layout == WindowLayout::Auto
}

/// The width the screen has for its content inside its own two 16 px paddings.
pub fn content_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let width = window_width.unwrap_or(634.0).max(0.0) as f32;
    let side = nav_mode(layout, Some(width as f64)) == NavMode::Side;
    let sidebar = if side { SIDEBAR_WIDTH } else { 0.0 };
    (width - sidebar - 2.0 * theme::space_4().as_f32()).max(0.0)
}

/// The two columns of the opening band: the continue card and the recent list (S16, L11).
///
/// The two columns end on one line and the taller sets the height, which is why the continue card
/// takes the slightly larger share (1.15 : 1) the board draws.
pub fn band_widths(layout: WindowLayout, window_width: Option<f64>) -> (f32, f32) {
    let available = (content_width(layout, window_width) - theme::space_3().as_f32()).max(0.0);
    (available * 1.15 / 2.15, available / 2.15)
}

/// The width a selector's option list draws at, matching the field it hangs from.
pub fn select_menu_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let available = content_width(layout, window_width);
    let gap = theme::space_2().as_f32();
    let width = if controls_share_row(layout) {
        // L11: the query takes twice the room of each selector, so the four shares split what two
        // gaps leave.
        (available - 2.0 * gap) / 4.0
    } else {
        // The query owns its row; the two selectors share the one below it.
        (available - gap) / 2.0
    };
    width.max(0.0)
}

/// The authors the selector offers, by index: "all" first, then every author the cards show (R39/S2).
pub fn author_values(entries: &[LibraryEntry], locale: &str) -> Vec<String> {
    let mut values = vec![ALL_AUTHORS.to_string()];
    values.extend(filter_authors(entries, locale));
    values
}

/// The controls the screen is holding, with the search field's focus and whichever selector is open.
pub struct LibraryState {
    /// The reader's filter, order and page.
    pub controls: LibraryControls,
    /// The selector whose option list is open, if any.
    pub open_select: Option<SelectKind>,
    /// The search field's focus handle.
    pub search_focus: FocusHandle,
    /// The search field's caret and selection (T15).
    pub search_edit: FieldState,
    /// The search field's text-input adapter (T15).
    pub search_input: Entity<FieldInput>,
    /// The option the open selector's arrows are on (T15).
    pub select_highlight: Option<usize>,
    /// The open selector's own focus handle, so its arrows and Escape reach it (T15).
    pub select_focus: FocusHandle,
    /// Keeps the open selector's highlighted option scrolled into view (T15).
    pub select_scroll: ScrollHandle,
}

impl LibraryState {
    /// The screen as it opens, with a focus handle for its search field.
    pub fn new(cx: &mut App, link: text_input::FieldLink) -> Self {
        let search_focus = cx.focus_handle();
        let search_input = cx.new(|_| FieldInput::new(link, search_focus.clone()));
        Self {
            controls: LibraryControls::new(),
            open_select: None,
            search_focus,
            search_edit: FieldState::new(),
            search_input,
            select_highlight: None,
            select_focus: cx.focus_handle(),
            select_scroll: ScrollHandle::new(),
        }
    }

    /// Returns the screen's controls to how they open, closed selector included.
    pub fn reset(&mut self) {
        self.controls.reset();
        self.search_edit.reset();
        self.open_select = None;
        self.select_highlight = None;
    }
}

/// What Biblioteca's controls do in the shell.
pub struct LibraryActions {
    /// Opens the document in the reader.
    pub open_document: CardAction,
    /// Opens the document's containing folder.
    pub open_folder: CardAction,
    /// Opens the document editor for one row.
    pub edit_document: CardAction,
    /// Routes to the suggestions screen.
    pub open_suggestions: WindowAction,
    /// Focuses the search field.
    pub search_focus: WindowAction,
    /// One keystroke in the search field.
    pub search_key: FieldKeyAction,
    /// One pointer gesture in the search field.
    pub search_pointer: FieldPointerAction,
    /// One keystroke in whichever selector's option list is open.
    pub select_key: ValueAction<PopoverKey>,
    /// Toggles one selector's option list.
    pub toggle_select: ValueAction<SelectKind>,
    /// Chooses one author from the selector, or "all".
    pub choose_author: StrAction,
    /// Chooses one order from the selector.
    pub choose_sort: ValueAction<SortKey>,
    /// Turns to one page.
    pub turn_to: ValueAction<i64>,
}

/// The shell state Biblioteca draws from for a frame.
pub struct LibraryScreenView<'a> {
    pub state: &'a LibraryState,
    pub entries: &'a [LibraryEntry],
    pub in_flight: bool,
    pub error: Option<&'a FailureReason>,
    pub layout: WindowLayout,
    pub window_width: Option<f64>,
    pub locale: &'a str,
    pub t: Translate,
    pub covers: &'a CoverCache,
    pub suggestions_enabled: bool,
    pub suggestions_count: Option<usize>,
    pub actions: &'a LibraryActions,
    pub window: &'a mut Window,
}

/// Renders Biblioteca over the listing the shell holds.
pub fn render(view: LibraryScreenView<'_>) -> AnyElement {
    let LibraryScreenView {
        state,
        entries,
        in_flight,
        error,
        layout,
        window_width,
        locale,
        t,
        covers,
        suggestions_enabled,
        suggestions_count,
        actions,
        window,
    } = view;
    let card_actions = CardActions {
        open_document: &actions.open_document,
        open_folder: &actions.open_folder,
        edit_document: &actions.edit_document,
    };
    let root = interface_font_size(layout) as f32;
    let body = library_body(entries, in_flight, error, &t);
    let paged = if body == LibraryBody::Content {
        Some(state.controls.paged(entries, locale, layout))
    } else {
        None
    };

    // The heading, the count under it when there is a listing to count, and the way to the queue
    // beside the title rather than on a row of its own (S8/L10).
    let mut title_text = div().flex().flex_col().min_w(px(0.0)).child(heading(&t));
    if let Some(paged) = paged.as_ref() {
        title_text = title_text.child(
            div()
                .mt(px(-0.35 * root))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(count_line(
                    entries.len(),
                    paged.total,
                    &t,
                ))),
        );
    }
    let mut title_row = div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(0.75 * root))
        .w_full()
        .child(title_text);
    // T23: with suggestions disabled there is no way in, so the entry is not drawn at all.
    if let Some(label) = suggestions_entry_label(suggestions_enabled, suggestions_count, &t) {
        let open_suggestions = actions.open_suggestions.clone();
        title_row = title_row.child(
            div()
                .id("library-suggestions-entry")
                .flex_none()
                .px(px(0.7 * root))
                .py(px(0.4 * root))
                .rounded(theme::r_sm())
                .bg(theme::surface_2())
                .text_size(theme::text_xs())
                .font_weight(theme::weight_semibold())
                .text_color(theme::fg())
                .cursor_pointer()
                .hover(|style| style.bg(theme::brand_mid()).text_color(theme::fg_on_loud()))
                .on_click(move |_event, window, cx| open_suggestions(window, cx))
                .child(SharedString::from(label)),
        );
    }

    let mut screen = div()
        .flex()
        .flex_col()
        .gap(px(0.75 * root))
        .w_full()
        .child(title_row);

    match body {
        LibraryBody::Loading(line) | LibraryBody::Empty(line) => {
            screen = screen.child(state_line(line, false));
        }
        LibraryBody::Error(line) => {
            screen = screen.child(state_line(line, true));
        }
        LibraryBody::Content => {
            screen = screen.child(controls_row(
                state,
                entries,
                layout,
                window_width,
                locale,
                root,
                t,
                actions,
                window,
            ));

            // S9: the two opening sections, omitted entirely when their selection is empty.
            let continuing = continue_reading(entries, &t);
            let recent = recent_works(
                entries,
                continuing.as_ref().map(|work| &work.entry),
                RECENT_LIMIT,
            );
            if continuing.is_some() || !recent.is_empty() {
                screen = screen.child(band(
                    continuing.as_ref(),
                    &recent,
                    layout,
                    window_width,
                    root,
                    t,
                    covers,
                    actions,
                ));
            }

            if let Some(paged) = paged.as_ref() {
                if paged.total == 0 {
                    let chosen = state.controls.chosen_author(entries, locale);
                    if let Some(line) = no_matches_line(&state.controls.query, &chosen, &t) {
                        screen = screen.child(state_line(line, false));
                    }
                } else {
                    if paged.page_count > 1 {
                        screen = screen.child(pager(
                            "library",
                            "top",
                            paged,
                            layout,
                            root,
                            t.get("library.pagination"),
                            &t,
                            &actions.turn_to,
                        ));
                    }
                    screen = screen.child(book_grid::render_grid(
                        "library",
                        &paged.items,
                        layout,
                        window_width,
                        t,
                        covers,
                        &card_actions,
                    ));
                    if paged.page_count > 1 {
                        screen = screen.child(pager(
                            "library",
                            "bottom",
                            paged,
                            layout,
                            root,
                            t.get("library.pagination"),
                            &t,
                            &actions.turn_to,
                        ));
                    }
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
        .child(SharedString::from(t.get("library.heading")))
}

/// One of the screen's state sentences: muted, or the danger colour for the listing's failure.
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

/// The section name as an eyebrow: small caps is what says this names the section below it.
fn eyebrow(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .font_weight(theme::weight_semibold())
        .text_color(theme::fg())
        .child(SharedString::from(text.to_uppercase()))
}

/// The three controls: the search field, the author selector and the order (R39/S1).
#[allow(clippy::too_many_arguments)]
fn controls_row(
    state: &LibraryState,
    entries: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    locale: &str,
    root: f32,
    t: Translate,
    actions: &LibraryActions,
    window: &mut Window,
) -> AnyElement {
    let share_row = controls_share_row(layout);
    let menu_width = select_menu_width(layout, window_width);

    let placeholder = t.get("library.filterPlaceholder");
    let filter_label = t.get("library.filterLabel");
    let search = text_input::render_field(
        SharedString::from("library-search"),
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
        .child(field_label(filter_label))
        .child(search);
    search_label = if share_row {
        search_label
            .flex_basis(px(0.0))
            .flex_grow(2.0)
            .flex_shrink(1.0)
    } else {
        search_label.flex_basis(relative(1.0)).flex_grow_0()
    };

    let chosen = state.controls.chosen_author(entries, locale);
    let author_options: Vec<(String, String)> = author_values(entries, locale)
        .into_iter()
        .map(|value| {
            let label = if value == ALL_AUTHORS {
                t.get("library.authorAll")
            } else {
                value.clone()
            };
            (value, label)
        })
        .collect();
    let author_label = if chosen.is_empty() {
        t.get("library.authorAll")
    } else {
        chosen.clone()
    };
    let toggle_author = actions.toggle_select.clone();
    let choose_author = actions.choose_author.clone();
    let author_open = state.open_select == Some(SelectKind::Author);
    let author_field = selector(
        "library-author",
        t.get("library.authorLabel"),
        author_label,
        &chosen,
        author_options,
        author_open,
        if author_open {
            state.select_highlight
        } else {
            None
        },
        &state.select_focus,
        &state.select_scroll,
        menu_width,
        root,
        Rc::new(move |window, cx| toggle_author(SelectKind::Author, window, cx)),
        actions.select_key.clone(),
        choose_author,
    );

    let sort_options: Vec<(String, String)> = SORT_KEYS
        .iter()
        .map(|key| {
            (
                key.as_str().to_string(),
                t.get(&format!("library.sort.{}", key.as_str())),
            )
        })
        .collect();
    let toggle_sort = actions.toggle_select.clone();
    let choose_sort = actions.choose_sort.clone();
    let sort_open = state.open_select == Some(SelectKind::Sort);
    let sort_field = selector(
        "library-sort",
        t.get("library.sortLabel"),
        t.get(&format!("library.sort.{}", state.controls.sort.as_str())),
        state.controls.sort.as_str(),
        sort_options,
        sort_open,
        if sort_open {
            state.select_highlight
        } else {
            None
        },
        &state.select_focus,
        &state.select_scroll,
        menu_width,
        root,
        Rc::new(move |window, cx| toggle_sort(SelectKind::Sort, window, cx)),
        actions.select_key.clone(),
        Rc::new(move |value: &str, window, cx| {
            if let Some(key) = SORT_KEYS.iter().copied().find(|key| key.as_str() == value) {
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
        .child(grow_selector(author_field))
        .child(grow_selector(sort_field));
    if !share_row {
        row = row.flex_wrap();
    }
    row.into_any_element()
}

/// A selector's label above its field; both selectors share one shape and one share of the row.
pub(crate) fn grow_selector(field: AnyElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .flex_basis(px(0.0))
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .child(field)
}

/// The small label above one field.
pub(crate) fn field_label(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .text_color(theme::fg_subtle())
        .child(SharedString::from(text))
}

/// One selector: the label, the field that names the current choice, and the list it opens.
///
/// Shared with the suggestions screen, whose order selector is the same control.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selector(
    id_prefix: &str,
    label: String,
    current_label: String,
    selected_value: &str,
    options: Vec<(String, String)>,
    open: bool,
    highlight: Option<usize>,
    focus: &FocusHandle,
    scroll: &ScrollHandle,
    menu_width: f32,
    root: f32,
    on_toggle: WindowAction,
    on_key: ValueAction<PopoverKey>,
    on_choose: StrAction,
) -> AnyElement {
    let mut field = div()
        .id(SharedString::from(format!("{id_prefix}-field")))
        .track_focus(focus)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(7.0))
        .w_full()
        .h(px(40.0))
        .px(px(0.55 * root))
        .border_1()
        .border_color(if open {
            theme::line_focus()
        } else {
            theme::line_strong()
        })
        .rounded(theme::r_sm())
        .bg(theme::field_bg())
        .text_size(theme::text_sm())
        .text_color(theme::fg())
        .cursor_pointer()
        .hover(|style| style.border_color(theme::line_strong()))
        .aria_label(SharedString::from(label.clone()))
        .aria_expanded(open)
        .on_click(move |_event, window, cx| on_toggle(window, cx))
        .child(
            div()
                .min_w(px(0.0))
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(current_label)),
        )
        .child(
            div().flex_none().text_color(theme::fg_muted()).child(
                svg()
                    .data(ICON_CARET)
                    .size(px(12.0))
                    .text_color(theme::fg_muted()),
            ),
        );

    if open {
        let on_key = on_key.clone();
        field = field.on_key_down(move |event, window, cx| {
            let key = popover::popover_key(event);
            if key != PopoverKey::None {
                cx.stop_propagation();
                on_key(key, window, cx);
            }
        });
    }

    let mut holder = div().relative().w_full().min_w(px(0.0)).child(field);

    if open {
        let mut menu = div()
            .id(SharedString::from(format!("{id_prefix}-menu")))
            .flex()
            .flex_col()
            .gap(px(1.6))
            .p(px(3.2))
            .w(px(menu_width))
            .max_h(px(240.0))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .border_1()
            .border_color(theme::glass_border())
            .rounded(theme::r_md())
            .bg(theme::menu_bg())
            .shadow(theme::menu_shadow())
            .occlude();
        for (index, (value, option_label)) in options.into_iter().enumerate() {
            let choose = on_choose.clone();
            let chosen_value = value.clone();
            let is_highlighted = highlight == Some(index);
            // The chosen row is marked the way the reader's zoom menu marks its own: brighter text
            // and a trailing check, so the list says what is in force and not only where the pointer
            // or the arrow keys are.
            let is_selected = value == selected_value;
            let mut row = div()
                .id(SharedString::from(format!("{id_prefix}-option-{index}")))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(8.8))
                .py(px(5.6))
                .rounded(theme::r_xs())
                .text_size(theme::text_sm())
                .text_color(if is_selected {
                    theme::fg()
                } else {
                    theme::fg_muted()
                })
                .cursor_pointer()
                .aria_selected(is_selected)
                .hover(|style| style.bg(theme::menu_row_hover()).text_color(theme::fg()))
                .on_click(move |_event, window, cx| choose(&chosen_value, window, cx))
                .child(SharedString::from(option_label));
            if is_selected {
                row = row.child(
                    svg()
                        .data(ICON_CHECK)
                        .size(px(12.0))
                        .text_color(theme::fg()),
                );
            }
            if is_highlighted {
                row = row.bg(theme::menu_row_hover());
            }
            menu = menu.child(row);
        }
        holder = holder.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(0.0), px(4.0)))
                .snap_to_window_with_margin(px(8.0))
                .child(menu),
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(4.8))
        .min_w(px(0.0))
        .child(field_label(label))
        .child(holder)
        .into_any_element()
}

/// The two opening sections: the work in progress and what was opened recently (S9).
#[allow(clippy::too_many_arguments)]
fn band(
    continuing: Option<&ContinueReading>,
    recent: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    root: f32,
    t: Translate,
    covers: &CoverCache,
    actions: &LibraryActions,
) -> AnyElement {
    let wide = band_is_wide(layout);
    let mut section = div().flex().gap(px(0.75 * root)).min_w(px(0.0));

    if wide {
        let (continue_width, recent_width) = band_widths(layout, window_width);
        section = section.flex_row().items_stretch();
        if let Some(work) = continuing {
            section = section.child(
                continue_section(work, wide, root, &t, covers, actions).w(px(continue_width)),
            );
        }
        if !recent.is_empty() {
            section = section
                .child(recent_section(recent, root, &t, covers, actions).w(px(recent_width)));
        }
    } else {
        section = section.flex_col();
        if let Some(work) = continuing {
            section = section.child(continue_section(work, wide, root, &t, covers, actions));
        }
        if !recent.is_empty() {
            section = section.child(recent_section(recent, root, &t, covers, actions));
        }
    }
    section.into_any_element()
}

/// The work in progress with its one way to continue.
fn continue_section(
    work: &ContinueReading,
    wide: bool,
    root: f32,
    t: &Translate,
    covers: &CoverCache,
    actions: &LibraryActions,
) -> gpui::Div {
    let title = display_title(&work.entry).to_string();
    let cover: AnyElement = match covers.path(&work.entry) {
        Some(path) => div()
            .flex_none()
            .w(px(54.0))
            .aspect_ratio(9.0 / 11.0)
            .overflow_hidden()
            .border_1()
            .border_color(theme::line_strong())
            .rounded(theme::r_sm())
            .bg(theme::surface_2())
            .child(img(path).size_full().object_fit(ObjectFit::Cover))
            .into_any_element(),
        None => div()
            .flex_none()
            .w(px(54.0))
            .aspect_ratio(9.0 / 11.0)
            .border_1()
            .border_color(theme::line_strong())
            .rounded(theme::r_sm())
            .bg(theme::surface_2())
            .into_any_element(),
    };

    let mut meta = div().flex().flex_col().flex_1().min_w(px(0.0)).child(
        div()
            .text_size(theme::text_base())
            .font_weight(theme::weight_semibold())
            .line_height(px(17.5))
            .text_color(theme::fg())
            .whitespace_nowrap()
            .text_ellipsis()
            .child(SharedString::from(title.clone())),
    );
    if let Some(author) = describe_authors(&work.entry.authors, t) {
        meta = meta.child(
            div()
                .mt(px(1.0))
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(
                    t.with("library.author", &[("author", &author)]),
                )),
        );
    }
    if let Some(bar) = work.bar.as_ref() {
        let fill_color = book_card::parse_rgb(&bar.color).unwrap_or_else(theme::fg_muted);
        meta = meta.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(0.5 * root))
                .mt(px(0.4 * root))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(4.0))
                        .rounded_full()
                        .bg(theme::surface_3())
                        .overflow_hidden()
                        .child(
                            div()
                                .h(px(4.0))
                                .w(relative(bar.fraction.clamp(0.0, 1.0) as f32))
                                .rounded_full()
                                .bg(fill_color),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::text_xs())
                        .text_color(theme::fg())
                        .child(SharedString::from(bar.percent.clone())),
                ),
        );
    }
    meta = meta.child(
        div()
            .mt(px(1.0))
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .whitespace_nowrap()
            .text_ellipsis()
            .child(SharedString::from(work.position.clone())),
    );

    let hero_main = div()
        .flex()
        .flex_row()
        .flex_1()
        .items_start()
        .gap(px(0.75 * root))
        .min_w(px(0.0))
        .child(cover)
        .child(meta);

    let open = actions.open_document.clone();
    let entry = work.entry.clone();
    let resume_label = t.get("library.continueResume");
    let mut resume = div()
        .id("library-continue-resume")
        .flex_none()
        .min_h(px(2.2 * root))
        .px(px(0.8 * root))
        .rounded_full()
        .bg(theme::fg())
        .text_size(theme::text_xs())
        .font_weight(theme::weight_semibold())
        .text_color(theme::fg_on_loud())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(theme::loud_pill_hover()))
        .aria_label(SharedString::from(format!("{resume_label} {title}")))
        .on_click(move |_event, window, cx| open(&entry, window, cx))
        .child(SharedString::from(resume_label));
    resume = if wide {
        resume.self_end()
    } else {
        resume.self_center()
    };

    let mut hero = div()
        .flex()
        .flex_row()
        .w_full()
        .flex_1()
        .gap(px(0.5 * root))
        .mt(px(0.5 * root))
        .py(px(0.6 * root))
        .px(px(0.7 * root))
        .border_1()
        .border_color(theme::glass_border())
        .rounded(theme::r_lg())
        .bg(theme::surface_1())
        .child(hero_main)
        .child(resume);
    hero = if wide {
        hero.items_start()
    } else {
        hero.items_center()
    };

    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .child(eyebrow(t.get("library.continue")))
        .child(hero)
}

/// The recently opened works as compact actions, most recent first.
fn recent_section(
    recent: &[LibraryEntry],
    root: f32,
    t: &Translate,
    covers: &CoverCache,
    actions: &LibraryActions,
) -> gpui::Div {
    let mut list = div()
        .flex()
        .flex_col()
        .flex_1()
        .mt(px(0.5 * root))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
        .bg(theme::surface())
        .overflow_hidden();

    for (index, item) in recent.iter().enumerate() {
        let view = describe_progress_view(item, t);
        let fill_color = book_card::parse_rgb(&view.color).unwrap_or_else(theme::fg_muted);
        let thumb: AnyElement = match covers.path(item) {
            Some(path) => div()
                .flex_none()
                .w(px(22.0))
                .aspect_ratio(9.0 / 11.0)
                .overflow_hidden()
                .border_1()
                .border_color(theme::line_strong())
                .rounded(theme::r_xs())
                .bg(theme::surface_2())
                .child(img(path).size_full().object_fit(ObjectFit::Cover))
                .into_any_element(),
            None => div()
                .flex_none()
                .w(px(22.0))
                .aspect_ratio(9.0 / 11.0)
                .border_1()
                .border_color(theme::line_strong())
                .rounded(theme::r_xs())
                .bg(theme::surface_2())
                .into_any_element(),
        };
        let open = actions.open_document.clone();
        let entry = item.clone();
        let mut row = div()
            .id(SharedString::from(format!("library-recent-{}", item.id)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(0.5 * root))
            .w_full()
            .py(px(0.35 * root))
            .px(px(0.5 * root))
            .cursor_pointer()
            .hover(|style| style.bg(theme::surface_1()))
            .aria_label(SharedString::from(
                t.with("card.openDocument", &[("title", display_title(item))]),
            ))
            .on_click(move |_event, window, cx| open(&entry, window, cx))
            .child(thumb)
            .child(
                div().flex().flex_col().flex_1().min_w(px(0.0)).child(
                    div()
                        .text_size(theme::text_xs())
                        .font_weight(theme::weight_semibold())
                        .line_height(px(14.3))
                        .text_color(theme::fg())
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(SharedString::from(display_title(item).to_string())),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(theme::text_xs())
                            .text_color(theme::fg())
                            .child(SharedString::from(view.marker.clone())),
                    )
                    .child(
                        div()
                            .w(px(34.0))
                            .h(px(3.0))
                            .rounded_full()
                            .bg(theme::surface_3())
                            .overflow_hidden()
                            .child(
                                div()
                                    .h(px(3.0))
                                    .w(relative(view.fraction.clamp(0.0, 1.0) as f32))
                                    .bg(fill_color),
                            ),
                    ),
            );
        if index > 0 {
            row = row.border_t_1().border_color(theme::line());
        }
        list = list.child(row);
    }

    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .child(eyebrow(t.get("library.recent")))
        .child(list)
}

/// One copy of the page controls (R10, L27), drawn above and below the grid.
///
/// Shared with the suggestions screen so a page means the same thing on both: `id_prefix` names the
/// screen whose element ids these are and `pagination_label` is the catalogue's name for its pager.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pager<T>(
    id_prefix: &str,
    slot: &str,
    paged: &LibraryPage<T>,
    layout: WindowLayout,
    root: f32,
    pagination_label: String,
    t: &Translate,
    on_turn: &ValueAction<i64>,
) -> AnyElement {
    if paged.page_count <= 1 {
        return div().into_any_element();
    }
    let large = pager_is_large(layout);
    let gap = if large { 0.25 } else { 0.15 } * root;
    let button_width = if large { 2.4 } else { 1.9 } * root;
    let button_height = button_width;

    let mut strip = div()
        .id(SharedString::from(format!("{id_prefix}-{slot}-pager")))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(gap))
        .mt(px(0.4 * root))
        .mb(px(0.4 * root))
        .w_full()
        .text_size(if large {
            theme::text_base()
        } else {
            theme::text_sm()
        })
        .text_color(theme::fg_muted())
        .aria_label(SharedString::from(pagination_label));
    strip = if pager_is_right(layout) {
        strip.justify_end()
    } else {
        strip.justify_center()
    };

    // The previous arrow: disabled on the first page rather than hidden.
    let prev_disabled = paged.page <= 1;
    let prev_turn = on_turn.clone();
    let prev_target = paged.page as i64 - 1;
    strip = strip.child(nav_button(
        format!("{id_prefix}-{slot}-previous"),
        button_width,
        button_height,
        large,
        prev_disabled,
        t.get("library.previousPage"),
        prev_turn,
        prev_target,
        ICON_PREV,
    ));

    for (index, page_slot) in page_window(paged.page as i64, paged.page_count as i64, 1)
        .into_iter()
        .enumerate()
    {
        match page_slot {
            PageSlot::Gap => {
                let width = if large { 1.4 } else { 1.1 } * root;
                strip = strip.child(
                    div()
                        .flex()
                        .justify_center()
                        .min_w(px(width))
                        .text_color(theme::fg_subtle())
                        .child(SharedString::from("…")),
                );
            }
            PageSlot::Page(number) => {
                let current = number == paged.page;
                let turn = on_turn.clone();
                let target = number as i64;
                let mut button = div()
                    .id(SharedString::from(format!(
                        "{id_prefix}-{slot}-page-{index}-{number}"
                    )))
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(px(button_width))
                    .h(px(button_height))
                    .px(px(if large { 8.0 } else { 0.4 * root }))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .rounded(theme::r_sm())
                    .text_size(theme::text_xs())
                    .text_color(theme::fg_muted())
                    .cursor_pointer()
                    .aria_label(SharedString::from(
                        t.with("library.page", &[("page", &number.to_string())]),
                    ))
                    .on_click(move |_event, window, cx| turn(target, window, cx))
                    .child(SharedString::from(number.to_string()));
                if current {
                    button = button
                        .bg(theme::brand_mid())
                        .text_color(theme::fg_on_loud())
                        .font_weight(theme::weight_semibold())
                        .shadow(theme::current_page_shadow());
                } else {
                    button =
                        button.hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()));
                }
                strip = strip.child(button);
            }
        }
    }

    // The next arrow: disabled on the last page.
    let next_disabled = paged.page >= paged.page_count;
    let next_turn = on_turn.clone();
    let next_target = paged.page as i64 + 1;
    strip = strip.child(nav_button(
        format!("{id_prefix}-{slot}-next"),
        button_width,
        button_height,
        large,
        next_disabled,
        t.get("library.nextPage"),
        next_turn,
        next_target,
        ICON_NEXT,
    ));

    strip.into_any_element()
}

/// One arrow of the pager: a quiet square button that steps one page.
#[allow(clippy::too_many_arguments)]
fn nav_button(
    id: String,
    width: f32,
    height: f32,
    large: bool,
    disabled: bool,
    aria_label: String,
    turn: ValueAction<i64>,
    target: i64,
    icon: &'static [u8],
) -> impl IntoElement {
    let root = if large { 18.0 } else { 16.0 };
    let mut button = div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(width))
        .h(px(height))
        .px(px(if large { 8.0 } else { 0.4 * root }))
        .border_1()
        .border_color(gpui::transparent_black())
        .rounded(theme::r_sm())
        .text_color(theme::fg_subtle())
        .aria_label(SharedString::from(aria_label))
        .child(
            svg()
                .data(icon)
                .size(px(14.0))
                .text_color(theme::fg_subtle()),
        );
    if disabled {
        button = button.opacity(0.45).cursor_default();
    } else {
        button = button.cursor_pointer().on_click(move |_event, window, cx| {
            turn(target, window, cx);
        });
    }
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn entry(id: i64, title: &str, authors: &[&str]) -> LibraryEntry {
        LibraryEntry {
            id,
            path: format!("/library/{id}.pdf"),
            title: title.to_string(),
            user_title: None,
            authors: authors.iter().map(|name| name.to_string()).collect(),
            reader_authors: Vec::new(),
            pages: Some(10),
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        }
    }

    fn entries(count: usize) -> Vec<LibraryEntry> {
        (0..count)
            .map(|index| entry(index as i64 + 1, &format!("Document {index:02}"), &[]))
            .collect()
    }

    #[test]
    fn takes_the_four_bodies_in_the_screens_own_precedence() {
        let t = english();
        let failure = FailureReason {
            reason: "storage error: database is locked".to_string(),
            reason_code: Some("store-locked".to_string()),
        };
        let unknown = FailureReason {
            reason: "storage error: disk I/O error".to_string(),
            reason_code: None,
        };

        // The loader wins while the first read is running, even over a failure.
        assert_eq!(
            library_body(&[], true, None, &t),
            LibraryBody::Loading("Loading the library…".to_string())
        );
        assert_eq!(
            library_body(&[], true, Some(&failure), &t),
            LibraryBody::Loading("Loading the library…".to_string())
        );

        // A failure speaks the code the store classified, never the raw reason.
        assert_eq!(
            library_body(&[], false, Some(&failure), &t),
            LibraryBody::Error(
                "Could not load the library: Another Mirk window is using the data. Close it and try again."
                    .to_string()
            )
        );
        assert_eq!(
            library_body(&[], false, Some(&unknown), &t),
            LibraryBody::Error(
                "Could not load the library: Something failed and Mirk could not name the cause."
                    .to_string()
            )
        );
        // A failure is stated even over a listing that already has rows.
        assert!(matches!(
            library_body(&entries(2), false, Some(&failure), &t),
            LibraryBody::Error(_)
        ));

        // Nothing in flight and nothing to list is the empty library, in the catalogue's words.
        assert_eq!(
            library_body(&[], false, None, &t),
            LibraryBody::Empty("The library is empty. Scan a folder to add documents.".to_string())
        );
        // Rows and no failure is the library.
        assert_eq!(
            library_body(&entries(1), false, None, &t),
            LibraryBody::Content
        );
    }

    #[test]
    fn offers_the_suggestions_entry_in_the_three_queue_states() {
        let t = english();
        assert_eq!(suggestions_label(None, &t), "Suggestions");
        assert_eq!(suggestions_label(Some(0), &t), "No suggestions to review");
        assert_eq!(suggestions_label(Some(3), &t), "Suggestions: 3");
    }

    #[test]
    fn the_suggestions_entry_is_not_drawn_while_the_feature_is_off() {
        // T23: with suggestions disabled there is no way in, so Biblioteca draws no entry at all —
        // not even an empty one, and whatever the shell last held as a count.
        let en = english();
        let es = Locale::Es.translate();
        assert_eq!(
            suggestions_entry_label(true, None, &en).as_deref(),
            Some("Suggestions")
        );
        assert_eq!(
            suggestions_entry_label(true, Some(3), &en).as_deref(),
            Some("Suggestions: 3")
        );
        assert_eq!(
            suggestions_entry_label(true, Some(0), &es).as_deref(),
            Some("No hay sugerencias para revisar")
        );
        assert_eq!(suggestions_entry_label(false, Some(3), &en), None);
        assert_eq!(suggestions_entry_label(false, Some(0), &es), None);
        assert_eq!(suggestions_entry_label(false, None, &en), None);
    }

    #[test]
    fn states_the_count_as_a_fraction_only_when_something_is_hidden() {
        let t = english();
        assert_eq!(count_line(42, 42, &t), "42 documents");
        assert_eq!(count_line(42, 10, &t), "10 of 42");
    }

    #[test]
    fn composes_the_text_the_author_and_the_order_over_the_whole_listing() {
        let (locale, t) = ("en", english());
        let listing = vec![
            entry(1, "Cosmos", &["Carl Sagan"]),
            entry(2, "Ficciones", &["Jorge Luis Borges"]),
            entry(3, "Cosmos, Revised", &["Carl Sagan"]),
            entry(4, "El Aleph", &["Jorge Luis Borges"]),
        ];
        let mut controls = LibraryControls::new();
        assert_eq!(
            controls
                .visible(&listing, locale)
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [1, 3, 4, 2]
        );

        // The author the selector offers is the cards' own, sorted.
        assert_eq!(
            controls.authors(&listing, locale),
            ["Carl Sagan", "Jorge Luis Borges"]
        );

        // Text, author and order are one pipeline: each narrows the last, none replaces another.
        controls.query = "cosmos".to_string();
        controls.author_choice = "Carl Sagan".to_string();
        controls.sort = SortKey::Pages;
        assert_eq!(
            controls
                .visible(&listing, locale)
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [1, 3]
        );

        // Narrowing by an author who left the library falls back to "all" silently (R39/S4).
        controls.query.clear();
        controls.author_choice = "Nobody Here".to_string();
        assert_eq!(controls.chosen_author(&listing, locale), ALL_AUTHORS);
        assert_eq!(controls.visible(&listing, locale).len(), 4);

        // A query that matches an author's name finds their documents.
        controls.query = "borges".to_string();
        assert_eq!(
            controls
                .visible(&listing, locale)
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            [4, 2]
        );

        // And the screen's own sentence says what was filtered, query first.
        assert_eq!(
            no_matches_line("borges", "Carl Sagan", &t),
            Some("No document matches “borges”.".to_string())
        );
        assert_eq!(
            no_matches_line("  ", "Carl Sagan", &t),
            Some("No document by Carl Sagan.".to_string())
        );
        assert_eq!(no_matches_line("  ", ALL_AUTHORS, &t), None);
    }

    #[test]
    fn cuts_a_page_at_the_size_the_layout_names_and_keeps_the_filters_when_turning() {
        let (locale, t) = ("en", english());
        let listing = entries(30);
        let mut controls = LibraryControls::new();

        for (layout, expected) in [
            (WindowLayout::Columns2, 10),
            (WindowLayout::Columns3, 12),
            (WindowLayout::Columns4, 12),
            (WindowLayout::Auto, 14),
        ] {
            let page = controls.paged(&listing, locale, layout);
            assert_eq!(page.items.len(), expected, "{layout:?}");
            assert_eq!(page.total, 30);
            assert_eq!(page.page, 1);
        }

        // Turning to the second page keeps the listing and cuts the row's own size from it.
        controls.turn_to(2);
        let page = controls.paged(&listing, locale, WindowLayout::Columns2);
        assert_eq!(page.page, 2);
        assert_eq!(page.total, 30);
        assert_eq!(page.items.len(), 10);
        assert_eq!(page.page_count, 3);

        // A filter narrows the whole listing before the cut, and the requested page is clamped into
        // the pages that remain rather than emptying the screen.
        controls.query = "Document 1".to_string();
        let page = controls.paged(&listing, locale, WindowLayout::Columns2);
        assert_eq!(page.total, 10);
        assert_eq!(page.page, 1);
        assert_eq!(page.items.len(), 10);

        // A filter that leaves nothing names what was filtered (R39/S5).
        controls.query = "nothing matches this".to_string();
        let page = controls.paged(&listing, locale, WindowLayout::Columns2);
        assert_eq!(page.total, 0);
        assert_eq!(page.page_count, 1);
        assert_eq!(
            no_matches_line(&controls.query, ALL_AUTHORS, &t),
            Some("No document matches “nothing matches this”.".to_string())
        );
    }

    #[test]
    fn opens_again_from_the_top_when_the_screen_returns() {
        let listing = vec![entry(1, "Cosmos", &["Carl Sagan"])];
        let mut controls = LibraryControls::new();
        controls.query = "cos".to_string();
        controls.sort = SortKey::Progress;
        controls.author_choice = "Carl Sagan".to_string();
        controls.turn_to(3);

        controls.reset();
        assert_eq!(controls, LibraryControls::new());
        assert_eq!(controls.query, "");
        assert_eq!(controls.sort, SortKey::Title);
        assert_eq!(controls.author_choice, ALL_AUTHORS);
        assert_eq!(controls.page, 1);
        assert_eq!(
            controls.paged(&listing, "en", WindowLayout::Columns3).page,
            1
        );
    }

    #[test]
    fn places_the_band_the_pager_and_the_filters_by_the_windows_layout() {
        assert!(!band_is_wide(WindowLayout::Columns2));
        for layout in [
            WindowLayout::Columns3,
            WindowLayout::Columns4,
            WindowLayout::Auto,
        ] {
            assert!(band_is_wide(layout), "{layout:?}");
            assert!(pager_is_right(layout), "{layout:?}");
        }
        assert!(!pager_is_right(WindowLayout::Columns2));
        assert!(pager_is_large(WindowLayout::Auto));
        assert!(!pager_is_large(WindowLayout::Columns3));
        assert!(controls_share_row(WindowLayout::Auto));
        assert!(!controls_share_row(WindowLayout::Columns3));

        // S16/L11: the band's two columns share one line in the 1.15 : 1 the board draws.
        let (continue_width, recent_width) = band_widths(WindowLayout::Columns3, Some(634.0));
        assert!((continue_width - 315.58).abs() < 0.01, "{continue_width}");
        assert!((recent_width - 274.42).abs() < 0.01, "{recent_width}");
    }

    #[test]
    fn measures_a_selector_list_to_the_field_it_hangs_from() {
        // 634 px window minus the screen's two 16 px paddings: the two selects share a row below the
        // full-width query, and each takes half of what is left after the 8 px gap.
        let stacked = select_menu_width(WindowLayout::Columns3, Some(634.0));
        assert!((stacked - 297.0).abs() < 0.01, "{stacked}");
        // Full screen puts the three controls on one row, the query taking twice the room of each.
        let row = select_menu_width(WindowLayout::Auto, Some(634.0));
        assert!((row - 146.5).abs() < 0.01, "{row}");
    }
}
