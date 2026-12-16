//! The grid and strip arrangements cards are drawn in (`BookGrid.svelte`).

use gpui::{App, ScrollHandle, SharedString, Window, div, point, prelude::*, px, svg};
use mirk_i18n::Translate;
use mirk_library_model::library::LibraryEntry;
use mirk_ui_model::window::{
    NavMode, WindowLayout, grid_card_minimum, grid_columns, interface_font_size, nav_mode,
};

use crate::book_card::{self, CardAction};
use crate::covers::CoverCache;
use crate::navbar::SIDEBAR_WIDTH;
use crate::theme;

const ICON_PREV: &[u8] = include_bytes!("../assets/icons/chevron_left.svg");
const ICON_NEXT: &[u8] = include_bytes!("../assets/icons/chevron_right.svg");

/// How many tiles a carousel shows before it stops (R16).
pub const CAROUSEL_TILES: usize = 10;

/// The cards a strip or a full grid draws.
pub fn visible_entries(entries: &[LibraryEntry], carousel: bool) -> &[LibraryEntry] {
    if carousel {
        &entries[..entries.len().min(CAROUSEL_TILES)]
    } else {
        entries
    }
}

/// The columns and card width for a full list at one layout and measured window width.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GridGeometry {
    pub columns: usize,
    pub gap: f32,
    pub card_width: f32,
}

/// The usable content width, the column count a row holds and the gap between cards.
///
/// The one place the row's measurement is decided: [`grid_geometry`] and [`strip_geometry`] both
/// read it, so a carousel cannot disagree with Biblioteca about how many columns a layout has.
fn row_geometry(layout: WindowLayout, window_width: Option<f64>) -> (f32, usize, f32) {
    let width = window_width.unwrap_or(634.0).max(0.0) as f32;
    let side = nav_mode(layout, Some(width as f64)) == NavMode::Side;
    let sidebar = if side { SIDEBAR_WIDTH } else { 0.0 };
    let available = (width - sidebar - 2.0 * theme::space_4().as_f32()).max(0.0);
    let root = interface_font_size(layout) as f32;
    let gap = 0.6 * root;
    let columns = match grid_columns(layout) {
        "2" => 2,
        "3" => 3,
        "4" => 4,
        _ => {
            let minimum = grid_card_minimum(layout) as f32;
            let fit = ((available + gap) / (minimum + gap)).floor();
            fit.max(1.0) as usize
        }
    };
    (available, columns, gap)
}

/// The width each of `columns` cards has when that many cards and their gaps fill `available`.
fn row_card_width(available: f32, columns: usize, gap: f32) -> f32 {
    ((available - gap * (columns.saturating_sub(1)) as f32) / columns as f32).max(0.0)
}

/// Computes the full-list grid for a layout: the exact presets name their count, and full screen
/// fills against the model's own card minimum (`grid_card_minimum`) over the measured column width.
pub fn grid_geometry(layout: WindowLayout, window_width: Option<f64>) -> GridGeometry {
    let (available, columns, gap) = row_geometry(layout, window_width);
    GridGeometry {
        columns,
        gap,
        card_width: row_card_width(available, columns, gap),
    }
}

/// The geometry a carousel's strip shows at one layout and measured window width (T21, S2).
///
/// A strip is a row of the grid's own columns inside a section panel, so it keeps the grid's column
/// count and gap and only the tile width shrinks to the panel's inner width: `inset` is what the
/// panel takes from the row on both sides (its side paddings and hairline border). Exactly `columns`
/// tiles therefore fill the strip, the same count Biblioteca draws in a row at that layout — before
/// this the strip used a fixed tile size that fit one more work (three at two per row, four at three,
/// five and a half at four).
pub fn strip_geometry(layout: WindowLayout, window_width: Option<f64>, inset: f32) -> GridGeometry {
    let (available, columns, gap) = row_geometry(layout, window_width);
    let inner = (available - inset).max(0.0);
    GridGeometry {
        columns,
        gap,
        card_width: row_card_width(inner, columns, gap),
    }
}

/// The wrapping grid a category's full list draws.
pub fn render_grid(
    id_prefix: &str,
    entries: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    covers: &CoverCache,
    on_open_document: &CardAction,
    on_open_folder: &CardAction,
    on_edit_document: &CardAction,
) -> impl IntoElement {
    let geometry = grid_geometry(layout, window_width);
    let mut grid = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_stretch()
        .gap(px(geometry.gap));

    for entry in visible_entries(entries, false) {
        grid = grid.child(book_card::render(
            id_prefix,
            entry,
            t,
            geometry.card_width,
            covers,
            on_open_document,
            on_open_folder,
            on_edit_document,
        ));
    }
    grid
}

