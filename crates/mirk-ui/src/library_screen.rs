//! Biblioteca in the V2 boards 03 and 04 (S7 of `odd/tasks/mirk-v2.md`).
//!
//! The screen states its heading and the counts lede, keeps the hairline search/author/sort row and
//! its popovers, renders the pure cover grid (three columns windowed, seven maximized) and closes
//! with one hairline pager stating `1–9 de 26` beside quiet previous/next chevrons. The old
//! "Continuar leyendo" band and "Recientes" row are gone. An empty library shows the V2 empty plate
//! with the one loud "Agregar carpeta" action that routes to Ajustes.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, prelude::*, px, svg, AnchoredPositionMode, AnyElement, App,
    Entity, FocusHandle, IntoElement, ScrollHandle, SharedString, Window,
};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    author_filter, current_unix_seconds, describe_library_message, describe_no_matches,
    describe_page_range, filter_authors, filter_by_author, filter_entries, library_lede,
    library_view, paginate, sort_entries, FailureReason, LibraryEntry, LibraryPage, LibraryView,
    SortKey, ALL_AUTHORS, SORT_KEYS,
};
use mirk_ui_model::window::{library_page_size, screen_padding, WindowLayout};

pub use crate::actions::WindowAction;
use crate::actions::{NavigateAction, StrAction, ValueAction};
use crate::book_card::{CardAction, CardActions};
use crate::book_grid;
use crate::covers::CoverCache;
use crate::home_screen;
use crate::popover::{self, PopoverKey};
use crate::text_input::{self, FieldInput, FieldKeyAction, FieldPointerAction, FieldState};
use crate::theme;

const ICON_PREV: &[u8] = include_bytes!("../assets/icons/chevron_left.svg");
const ICON_NEXT: &[u8] = include_bytes!("../assets/icons/chevron_right.svg");
const ICON_CARET: &[u8] = include_bytes!("../assets/icons/chevron_down.svg");
const ICON_CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");
const ICON_SEARCH: &[u8] = include_bytes!("../assets/icons/search.svg");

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
            describe_library_message(entries, t).unwrap_or_else(|| t.get("library.emptyTitle")),
        ),
        _ => LibraryBody::Content,
    }
}

/// The sentence for a listing filtered into nothing, or `None` when nothing was filtered (R39/S5).
pub fn no_matches_line(query: &str, author: &str, t: &Translate) -> Option<String> {
    describe_no_matches(query, author, t)
}

/// The width the screen has for its content: the window minus the permanent rail and the screen's
/// own side padding, as the layout's board measures it.
pub fn content_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let width = window_width.unwrap_or(634.0).max(0.0) as f32;
    let padding = screen_padding(layout) as f32;
    (width - theme::RAIL_WIDTH - 2.0 * padding).max(0.0)
}

