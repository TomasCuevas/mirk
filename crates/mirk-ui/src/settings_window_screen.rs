//! Ajustes → Ventana (`SettingsWindowScreen.svelte`).
//!
//! How many documents a row holds, and with it how the window is used. The four choices are DRAWN
//! instead of described: each one carries a picture of the window it produces, above its name, so the
//! decision is made by looking at four windows rather than by reading four labels. The window in force
//! carries the fill, the check and "in use", and one line at the bottom says what the choice does.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, svg, AnyElement, SharedString,
};
use mirk_i18n::Translate;
use mirk_ui_model::screens::{settings_section_title, SettingsSection};
use mirk_ui_model::window::{grid_columns, layout_label_key, WindowLayout};

use crate::actions::ValueAction;
use crate::library_screen::{self, WindowAction};
use crate::settings_screen::{back_button, heading};
use crate::theme;

const ICON_CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");

/// The breakpoint the Svelte screen's `@media (min-width: 52rem)` names: 832 CSS pixels.
pub const WIDE_BREAKPOINT: f64 = 52.0 * 16.0;

/// What the Ventana screen's controls do in the shell.
pub struct SettingsWindowActions {
    /// Returns to the Ajustes index.
    pub back: WindowAction,
    /// Applies one layout through the shell, which stores it and sizes the window from it.
    pub choose: ValueAction<WindowLayout>,
}

/// How many bars the drawn window of one layout option holds.
///
/// The bars are the count `grid_columns` asks the grid for, so a picture cannot promise a row the grid
/// would not draw. Full screen has no count of its own — `auto-fill` decides — so its picture is four
/// bars filling the width beside the rail.
pub fn option_bars(layout: WindowLayout) -> usize {
    if layout == WindowLayout::Auto {
        return 4;
    }
    grid_columns(layout).parse::<usize>().unwrap_or(2)
}

/// Whether one layout option draws the navigation rail beside its bars: only full screen, whose
/// navigation moves into a rail.
pub fn option_railed(layout: WindowLayout) -> bool {
    layout == WindowLayout::Auto
}

/// Whether the four options share one row (the 52 rem breakpoint).
pub fn options_share_row(window_width: Option<f64>) -> bool {
    window_width.is_some_and(|width| width >= WIDE_BREAKPOINT)
}

/// The width one option tile takes inside `available` pixels of content: four per row with 12 px gaps
/// when they share one row, two per row with a 10 px gap otherwise.
pub fn option_width(available: f32, share_row: bool) -> f32 {
    let width = if share_row {
        (available - 3.0 * 12.0) / 4.0
    } else {
        (available - 10.0) / 2.0
    };
    width.max(0.0)
}

/// One bar of the drawn window: a gradient rather than an image, so the picture follows the palette.
fn bar() -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(0.0))
        .h(px(34.0))
        .rounded(px(2.0))
        .bg(linear_gradient(
            170.0,
            linear_color_stop(theme::surface_3(), 0.0),
            linear_color_stop(theme::surface(), 1.0),
        ))
}

/// Renders Ajustes → Ventana: the way back, the heading, the four drawn options and the one line of
/// prose that says what the choice does.
pub fn render(
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    actions: &SettingsWindowActions,
) -> AnyElement {
    let available = library_screen::content_width(layout, window_width);
    let share_row = options_share_row(window_width);
    let gap = if share_row { 12.0 } else { 10.0 };
    let tile_width = option_width(available, share_row);
    let back = actions.back.clone();

    let mut options = div()
        .id("settings-window-options")
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(gap))
        .w(px(available))
        .aria_label(SharedString::from(t.get("settings.window.label")));
    for option in WindowLayout::ALL {
        let active = layout == option;
        let choose = actions.choose.clone();
        let name = t.get(&layout_label_key(option));

        let mut preview = div()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(3.0))
            .w_full()
            .h(px(58.0))
            .p(px(5.0))
            .border_1()
            .border_color(theme::line_strong())
            .rounded(theme::r_sm())
            .bg(theme::preview_pane())
            .overflow_hidden();
        if option_railed(option) {
            preview = preview.child(
                div()
                    .flex_none()
                    .self_stretch()
                    .w(px(12.0))
                    .rounded(px(2.0))
                    .bg(theme::surface_3())
                    .border_r_1()
                    .border_color(theme::line_strong()),
            );
        }
        for _ in 0..option_bars(option) {
            preview = preview.child(bar());
        }

        let mut label = div()
            .flex()
            .flex_row()
            .items_baseline()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(theme::text_sm())
                    .font_weight(theme::weight_semibold())
                    .text_color(theme::fg())
                    .child(SharedString::from(name.clone())),
            );
        if active {
            label = label.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(theme::text_xs())
                    .text_color(theme::brand())
                    .child(
                        svg()
                            .data(ICON_CHECK)
                            .size(px(12.0))
                            .text_color(theme::brand()),
                    )
                    .child(SharedString::from(t.get("settings.window.inUse"))),
            );
        }

        options = options.child(
            div()
                .id(SharedString::from(format!(
                    "settings-window-{}",
                    option.as_str()
                )))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .w(px(tile_width))
                .pt(px(11.2))
                .px(px(11.2))
                .pb(px(12.0))
                .border_1()
                .border_color(if active {
                    theme::option_active_border()
                } else {
                    theme::line()
                })
                .when(active, |tile| tile.bg(theme::option_active_bg()))
                .when(!active, |tile| {
                    tile.bg(theme::surface()).hover(|style| {
                        style
                            .bg(theme::surface_1())
                            .border_color(theme::line_strong())
                    })
                })
                .rounded(theme::r_lg())
                .text_color(theme::fg())
                .cursor_pointer()
                .aria_label(SharedString::from(name))
                .aria_selected(active)
                .on_click(move |_event, window, cx| choose(option, window, cx))
                .child(preview)
                .child(label),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(back_button(&t, move |window, cx| back(window, cx)))
        .child(heading(settings_section_title(SettingsSection::Window, &t)))
        .child(options)
        .child(
            div()
                .text_size(theme::text_xs())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("settings.window.note"))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_option_draws_the_row_its_layout_produces_and_full_screen_shows_a_rail() {
        assert_eq!(option_bars(WindowLayout::Columns2), 2);
        assert_eq!(option_bars(WindowLayout::Columns3), 3);
        assert_eq!(option_bars(WindowLayout::Columns4), 4);
        assert_eq!(option_bars(WindowLayout::Auto), 4);
        for layout in WindowLayout::ALL {
            assert_eq!(
                option_railed(layout),
                layout == WindowLayout::Auto,
                "{layout:?}"
            );
        }
    }

    #[test]
    fn the_four_options_share_one_row_from_the_52_rem_window_up() {
        assert!(!options_share_row(None));
        assert!(!options_share_row(Some(WIDE_BREAKPOINT - 0.5)));
        assert!(!options_share_row(Some(634.0)));
        assert!(options_share_row(Some(WIDE_BREAKPOINT)));
        assert!(options_share_row(Some(838.0)));
    }

    #[test]
    fn an_option_tile_splits_the_row_it_sits_in() {
        // Narrow: two per row with the 10 px gap the board draws.
        assert!((option_width(602.0, false) - 296.0).abs() < 0.01);
        // Wide: four per row with the 12 px gaps.
        assert!((option_width(602.0, true) - 141.5).abs() < 0.01);
    }
}