/// The sideways-scrolling strip a carousel draws, with its two arrows.
pub fn render_strip(
    id_prefix: &str,
    entries: &[LibraryEntry],
    tile_width: f32,
    gap: f32,
    t: Translate,
    scroll_handle: &ScrollHandle,
    covers: &CoverCache,
    on_open_document: &CardAction,
    on_open_folder: &CardAction,
    on_edit_document: &CardAction,
) -> impl IntoElement {
    let step = tile_width + 12.0;
    let offset = scroll_handle.offset();
    let max = scroll_handle.max_offset();
    let at_start = offset.x >= px(-1.0);
    let at_end = max.x > px(0.0) && offset.x <= -(max.x - px(1.0));
    let arrow_top = (tile_width * 11.0 / 9.0 * 0.38).max(0.0);

    let mut strip = div()
        .id(SharedString::from(format!("{id_prefix}-strip")))
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .flex_nowrap()
        .gap(px(gap))
        .pb(px(5.6))
        // `overflow_x_hidden`, not `overflow_x_scroll`: the handle still measures and offsets the
        // row, but gpui only turns the wheel into a scroll delta for an `Overflow::Scroll` axis, so
        // the carousel moves by its arrows alone and a wheel over it scrolls the page instead.
        .overflow_x_hidden()
        .track_scroll(scroll_handle);

    for entry in visible_entries(entries, true) {
        strip = strip.child(
            div()
                .flex_none()
                .w(px(tile_width))
                .child(book_card::render(
                    id_prefix,
                    entry,
                    t,
                    tile_width,
                    covers,
                    on_open_document,
                    on_open_folder,
                    on_edit_document,
                )),
        );
    }

    let previous = {
        let handle = scroll_handle.clone();
        move |_event: &gpui::ClickEvent, _window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let offset = handle.offset();
            if offset.x >= px(-1.0) {
                return;
            }
            let max = handle.max_offset();
            let next = (offset.x + px(step)).clamp(-max.x, px(0.0));
            if next != offset.x {
                handle.set_offset(point(next, offset.y));
                // A click handler runs outside paint, so `window.current_view()` would panic here
                // (gpui 0.3 asserts it is only read during layout/prepaint/paint). Asking the
                // application to redraw is the plain-handler way to repaint after `set_offset`,
                // which only writes the offset and notifies nobody.
                cx.refresh_windows();
            }
        }
    };
    let next = {
        let handle = scroll_handle.clone();
        move |_event: &gpui::ClickEvent, _window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let offset = handle.offset();
            let max = handle.max_offset();
            if max.x <= px(0.0) {
                return;
            }
            let next = (offset.x - px(step)).clamp(-max.x, px(0.0));
            if next != offset.x {
                handle.set_offset(point(next, offset.y));
                cx.refresh_windows();
            }
        }
    };

    // An arrow is only interactive while it can move the row: at either end it is drawn as a
    // plain faded circle with no hitbox, so it cannot swallow clicks meant for the card underneath
    // it. While it is live it occludes the card behind it — gpui hit-tests through a plain
    // (unoccluded) element, which is how a click on the arrow used to open the document behind.
    let previous_arrow = if at_start {
        div()
            .absolute()
            .top(px(arrow_top))
            .left(px(-5.6))
            .flex()
            .items_center()
            .justify_center()
            .size(px(29.6))
            .border_1()
            .border_color(theme::line_strong())
            .rounded_full()
            .bg(theme::carousel_arrow_bg())
            .opacity(0.0)
            .child(svg().data(ICON_PREV).size(px(14.0)).text_color(theme::fg()))
            .into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("{id_prefix}-previous")))
            .occlude()
            .absolute()
            .top(px(arrow_top))
            .left(px(-5.6))
            .flex()
            .items_center()
            .justify_center()
            .size(px(29.6))
            .p_0()
            .border_1()
            .border_color(theme::line_strong())
            .rounded_full()
            .bg(theme::carousel_arrow_bg())
            .text_color(theme::fg())
            .cursor_pointer()
            .hover(|style| style.bg(theme::surface_2()))
            .aria_label(SharedString::from(t.get("home.carouselPrevious")))
            .on_click(previous)
            .child(svg().data(ICON_PREV).size(px(14.0)).text_color(theme::fg()))
            .into_any_element()
    };
    let next_arrow = if at_end || max.x <= px(0.0) {
        div()
            .absolute()
            .top(px(arrow_top))
            .right(px(-5.6))
            .flex()
            .items_center()
            .justify_center()
            .size(px(29.6))
            .border_1()
            .border_color(theme::line_strong())
            .rounded_full()
            .bg(theme::carousel_arrow_bg())
            .opacity(0.0)
            .child(svg().data(ICON_NEXT).size(px(14.0)).text_color(theme::fg()))
            .into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("{id_prefix}-next")))
            .occlude()
            .absolute()
            .top(px(arrow_top))
            .right(px(-5.6))
            .flex()
            .items_center()
            .justify_center()
            .size(px(29.6))
            .p_0()
            .border_1()
            .border_color(theme::line_strong())
            .rounded_full()
            .bg(theme::carousel_arrow_bg())
            .text_color(theme::fg())
            .cursor_pointer()
            .hover(|style| style.bg(theme::surface_2()))
            .aria_label(SharedString::from(t.get("home.carouselNext")))
            .on_click(next)
            .child(svg().data(ICON_NEXT).size(px(14.0)).text_color(theme::fg()))
            .into_any_element()
    };

    div()
        .relative()
        .w_full()
        .child(strip)
        .child(previous_arrow)
        .child(next_arrow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_library_model::library::LibraryEntry;

    fn entries(count: usize) -> Vec<LibraryEntry> {
        (0..count)
            .map(|index| LibraryEntry {
                id: index as i64 + 1,
                path: format!("/library/{index}.pdf"),
                title: format!("Document {index}"),
                user_title: None,
                authors: Vec::new(),
                reader_authors: Vec::new(),
                pages: Some(10),
                progress: None,
                cover_page: None,
                cover_image: None,
                cover_source: None,
            })
            .collect()
    }

    #[test]
    fn caps_a_carousel_at_ten_tiles_and_never_a_full_list() {
        let all = entries(25);
        assert_eq!(visible_entries(&all, true).len(), CAROUSEL_TILES);
        assert_eq!(visible_entries(&all, false).len(), 25);
        let short = entries(4);
        assert_eq!(visible_entries(&short, true).len(), 4);
    }

    #[test]
    fn honours_each_windows_exact_column_count() {
        assert_eq!(grid_geometry(WindowLayout::Columns2, Some(430.0)).columns, 2);
        assert_eq!(grid_geometry(WindowLayout::Columns3, Some(634.0)).columns, 3);
        assert_eq!(grid_geometry(WindowLayout::Columns4, Some(838.0)).columns, 4);
    }

    #[test]
    fn the_card_fills_the_row_it_draws_with_the_boards_gap() {
        let geometry = grid_geometry(WindowLayout::Columns2, Some(430.0));
        assert!((geometry.gap - 9.6).abs() < 0.01);
        // 430 px minus the screen's two 16 px paddings, minus one 9.6 px gap, over two.
        assert!((geometry.card_width - 194.2).abs() < 0.01);
    }

    #[test]
    fn full_screen_auto_fills_against_the_cards_minimum_width() {
        // 634 px is too narrow for the sidebar: 602 px usable, two cards of 295.6 px.
        let narrow = grid_geometry(WindowLayout::Auto, Some(634.0));
        assert_eq!(narrow.columns, 2);
        assert!((narrow.gap - 10.8).abs() < 0.01);
        assert!((narrow.card_width - 295.6).abs() < 0.01);

        // 1920 px has the 189 px sidebar: 1699 px usable, seven columns.
        let wide = grid_geometry(WindowLayout::Auto, Some(1920.0));
        assert_eq!(wide.columns, 7);
        assert!((wide.card_width - 233.457).abs() < 0.02);
    }

    #[test]
    fn at_least_one_column_fits_when_the_window_is_unmeasured_or_tiny() {
        assert_eq!(grid_geometry(WindowLayout::Columns4, None).columns, 4);
        assert!(grid_geometry(WindowLayout::Auto, Some(200.0)).columns >= 1);
    }

    #[test]
    fn a_strip_takes_the_grids_columns_and_shrinks_only_to_the_panels_width() {
        // Columns3 at 634 px: 602 px of content, the panel takes its two 12 px paddings and its two
        // 1 px borders (26), leaving 576 for three tiles and two 9.6 px gaps: (576 − 19.2) / 3.
        let strip = strip_geometry(WindowLayout::Columns3, Some(634.0), 26.0);
        assert_eq!(strip.columns, 3);
        assert!((strip.gap - 9.6).abs() < 0.01);
        assert!((strip.card_width - 185.6).abs() < 0.01);

        let full = grid_geometry(WindowLayout::Columns3, Some(634.0));
        assert_eq!(strip.columns, full.columns);
        assert_eq!(strip.gap, full.gap);
        assert!(strip.card_width < full.card_width, "the panel takes its insets out of the row");
    }
}
