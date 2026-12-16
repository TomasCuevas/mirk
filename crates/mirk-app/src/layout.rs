//! The two window states Mirk keeps, and the size the windowed state pins.
//!
//! The window's size is a stored choice with exactly two states: the 634 × 844 windowed window with
//! three grid columns, and the maximized work area with an auto-filling grid. This module is the only
//! place that turns that choice into logical pixels. It is deliberately free of Tauri and of the store:
//! the desktop process applies the answer, the interface draws the grid, and both halves name their
//! layouts with the same keys.

/// The two layouts the reader can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowLayout {
    /// The 634 × 844 window with three documents per row.
    Columns3,
    /// The maximized work area, with an auto-filling grid.
    Auto,
}

/// The layout in force when nothing is stored: the windowed three-column state (S6).
pub const DEFAULT_LAYOUT: WindowLayout = WindowLayout::Columns3;

/// The windowed layout a maximized window restores to: three per row (S6).
pub const RESTORE_LAYOUT: WindowLayout = WindowLayout::Columns3;

/// The key the choice is stored under in the `settings` table. Both halves read this value.
pub const LAYOUT_SETTING: &str = "window_layout";

/// The legacy key the last windowed layout was stored under.
///
/// It is kept for migration only: every stored value — including old `columns-2` and `columns-4`
/// presets — normalizes to [`RESTORE_LAYOUT`].
pub const PRESET_SETTING: &str = "window_preset";

/// Every layout key this build accepts, in the order the interface offers them.
pub const LAYOUT_KEYS: [&str; 2] = ["columns-3", "auto"];

/// The fixed height of the windowed layout: the phone shape the user asked for.
pub const WINDOW_HEIGHT: f64 = 844.0;

/// The grid's gap: `0.6rem`.
const GRID_GAP: f64 = 0.6 * 16.0;

/// The shell's horizontal padding: `--space-4` on each side.
const SHELL_PADDING: f64 = 2.0 * 16.0;

/// The narrowest window the application ever takes, kept for the future compact onboarding board.
const PHONE_WIDTH: f64 = 430.0;

/// One card's width: derived from the three-column row at the shipped card size.
const CARD_WIDTH: f64 = (PHONE_WIDTH - SHELL_PADDING - GRID_GAP) / 2.0;

impl WindowLayout {
    /// The stored key for this layout.
    pub fn key(self) -> &'static str {
        match self {
            Self::Columns3 => "columns-3",
            Self::Auto => "auto",
        }
    }

    /// The layout a stored value names, or `None` when this build does not know it.
    ///
    /// Legacy `columns-2` and `columns-4` presets migrate to the three-column window.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "columns-2" | "columns-3" | "columns-4" => Some(Self::Columns3),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }

    /// The documents a row holds, or `None` for full screen, which has no fixed count.
    pub fn columns(self) -> Option<u32> {
        match self {
            Self::Columns3 => Some(3),
            Self::Auto => None,
        }
    }

    /// The logical size this layout pins, or `None` when the layout is full screen.
    ///
    /// The width is the row the layout promises at the card's own size, rounded up because a window one
    /// pixel short of its row would show one card fewer than the layout names.
    pub fn window_size(self) -> Option<(f64, f64)> {
        let columns = self.columns()? as f64;
        let content = columns * CARD_WIDTH + (columns - 1.0) * GRID_GAP;
        Some(((content + SHELL_PADDING).ceil(), WINDOW_HEIGHT))
    }
}

/// The preset a stored `window_preset` value names: always the three-column window.
///
/// Old `columns-2` / `columns-4` values and full screen are ignored for migration, so every legacy
/// window_preset value normalizes to [`RESTORE_LAYOUT`].
pub fn preset(_stored: Option<&str>) -> WindowLayout {
    RESTORE_LAYOUT
}

/// The narrowest surface that can hold the maximized arrangement, in logical pixels.
///
/// It is the three-column window's own width, so the interface and the store compare against the same
/// number the windowed state pins.
pub fn full_screen_width() -> f64 {
    WindowLayout::Columns3
        .window_size()
        .expect("three per row is a windowed layout")
        .0
}