/// The width a selector's option list draws at, matching the quiet button it hangs from.
pub fn select_menu_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let available = content_width(layout, window_width);
    (available * 0.45).clamp(160.0, 280.0)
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
    pub actions: &'a LibraryActions,
    pub on_navigate: &'a NavigateAction,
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
        actions,
        on_navigate,
        window,
    } = view;
    let card_actions = CardActions {
        open_document: &actions.open_document,
        open_folder: &actions.open_folder,
        edit_document: &actions.edit_document,
    };
    let body = library_body(entries, in_flight, error, &t);
    let page_size = library_page_size(layout);

    let mut screen = div().flex().flex_col().w_full();

    if body == LibraryBody::Content {
        let now = current_unix_seconds();
        screen = screen.child(head_row(&t, Some(library_lede(entries, now, &t))));
        screen = screen.child(controls_row(
            state,
            entries,
            layout,
            window_width,
            locale,
            t,
            actions,
            window,
        ));
    } else {
        screen = screen.child(head_row(&t, None));
    }

    match body {
        LibraryBody::Loading(line) => {
            screen = screen.child(state_line(line, false));
        }
        LibraryBody::Error(line) => {
            screen = screen.child(state_line(line, true));
        }
        LibraryBody::Empty(_line) => {
            screen = screen.child(home_screen::empty_library(&t, on_navigate));
        }
        LibraryBody::Content => {
            let paged = state.controls.paged(entries, locale, layout);
            if paged.total == 0 {
                let chosen = state.controls.chosen_author(entries, locale);
                if let Some(line) = no_matches_line(&state.controls.query, &chosen, &t) {
                    screen = screen.child(state_line(line, false));
                }
            } else {
                screen = screen.child(div().mt(px(22.0)).w_full().child(book_grid::render_grid(
                    "library",
                    &paged.items,
                    layout,
                    window_width,
                    t,
                    covers,
                    &card_actions,
                )));
                if paged.page_count > 1 {
                    screen =
                        screen.child(pager("library", &paged, page_size, &t, &actions.turn_to));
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

/// The heading row: the display title and, under it, the counts lede (board 03).
fn head_row(t: &Translate, lede: Option<String>) -> impl IntoElement {
    let mut head = div().flex().flex_col().min_w(px(0.0)).child(heading(t));
    if let Some(lede) = lede {
        head = head.child(
            div()
                .mt(px(6.0))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(lede)),
        );
    }
    div()
        .flex()
        .flex_col()
        .w_full()
        .pb(px(16.0))
        .border_b_1()
        .border_color(theme::line())
        .child(head)
}

/// One of the screen's state sentences: muted, or the danger colour for the listing's failure.
fn state_line(text: String, is_error: bool) -> impl IntoElement {
    div()
        .mt(px(16.0))
        .w_full()
        .text_size(theme::text_base())
        .text_color(if is_error {
            theme::danger()
        } else {
            theme::fg_muted()
        })
        .child(SharedString::from(text))
}

/// The V2 Library controls row, below the heading and counts: a bordered search field with its
/// magnifier and two surface selectors carrying a small label, the current value and a chevron.
#[allow(clippy::too_many_arguments)]
fn controls_row(
    state: &LibraryState,
    entries: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    locale: &str,
    t: Translate,
    actions: &LibraryActions,
    window: &mut Window,
) -> AnyElement {
    let menu_width = select_menu_width(layout, window_width);
    let placeholder = t.get("library.filterPlaceholder");
    let filter_label = t.get("library.filterLabel");
    let focused = state.search_focus.is_focused(window);
    let search = text_input::render_field(
        SharedString::from("library-search"),
        &state.controls.query,
        &state.search_edit,
        &state.search_input,
        Some(&placeholder),
        SharedString::from(filter_label.clone()),
        &state.search_focus,
        focused,
        text_input::FieldLook::Standard,
        actions.search_focus.clone(),
        actions.search_key.clone(),
        actions.search_pointer.clone(),
    )
    .flex_1()
    .min_w(px(0.0))
    .h(px(34.0))
    .px(px(0.0))
    .border_0()
    .rounded(px(0.0))
    .bg(gpui::transparent_black());

    let focus_search = actions.search_focus.clone();
    let search_field = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .flex_1()
        .min_w(px(180.0))
        .max_w(px(320.0))
        .h(px(36.0))
        .px(px(12.0))
        .border_1()
        .border_color(if focused {
            theme::line_focus()
        } else {
            theme::line()
        })
        .rounded(theme::r_md())
        .bg(if focused {
            theme::surface_2()
        } else {
            theme::surface_1()
        })
        .text_color(theme::fg_muted())
        .hover(|style| {
            style
                .bg(theme::surface_2())
                .border_color(theme::line_strong())
        })
        .on_mouse_down(gpui::MouseButton::Left, move |_event, window, cx| {
            focus_search(window, cx);
        })
        .child(
            svg()
                .data(ICON_SEARCH)
                .size(px(16.0))
                .text_color(theme::fg_muted()),
        )
        .child(search);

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
        Rc::new(move |window, cx| toggle_sort(SelectKind::Sort, window, cx)),
        actions.select_key.clone(),
        Rc::new(move |value: &str, window, cx| {
            if let Some(key) = SORT_KEYS.iter().copied().find(|key| key.as_str() == value) {
                choose_sort(key, window, cx);
            }
        }),
    );

    div()
        .id("library-controls")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .mt(px(16.0))
        .h(px(36.0))
        .child(search_field)
        .child(author_field)
        .child(sort_field)
        .into_any_element()
}

/// One selector: a quiet button naming the current choice and the list it opens (boards 03–04).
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
        .gap(px(8.0))
        .flex_none()
        .h(px(36.0))
        .min_w(px(132.0))
        .max_w(px(190.0))
        .pl(px(12.0))
        .pr(px(8.0))
        .border_1()
        .border_color(if open {
            theme::line_strong()
        } else {
            theme::line()
        })
        .rounded(theme::r_md())
        .bg(if open {
            theme::surface_2()
        } else {
            theme::surface_1()
        })
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::surface_2())
                .border_color(theme::line_strong())
        })
        .aria_label(SharedString::from(label.clone()))
        .aria_expanded(open)
        .on_click(move |_event, window, cx| on_toggle(window, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .line_height(px(10.0))
                        .font_weight(theme::weight_medium())
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(label.to_uppercase())),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(15.0))
                        .font_weight(theme::weight_medium())
                        .text_color(theme::fg())
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(SharedString::from(current_label)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(24.0))
                .rounded(theme::r_xs())
                .bg(theme::surface_2())
                .text_color(theme::fg_muted())
                .child(
                    svg()
                        .data(ICON_CARET)
                        .size(px(14.0))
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

    let mut holder = div().relative().flex_none().min_w(px(0.0)).child(field);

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

    holder.into_any_element()
}

