//! The V2 card grids: three columns windowed, seven maximized (S7, boards 01–04).
//!
//! The old carousels and their arrows are gone: Inicio draws one row per section with a card count
//! capped at the board's row, and Biblioteca draws the wrapping grid. Both read their geometry from
//! the one place a row is measured ([`grid_geometry`]), so a section row and the library grid cannot
//! disagree about how wide a card is or how many fit.

use gpui::{div, prelude::*, px};
use mirk_i18n::Translate;
use mirk_library_model::library::LibraryEntry;
use mirk_ui_model::window::{grid_card_minimum, grid_columns, screen_padding, WindowLayout};

use crate::book_card::{self, CardActions};
use crate::covers::CoverCache;

/// The columns and card width for a full list at one layout and measured window width.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GridGeometry {
    pub columns: usize,
    pub gap: f32,
    pub row_gap: f32,
    pub card_width: f32,
}

/// The usable content width, the column count a row holds and the gaps between cards.
///
/// The board's measure: the window minus the permanent rail and the screen's own side padding
/// ([`screen_padding`]), with a 16 px column gap windowed and 20 px maximized (boards 03 and 04).
/// The windowed layout names its three columns; the maximized one fills against the model's own card
/// minimum.
fn row_geometry(layout: WindowLayout, window_width: Option<f64>) -> (f32, usize, f32) {
    let width = window_width.unwrap_or(634.0).max(0.0) as f32;
    let padding = screen_padding(layout) as f32;
    let available = (width - crate::theme::RAIL_WIDTH - 2.0 * padding).max(0.0);
    let gap = match layout {
        WindowLayout::Columns3 => 16.0,
        WindowLayout::Auto => 20.0,
    };
    let columns = match grid_columns(layout) {
        "3" => 3,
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

/// Computes the grid for a layout: the windowed layout names three columns and the maximized one
/// auto-fills against the model's card minimum over the measured content width.
pub fn grid_geometry(layout: WindowLayout, window_width: Option<f64>) -> GridGeometry {
    let (available, columns, gap) = row_geometry(layout, window_width);
    let row_gap = match layout {
        WindowLayout::Columns3 => 20.0,
        WindowLayout::Auto => 28.0,
    };
    GridGeometry {
        columns,
        gap,
        row_gap,
        card_width: row_card_width(available, columns, gap),
    }
}

/// The wrapping grid Biblioteca and one category's list draw.
pub fn render_grid(
    id_prefix: &str,
    entries: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    covers: &CoverCache,
    actions: &CardActions<'_>,
) -> impl IntoElement {
    let geometry = grid_geometry(layout, window_width);
    let mut grid = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_x(px(geometry.gap))
        .gap_y(px(geometry.row_gap));

    for entry in entries {
        grid = grid.child(book_card::render(
            id_prefix,
            entry,
            t,
            geometry.card_width,
            covers,
            actions,
        ));
    }
    grid
}

/// One section row on Inicio: the cards the section already capped to one board row, on one line (S7).
pub fn render_row(
    id_prefix: &str,
    entries: &[LibraryEntry],
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    covers: &CoverCache,
    actions: &CardActions<'_>,
) -> impl IntoElement {
    let geometry = grid_geometry(layout, window_width);
    let mut row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_nowrap()
        .items_start()
        .gap_x(px(geometry.gap));

    for entry in entries {
        row = row.child(book_card::render(
            id_prefix,
            entry,
            t,
            geometry.card_width,
            covers,
            actions,
        ));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn honours_the_windowed_three_column_count_and_auto_fills_seven_at_1440() {
        assert_eq!(
            grid_geometry(WindowLayout::Columns3, Some(634.0)).columns,
            3
        );
        assert_eq!(grid_geometry(WindowLayout::Auto, Some(1440.0)).columns, 7);
    }

    #[test]
    fn the_card_fills_the_row_it_draws_with_the_boards_gap() {
        // 634 px window minus the 56 px rail and two 24 px paddings: 530 px, two 16 px gaps, over
        // three cards (board 03).
        let windowed = grid_geometry(WindowLayout::Columns3, Some(634.0));
        assert!((windowed.gap - 16.0).abs() < 0.01);
        assert!((windowed.row_gap - 20.0).abs() < 0.01);
        assert!((windowed.card_width - 166.0).abs() < 0.01);

        // 1440 px work area minus the rail and two 48 px paddings: 1288 px, six 20 px gaps, over
        // seven cards (board 04).
        let wide = grid_geometry(WindowLayout::Auto, Some(1440.0));
        assert_eq!(wide.columns, 7);
        assert!((wide.gap - 20.0).abs() < 0.01);
        assert!((wide.row_gap - 28.0).abs() < 0.01);
        assert!((wide.card_width - 166.857).abs() < 0.02);
    }

    #[test]
    fn at_least_one_column_fits_when_the_window_is_unmeasured_or_tiny() {
        assert_eq!(grid_geometry(WindowLayout::Columns3, None).columns, 3);
        assert!(grid_geometry(WindowLayout::Auto, Some(200.0)).columns >= 1);
    }
}
