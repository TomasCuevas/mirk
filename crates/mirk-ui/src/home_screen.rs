//! Inicio: the heading, the first-run note and the three category carousels (`HomeScreen.svelte`).

use std::rc::Rc;

use gpui::{div, prelude::*, px, svg, AnyElement, App, Div, ScrollHandle, SharedString, Window};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    library_view, FailureReason, HomeCategory, LibraryEntry, LibraryView, HOME_CATEGORIES,
};
use mirk_ui_model::screens::{category_title, Screen};
use mirk_ui_model::window::{interface_font_size, WindowLayout};

use crate::book_card::{CardAction, CardActions};
use crate::book_grid::{self, GridGeometry};
use crate::covers::CoverCache;
use crate::theme;

const ICON_ARROW_RIGHT: &[u8] = include_bytes!("../assets/icons/arrow_right.svg");

/// What pressing a category's "full list" control does.
pub type CategoryAction = Rc<dyn Fn(HomeCategory, &mut Window, &mut App)>;
/// What pressing the first-run note's action does.
pub type NavigateAction = Rc<dyn Fn(Screen, &mut Window, &mut App)>;

/// The tile geometry each Inicio board measures at one layout and measured window width (S13, T21).
///
/// Inicio's carousel is a row of the grid's own columns inside the section panel, so it keeps the
/// grid's column count and gap and only the tile width shrinks to the panel's inner width: a strip
/// therefore shows the same number of works as a Biblioteca row at the same layout instead of one
/// more. The inset is what the panel takes from the row on both sides: its two side paddings and
/// its hairline border.
pub fn strip_geometry(layout: WindowLayout, window_width: Option<f64>) -> GridGeometry {
    let metrics = panel_metrics(layout);
    let inset = 2.0 * (metrics.padding_x + 1.0);
    book_grid::strip_geometry(layout, window_width, inset)
}

/// The air between a panel's head row and what it heads (S15), layout by layout.
pub fn head_gap(layout: WindowLayout) -> f32 {
    let root = interface_font_size(layout) as f32;
    match layout {
        WindowLayout::Columns2 | WindowLayout::Columns3 | WindowLayout::Columns4 => 0.75 * root,
        WindowLayout::Auto => 0.5 * root,
    }
}

/// The panel's padding and the margins around it, in logical pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PanelMetrics {
    pub padding_top: f32,
    pub padding_x: f32,
    pub padding_bottom: f32,
    pub margin_first: f32,
    pub margin_following: f32,
    pub margin_after_note: f32,
}

/// The metrics of one category panel at `layout` (`HomeScreen.svelte` `.carousel`).
pub fn panel_metrics(layout: WindowLayout) -> PanelMetrics {
    let root = interface_font_size(layout) as f32;
    match layout {
        WindowLayout::Columns2 => PanelMetrics {
            padding_top: 0.625 * root,
            padding_x: 0.6875 * root,
            padding_bottom: 0.75 * root,
            margin_first: 0.625 * root,
            margin_following: 0.875 * root,
            margin_after_note: 1.0 * root,
        },
        WindowLayout::Columns3 | WindowLayout::Columns4 => PanelMetrics {
            padding_top: 0.625 * root,
            padding_x: 0.75 * root,
            padding_bottom: 0.75 * root,
            margin_first: 0.625 * root,
            margin_following: 0.875 * root,
            margin_after_note: 1.0 * root,
        },
        WindowLayout::Auto => PanelMetrics {
            padding_top: 0.35 * root,
            padding_x: 0.75 * root,
            padding_bottom: 0.45 * root,
            margin_first: 0.5 * root,
            margin_following: 1.15 * root,
            margin_after_note: 1.0 * root,
        },
    }
}

/// The scroll handle each carousel keeps, so its arrows and the strip itself share one offset.
pub struct CarouselScrollers {
    handles: [ScrollHandle; 3],
}

impl CarouselScrollers {
    pub fn new() -> Self {
        Self {
            handles: [
                ScrollHandle::new(),
                ScrollHandle::new(),
                ScrollHandle::new(),
            ],
        }
    }