/// The single hairline pager at the bottom of the grid (boards 03–04): the range of documents on
/// this page out of the listing's total, beside quiet previous and next chevrons.
pub(crate) fn pager<T>(
    id_prefix: &str,
    paged: &LibraryPage<T>,
    page_size: usize,
    t: &Translate,
    on_turn: &ValueAction<i64>,
) -> AnyElement {
    let Some(range) = describe_page_range(paged, page_size, t) else {
        return div().into_any_element();
    };
    div()
        .id(SharedString::from(format!("{id_prefix}-pager")))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .mt(px(26.0))
        .pt(px(14.0))
        .border_t_1()
        .border_color(theme::line())
        .aria_label(SharedString::from(t.get("library.pagination")))
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(range)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(pager_button(
                    format!("{id_prefix}-previous"),
                    paged.page <= 1,
                    t.get("library.previousPage"),
                    ICON_PREV,
                    paged.page as i64 - 1,
                    on_turn,
                ))
                .child(pager_button(
                    format!("{id_prefix}-next"),
                    paged.page >= paged.page_count,
                    t.get("library.nextPage"),
                    ICON_NEXT,
                    paged.page as i64 + 1,
                    on_turn,
                )),
        )
        .into_any_element()
}

/// One quiet chevron of the pager: disabled at its end rather than hidden.
fn pager_button(
    id: String,
    disabled: bool,
    aria_label: String,
    icon: &'static [u8],
    target: i64,
    turn: &ValueAction<i64>,
) -> impl IntoElement {
    let mut button = div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .aria_label(SharedString::from(aria_label))
        .child(
            svg()
                .data(icon)
                .size(px(16.0))
                .text_color(theme::fg_muted()),
        );
    if disabled {
        button = button.opacity(0.45).cursor_default();
    } else {
        let turn = turn.clone();
        button = button
            .cursor_pointer()
            .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
            .on_click(move |_event, window, cx| turn(target, window, cx));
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
            LibraryBody::Empty("No documents yet".to_string())
        );
        // Rows and no failure is the library.
        assert_eq!(
            library_body(&entries(1), false, None, &t),
            LibraryBody::Content
        );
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
    fn cuts_a_page_at_the_board_rows_and_keeps_the_filters_when_turning() {
        let (locale, t) = ("en", english());
        let listing = entries(30);
        let mut controls = LibraryControls::new();

        // Boards 03 and 04: nine documents (three rows of three) windowed, fourteen maximized.
        for (layout, expected) in [(WindowLayout::Columns3, 9), (WindowLayout::Auto, 14)] {
            let page = controls.paged(&listing, locale, layout);
            assert_eq!(page.items.len(), expected, "{layout:?}");
            assert_eq!(page.total, 30);
            assert_eq!(page.page, 1);
        }

        // Turning to the second page keeps the listing and cuts the row's own size from it.
        controls.turn_to(2);
        let page = controls.paged(&listing, locale, WindowLayout::Columns3);
        assert_eq!(page.page, 2);
        assert_eq!(page.total, 30);
        assert_eq!(page.items.len(), 9);
        assert_eq!(page.page_count, 4);

        // A filter narrows the whole listing before the cut, and the requested page is clamped into
        // the pages that remain rather than emptying the screen.
        controls.query = "Document 1".to_string();
        let page = controls.paged(&listing, locale, WindowLayout::Columns3);
        assert_eq!(page.total, 10);
        assert_eq!(page.page_count, 2);
        assert_eq!(page.page, 2);
        assert_eq!(page.items.len(), 1);

        // A filter that leaves nothing names what was filtered (R39/S5).
        controls.query = "nothing matches this".to_string();
        let page = controls.paged(&listing, locale, WindowLayout::Columns3);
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
    fn measures_the_content_and_selector_lists_by_the_boards_padding() {
        // 634 px windowed minus the 56 px rail and two 24 px paddings: 530 px of content.
        assert!((content_width(WindowLayout::Columns3, Some(634.0)) - 530.0).abs() < 0.01);
        // 1440 px maximized minus the rail and two 48 px paddings: 1288 px.
        assert!((content_width(WindowLayout::Auto, Some(1440.0)) - 1288.0).abs() < 0.01);

        // The option list stays a comfortable width beside the quiet button it hangs from.
        let menu = select_menu_width(WindowLayout::Columns3, Some(634.0));
        assert!((menu - 238.5).abs() < 0.01, "{menu}");
        assert_eq!(select_menu_width(WindowLayout::Auto, Some(1920.0)), 280.0);
        assert_eq!(select_menu_width(WindowLayout::Auto, Some(200.0)), 160.0);
    }
}