/// What the stored layout must become when the window's real shape disagrees with it, if anything.
///
/// The stored maximized state is corrected to the three-column window whenever the window is not
/// maximized or is narrower than the 634 px full-screen threshold. A stored windowed layout never
/// changes here. `None` says the two already agree.
pub fn reconcile(
    stored: WindowLayout,
    maximised: bool,
    preset: WindowLayout,
    width: f64,
) -> Option<WindowLayout> {
    if stored != WindowLayout::Auto {
        return None;
    }
    if maximised && width >= full_screen_width() {
        return None;
    }
    Some(preset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_the_windowed_layout_and_full_screen() {
        assert_eq!(LAYOUT_KEYS, ["columns-3", "auto"]);
        for key in LAYOUT_KEYS {
            let layout = WindowLayout::parse(key).unwrap_or_else(|| panic!("`{key}` must parse"));
            assert_eq!(layout.key(), key);
        }
    }

    #[test]
    fn parses_the_legacy_column_presets_as_three_columns() {
        for legacy in ["columns-2", "columns-3", "columns-4"] {
            assert_eq!(
                WindowLayout::parse(legacy),
                Some(WindowLayout::Columns3),
                "{legacy}"
            );
        }
        assert_eq!(WindowLayout::parse("auto"), Some(WindowLayout::Auto));
    }

    #[test]
    fn a_value_this_build_does_not_know_is_not_a_layout() {
        for value in [
            "",
            "columns-5",
            "columns-1",
            "3",
            "Columns-3",
            "auto-fill",
            "grid",
        ] {
            assert_eq!(WindowLayout::parse(value), None, "`{value}` must not parse");
        }
    }

    #[test]
    fn the_default_opens_windowed_at_three_columns() {
        assert_eq!(DEFAULT_LAYOUT, WindowLayout::Columns3);
        assert_eq!(DEFAULT_LAYOUT.window_size(), Some((634.0, WINDOW_HEIGHT)));
    }

    #[test]
    fn the_window_that_restore_returns_to_is_the_same_three_column_window() {
        assert_eq!(RESTORE_LAYOUT, WindowLayout::Columns3);
        assert_eq!(RESTORE_LAYOUT.window_size(), Some((634.0, WINDOW_HEIGHT)));
        assert_eq!(preset(None), RESTORE_LAYOUT);
    }

    #[test]
    fn ignores_any_stored_preset_and_normalises_it_to_columns3() {
        for stored in [
            None,
            Some(""),
            Some("auto"),
            Some("columns-2"),
            Some("columns-3"),
            Some("columns-4"),
            Some("columns-5"),
            Some("Columns-3"),
            Some("auto-fill"),
        ] {
            assert_eq!(
                preset(stored),
                WindowLayout::Columns3,
                "`{stored:?}` must normalize to the three-column window"
            );
        }
    }

    // --- S2/S6: the rule that reconciles the window's shape with the store -----------------------

    #[test]
    fn a_windowed_layout_is_never_reconciled() {
        assert_eq!(
            reconcile(WindowLayout::Columns3, true, RESTORE_LAYOUT, 1920.0),
            None
        );
        assert_eq!(
            reconcile(WindowLayout::Columns3, false, RESTORE_LAYOUT, 634.0),
            None
        );
    }

    #[test]
    fn full_screen_that_the_window_still_fills_is_not_reconciled() {
        assert_eq!(
            reconcile(WindowLayout::Auto, true, RESTORE_LAYOUT, 1440.0),
            None,
            "full screen over the maximized work area agrees with the store"
        );
        assert_eq!(
            reconcile(
                WindowLayout::Auto,
                true,
                RESTORE_LAYOUT,
                full_screen_width()
            ),
            None,
            "634 px is the narrowest full-screen surface this build accepts"
        );
    }

    #[test]
    fn a_window_that_left_full_screen_corrects_to_the_three_column_window() {
        assert_eq!(
            reconcile(WindowLayout::Auto, false, RESTORE_LAYOUT, 1440.0),
            Some(WindowLayout::Columns3),
            "an unmaximised window cannot stay in the maximized layout"
        );
        assert_eq!(
            reconcile(WindowLayout::Auto, false, RESTORE_LAYOUT, 430.0),
            Some(WindowLayout::Columns3)
        );
    }

    #[test]
    fn a_maximized_window_narrower_than_the_windowed_width_corrects_to_three_columns() {
        for width in [430.0, 633.0, full_screen_width() - 1.0] {
            assert_eq!(
                reconcile(WindowLayout::Auto, true, RESTORE_LAYOUT, width),
                Some(WindowLayout::Columns3),
                "a maximized {width} px surface is narrower than 634 px"
            );
        }
    }

    #[test]
    fn the_full_screen_threshold_is_the_three_column_window_width() {
        assert_eq!(full_screen_width(), 634.0);
        assert_eq!(
            full_screen_width(),
            WindowLayout::Columns3
                .window_size()
                .expect("three per row is a windowed layout")
                .0
        );
    }

    #[test]
    fn three_per_row_names_three_and_full_screen_names_none() {
        assert_eq!(WindowLayout::Columns3.columns(), Some(3));
        assert_eq!(WindowLayout::Auto.columns(), None);
    }

    #[test]
    fn the_windowed_layout_pins_the_634_by_844_window() {
        assert_eq!(WindowLayout::Columns3.window_size(), Some((634.0, 844.0)));
        assert_eq!(WindowLayout::Auto.window_size(), None);
    }

    #[test]
    fn the_cards_keep_their_width_and_the_three_column_window_grows_to_fit_them() {
        let (width, height) = WindowLayout::Columns3
            .window_size()
            .expect("a windowed layout has a size");
        assert_eq!(height, WINDOW_HEIGHT);
        let content = width - SHELL_PADDING;
        let card = (content - 2.0 * GRID_GAP) / 3.0;
        assert!(
            (card - CARD_WIDTH).abs() < 0.5,
            "card {card} vs {CARD_WIDTH}"
        );
        assert!(width >= PHONE_WIDTH);
        assert!(content - (3.0 * card + 2.0 * GRID_GAP) < 1.0);
    }
}