    pub fn get(&self, category: HomeCategory) -> &ScrollHandle {
        let index = HOME_CATEGORIES
            .iter()
            .position(|candidate| *candidate == category)
            .unwrap_or(0);
        &self.handles[index]
    }
}

impl Default for CarouselScrollers {
    fn default() -> Self {
        Self::new()
    }
}

fn state_line(text: String, is_error: bool) -> Div {
    div()
        .mt(px(16.0))
        .text_size(theme::text_base())
        .text_color(if is_error {
            theme::danger()
        } else {
            theme::fg_muted()
        })
        .child(SharedString::from(text))
}

/// The shell state Inicio draws from for a frame.
pub struct HomeView<'a> {
    pub entries: &'a [LibraryEntry],
    pub sections: &'a [(HomeCategory, Vec<LibraryEntry>)],
    pub in_flight: bool,
    pub error: Option<&'a FailureReason>,
    pub layout: WindowLayout,
    pub window_width: Option<f64>,
    pub t: Translate,
    pub scrollers: &'a CarouselScrollers,
    pub covers: &'a CoverCache,
    pub on_open_document: &'a CardAction,
    pub on_open_folder: &'a CardAction,
    pub on_edit_document: &'a CardAction,
    pub on_open_category: &'a CategoryAction,
    pub on_navigate: &'a NavigateAction,
}

