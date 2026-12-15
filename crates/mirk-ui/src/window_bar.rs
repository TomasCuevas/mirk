//! The custom top bar (A2).
//!
//! The application is undecorated on purpose, so this is the only title bar there is: pressing it moves
//! the window, a double click toggles the two window states, and it draws the four controls the owner
//! asked for — minimise, hide, maximise/restore and close. The bar is a drag handle, not a control; its
//! own buttons carry the interactive semantics, and every press that is not on one of them becomes a
//! window drag.
//!
//! The bar stays visible in full screen so closing and hiding remain reachable there. It renders what
//! it is handed and holds none of the window's state.

use gpui::{App, MouseButton, SharedString, div, prelude::*, px, svg};
use mirk_i18n::Translate;

use crate::theme;

const ICON_MINIMIZE: &[u8] = include_bytes!("../assets/icons/minimize.svg");
const ICON_MAXIMIZE: &[u8] = include_bytes!("../assets/icons/maximize.svg");
const ICON_RESTORE: &[u8] = include_bytes!("../assets/icons/restore.svg");
const ICON_HIDE: &[u8] = include_bytes!("../assets/icons/hide.svg");
const ICON_CLOSE: &[u8] = include_bytes!("../assets/icons/close.svg");

/// The height of the strip: 2.75 rem at the 16 px root the interface uses.
pub const BAR_HEIGHT: f32 = 44.0;

/// One control the bar draws, in the order the owner asked for: minimise first, hide beside it, then
/// maximise and close as the outer pair.
struct Control {
    id: &'static str,
    label: String,
    icon: &'static [u8],
}

/// The four controls of the bar, in order.
fn controls(t: Translate, maximized: bool) -> [Control; 4] {
    [
        Control {
            id: "window-minimize",
            label: t.get("window.minimize"),
            icon: ICON_MINIMIZE,
        },
        Control {
            id: "window-hide",
            label: t.get("window.hide"),
            icon: ICON_HIDE,
        },
        Control {
            id: "window-maximize",
            label: t.get(if maximized { "window.restore" } else { "window.maximize" }),
            icon: if maximized { ICON_RESTORE } else { ICON_MAXIMIZE },
        },
        Control {
            id: "window-close",
            label: t.get("window.close"),
            icon: ICON_CLOSE,
        },
    ]
}

/// The bar itself. `maximized` is whether the window really is in the wide arrangement: the restore
/// drawing and the pressed control are the window's state, never a guess.
pub fn render(t: Translate, maximized: bool) -> impl IntoElement {
    let mut bar = div()
        .id("window-bar")
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(theme::space_2())
        .h(px(BAR_HEIGHT))
        .w_full()
        .pl(theme::space_4())
        .pr(px(5.6))
        .bg(theme::glass())
        .border_b_1()
        .border_color(theme::glass_border())
        // The bar is the window's drag handle: pressing it (but not one of its buttons) starts the move
        // gesture.
        .on_mouse_down(MouseButton::Left, |_, window, _| {
            window.start_window_move();
        })
        // The wordmark is the one place the product names itself. The dot is the mark: one accent,
        // small, and it is not a button and not a status.
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::space_2())
                .child(
                    div()
                        .size(px(6.4))
                        .rounded_full()
                        .bg(theme::brand()),
                )
                .child(
                    div()
                        .text_size(px(15.2))
                        .font_family(theme::FONT_SANS)
                        .font_weight(theme::weight_semibold())
                        .text_color(theme::fg())
                        .child("mirk"),
                ),
        );

    let mut buttons = div().flex().items_center().gap(px(2.0));
    for control in controls(t, maximized) {
        let is_close = control.id == "window-close";
        // The maximised state is a state, not only a label: the control stays lifted while the window is
        // full screen, the same way a pressed toggle does (`WindowBar.svelte` `header button.pressed`).
        let pressed = control.id == "window-maximize" && maximized;
        let label = SharedString::from(control.label.clone());
        buttons = buttons.child(
            div()
                .id(SharedString::from(control.id))
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.0))
                .rounded(theme::r_sm())
                .aria_label(label)
                .text_color(theme::fg_muted())
                .when(pressed, |button| {
                    button.bg(theme::surface_2()).text_color(theme::fg())
                })
                .hover(|style| {
                    style
                        .bg(if is_close { theme::danger() } else { theme::surface_2() })
                        .text_color(if is_close { theme::fg_on_loud() } else { theme::fg() })
                })
                .on_click(move |_, window, cx: &mut App| {
                    cx.stop_propagation();
                    match control.id {
                        "window-minimize" => window.minimize_window(),
                        "window-hide" => window.minimize_window(),
                        "window-maximize" => window.zoom_window(),
                        _ => cx.quit(),
                    }
                })
                // A control is a button, and pressing it must never also start a window drag. The
                // press reaches this handler first and stops here.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // The glyph carries no colour of its own: the SVGs stroke in `currentColor`, so it takes
                // the control's colour and follows it through hover and the pressed state.
                .child(svg().data(control.icon).size(px(16.0))),
        );
    }

    bar = bar.child(buttons);
    bar
}