/// Renders Inicio: its heading, the listing's states, the first-run note when there is nothing to show,
/// and the three category panels.
pub fn render(view: HomeView<'_>) -> AnyElement {
    let HomeView {
        entries,
        sections,
        in_flight,
        error,
        layout,
        window_width,
        t,
        scrollers,
        covers,
        on_open_document,
        on_open_folder,
        on_edit_document,
        on_open_category,
        on_navigate,
    } = view;
    let card_actions = CardActions {
        open_document: on_open_document,
        open_folder: on_open_folder,
        edit_document: on_edit_document,
    };
    let mut root = div().flex().flex_col().w_full().child(
        div()
            .font_family(theme::FONT_DISPLAY)
            .font_weight(theme::weight_regular())
            .text_size(theme::display())
            .line_height(px(33.0))
            .text_color(theme::fg())
            .child(SharedString::from(t.get("home.heading"))),
    );

    let view = library_view(entries, in_flight);
    if view == LibraryView::Loading {
        return root
            .child(state_line(t.get("library.loading"), false))
            .into_any_element();
    }
    if let Some(failure) = error {
        let message = t.error_sentence(failure.reason_code.as_deref());
        let line = t.with("library.error", &[("message", &message)]);
        return root.child(state_line(line, true)).into_any_element();
    }

    let nothing_to_show = sections.iter().all(|(_, items)| items.is_empty());
    let show_first_run = !in_flight && nothing_to_show;
    if show_first_run {
        let empty_library = entries.is_empty();
        let (title_key, body_key, action_key, target) = if empty_library {
            (
                "home.firstRun.emptyLibrary.title",
                "home.firstRun.emptyLibrary.body",
                "home.firstRun.emptyLibrary.action",
                Screen::Settings,
            )
        } else {
            (
                "home.firstRun.noRecords.title",
                "home.firstRun.noRecords.body",
                "home.firstRun.noRecords.action",
                Screen::Library,
            )
        };
        let navigate = on_navigate.clone();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.0))
                .mt(px(16.0))
                .pt(px(13.6))
                .pb(px(13.6))
                .pl(px(16.0))
                .pr(px(16.0))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_lg())
                .child(
                    div()
                        .text_size(theme::text_base())
                        .text_color(theme::fg())
                        .child(SharedString::from(t.get(title_key))),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(18.85))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(t.get(body_key))),
                )
                .child(
                    div()
                        .id("home-first-run-action")
                        .px(px(12.8))
                        .py(px(6.4))
                        .border_1()
                        .border_color(theme::line())
                        .rounded(theme::r_sm())
                        .bg(theme::surface_1())
                        .text_size(theme::text_sm())
                        .text_color(theme::fg())
                        .cursor_pointer()
                        .hover(|style| {
                            style
                                .bg(theme::surface_2())
                                .border_color(theme::line_strong())
                        })
                        .on_click(
                            move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                                navigate(target, window, cx)
                            },
                        )
                        .child(SharedString::from(t.get(action_key))),
                ),
        );
    }

    let metrics = panel_metrics(layout);
    let strip = strip_geometry(layout, window_width);
    let tile_width = strip.card_width;
    let head_gap = head_gap(layout);
    let full = layout == WindowLayout::Auto;
    let narrow = layout == WindowLayout::Columns2;
    let head_row_gap = if full { 18.0 } else { 12.0 };

    for (index, (category, items)) in sections.iter().enumerate() {
        let margin_top = if index == 0 {
            if show_first_run {
                metrics.margin_after_note
            } else {
                metrics.margin_first
            }
        } else {
            metrics.margin_following
        };
        let category_value = *category;
        let title = category_title(category_value, &t);
        let open = on_open_category.clone();
        let heading = div().flex_1().min_w(px(0.0)).child(
            div()
                .text_size(theme::text_sm())
                .font_weight(theme::weight_semibold())
                .line_height(px(16.9))
                .text_color(theme::fg())
                .child(SharedString::from(title.clone())),
        );
        let pill = div()
            .id(SharedString::from(format!(
                "home-more-{}",
                category.as_str()
            )))
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::space_1())
            .min_h(px(30.0))
            .px(theme::space_3())
            .border_1()
            .border_color(theme::line_strong())
            .rounded_full()
            .bg(theme::surface_1())
            .text_size(theme::text_sm())
            .font_weight(theme::weight_medium())
            .line_height(px(13.0))
            .text_color(theme::fg())
            .cursor_pointer()
            .hover(|style| style.bg(theme::surface_2()))
            .aria_label(SharedString::from(
                t.with("home.openCategoryLabel", &[("category", &title)]),
            ))
            .on_click(
                move |_event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    open(category_value, window, cx)
                },
            )
            .child(
                div()
                    .whitespace_nowrap()
                    .child(SharedString::from(t.get("home.openCategory"))),
            )
            .child(
                svg()
                    .data(ICON_ARROW_RIGHT)
                    .size(px(12.0))
                    .text_color(theme::fg()),
            );

        let head = div()
            .flex()
            .flex_row()
            .items_start()
            .justify_between()
            .gap(px(head_row_gap))
            .when(narrow, |row| row.flex_wrap())
            .child(heading)
            .child(pill);

        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(head_gap))
            .mt(px(margin_top))
            .pt(px(metrics.padding_top))
            .pb(px(metrics.padding_bottom))
            .pl(px(metrics.padding_x))
            .pr(px(metrics.padding_x))
            .border_1()
            .border_color(theme::line())
            .rounded(theme::r_panel())
            .bg(theme::surface())
            .child(head);

        if items.is_empty() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.2))
                    .w(px(tile_width))
                    .p(px(7.2))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::line())
                    .rounded(theme::r_lg())
                    .child(
                        div()
                            .w_full()
                            .aspect_ratio(9.0 / 11.0)
                            .border_1()
                            .border_color(theme::line())
                            .rounded(theme::r_md())
                            .bg(theme::surface_1()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .child(
                                div()
                                    .text_size(theme::text_xs())
                                    .text_color(theme::fg_subtle())
                                    .child(SharedString::from(t.get("home.categoryEmpty"))),
                            ),
                    ),
            );
        } else {
            let id_prefix = format!("home-{}", category.as_str());
            panel = panel.child(book_grid::render_strip(
                &id_prefix,
                items,
                strip,
                t,
                scrollers.get(*category),
                covers,
                &card_actions,
            ));
        }
        root = root.child(panel);
    }

    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_the_tile_width_each_board_measures() {
        // Each board's strip is the grid's own row inside the panel: the layout's window, minus the
        // screen's and the panel's side insets, over the layout's column count.
        let narrow = strip_geometry(WindowLayout::Columns2, Some(430.0));
        assert_eq!(narrow.columns, 2);
        assert!(
            (narrow.card_width - 182.2).abs() < 0.01,
            "{}",
            narrow.card_width
        );

        let medium = strip_geometry(WindowLayout::Columns3, Some(634.0));
        assert_eq!(medium.columns, 3);
        assert!(
            (medium.card_width - 185.6).abs() < 0.01,
            "{}",
            medium.card_width
        );

        let wide = strip_geometry(WindowLayout::Columns4, Some(838.0));
        assert_eq!(wide.columns, 4);
        assert!(
            (wide.card_width - 187.8).abs() < 0.01,
            "{}",
            wide.card_width
        );

        // Full screen has no count: the grid's auto-fill decides it (seven at 1920 px), and the strip
        // draws that many tiles inside the panel.
        let full = strip_geometry(WindowLayout::Auto, Some(1920.0));
        assert_eq!(full.columns, 7);
        assert!(
            (full.card_width - 229.314).abs() < 0.02,
            "{}",
            full.card_width
        );
    }

    /// The strip's own inner width at a measured window: the window minus the screen's two side
    /// paddings, the panel's two side paddings and its hairline border.
    fn strip_inner_width(layout: WindowLayout, window_width: f32) -> f32 {
        let metrics = panel_metrics(layout);
        window_width - 2.0 * theme::space_4().as_f32() - 2.0 * metrics.padding_x - 2.0
    }

    #[test]
    fn a_carousel_strip_shows_the_grids_own_column_count() {
        // The owner's report (T21): at two per row the strip showed three works, at three per row
        // four and at four per row five and a half. What fits across the strip has to be the grid's
        // column count at the same layout, no more.
        let cases = [
            (WindowLayout::Columns2, 430.0_f32),
            (WindowLayout::Columns3, 634.0),
            (WindowLayout::Columns4, 838.0),
            (WindowLayout::Auto, 1920.0),
            (WindowLayout::Auto, 634.0),
        ];
        for (layout, window) in cases {
            let strip = strip_geometry(layout, Some(window as f64));
            let inner = strip_inner_width(layout, window);
            // The tolerance keeps a float that lands just under the exact count from flooring down.
            let visible =
                ((inner + strip.gap) / (strip.card_width + strip.gap) + 0.001).floor() as usize;
            let columns = book_grid::grid_geometry(layout, Some(window as f64)).columns;
            assert_eq!(
                visible, columns,
                "{layout:?} at {window} px: {visible} tiles of {} px fit the strip, the grid has {columns} columns",
                strip.card_width
            );
            assert_eq!(strip.columns, columns, "{layout:?} at {window} px");
        }
    }

    #[test]
    fn states_the_head_to_strip_air_each_board_measures() {
        for layout in [
            WindowLayout::Columns2,
            WindowLayout::Columns3,
            WindowLayout::Columns4,
        ] {
            assert_eq!(head_gap(layout), 12.0);
        }
        assert_eq!(head_gap(WindowLayout::Auto), 9.0);
    }

    #[test]
    fn draws_the_panel_padding_and_margins_the_three_window_variants_measure() {
        let narrow = panel_metrics(WindowLayout::Columns2);
        assert_eq!(narrow.padding_top, 10.0);
        assert_eq!(narrow.padding_x, 11.0);
        assert_eq!(narrow.padding_bottom, 12.0);
        assert_eq!(narrow.margin_first, 10.0);
        assert_eq!(narrow.margin_following, 14.0);
        assert_eq!(narrow.margin_after_note, 16.0);

        let wide = panel_metrics(WindowLayout::Columns3);
        assert_eq!(wide.padding_x, 12.0);
        assert_eq!(wide.margin_first, 10.0);
        assert_eq!(wide.margin_following, 14.0);

        let full = panel_metrics(WindowLayout::Auto);
        for (actual, expected) in [
            (full.padding_top, 6.3),
            (full.padding_x, 13.5),
            (full.padding_bottom, 8.1),
            (full.margin_first, 9.0),
            (full.margin_following, 20.7),
            (full.margin_after_note, 18.0),
        ] {
            assert!((actual - expected).abs() < 0.01, "{actual} vs {expected}");
        }
    }

    #[test]
    fn a_carousel_scroller_answers_each_category_with_its_own_handle() {
        let scrollers = CarouselScrollers::new();
        for category in HOME_CATEGORIES {
            assert_eq!(scrollers.get(category).offset().x, px(0.0));
        }
    }
}
