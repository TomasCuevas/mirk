//! The custom top bar (A2), and the reader's half of it (S10 of `odd/tasks/ui-0.3.0.md`).
//!
//! The application is undecorated on purpose, so this is the only title bar there is: pressing it moves
//! the window, a double click toggles the two window states, and it draws the three controls — minimise,
//! maximise/restore and close, where close hides the application to the tray (T25). The bar is a drag
//! handle, not a control; its own buttons carry the interactive semantics, and every press that is not on
//! one of them becomes a window drag.
//!
//! While a document is open the work — the way back, its cover, its title and author, and the page chip
//! — takes the wordmark's place in the same 44 px strip, and the reader's own view controls (the zoom and
//! the way into concentration) are drawn after the chip in the two wide modes. The bar renders what it
//! is handed and holds none of that state.
//!
//! The bar stays visible in full screen so closing to the tray remains reachable there; concentration
//! hides the whole strip at the shell, because concentration is no chrome at all.

use std::path::Path;
use std::rc::Rc;

use gpui::{
    div, img, prelude::*, px, svg, AnyElement, App, Entity, FocusHandle, MouseButton, ObjectFit,
    SharedString, Window,
};
use mirk_i18n::Translate;
use mirk_ui_model::window::WindowLayout;

use crate::actions::WindowAction;
use crate::text_input::{self, FieldInput, FieldKeyAction, FieldPointerAction, FieldState};
use crate::theme;

const ICON_MINIMIZE: &[u8] = include_bytes!("../assets/icons/minimize.svg");
const ICON_MAXIMIZE: &[u8] = include_bytes!("../assets/icons/maximize.svg");
const ICON_RESTORE: &[u8] = include_bytes!("../assets/icons/restore.svg");
const ICON_CLOSE: &[u8] = include_bytes!("../assets/icons/close.svg");
const ICON_BACK: &[u8] = include_bytes!("../assets/icons/chevron_left.svg");

/// The height of the strip: 2.75 rem at the 16 px root the interface uses.
pub const BAR_HEIGHT: f32 = 44.0;

/// One control the bar draws, in the order the owner asked for: minimise first, then maximise and
/// close as the outer pair.
struct Control {
    id: &'static str,
    label: String,
    icon: &'static [u8],
}

/// The three controls of the bar, in order. Close is the hide-to-the-tray (T25).
fn controls(t: Translate, maximized: bool) -> [Control; 3] {
    [
        Control {
            id: "window-minimize",
            label: t.get("window.minimize"),
            icon: ICON_MINIMIZE,
        },
        Control {
            id: "window-maximize",
            label: t.get(if maximized {
                "window.restore"
            } else {
                "window.maximize"
            }),
            icon: if maximized {
                ICON_RESTORE
            } else {
                ICON_MAXIMIZE
            },
        },
        Control {
            id: "window-close",
            label: t.get("window.close"),
            icon: ICON_CLOSE,
        },
    ]
}

/// What the bar draws while a reader has the window (`WindowBar.svelte`'s `reader` prop).
///
/// Everything behind it — the page on screen, the document's length, the field's contents, the zoom
/// menu and the handlers — belongs to the reader; the bar only lends the strip.
pub struct ReaderChrome<'a> {
    /// The work's title, as the listing resolved it.
    pub title: &'a str,
    /// The authors joined for the bar; empty when nobody is named.
    pub byline: &'a str,
    /// The work's cover on disk, when one exists.
    pub cover_path: Option<&'a Path>,
    /// The page on screen, one-based.
    pub page: u32,
    /// The document's length, or `None` when the listing does not know it.
    pub total: Option<u32>,
    /// The window's mode: two per row draws the compact work block.
    pub layout: WindowLayout,
    /// Whether the page field is open.
    pub asking: bool,
    /// What the reader typed in the page field.
    pub typed: &'a str,
    /// The page field's caret and selection (T15).
    pub typed_edit: &'a FieldState,
    /// The page field's text-input adapter (T15).
    pub jump_input: &'a Entity<FieldInput>,
    /// The page field's focus handle.
    pub jump_focus: &'a FocusHandle,
    /// Whether the page field holds focus, as the reader's window reports it.
    pub jump_focused: bool,
    /// The reader's own view controls, or `None` when they are the footer's (the narrow modes).
    pub view_controls: Option<AnyElement>,
    /// The way out: back to the screen the document was opened from.
    pub on_back: WindowAction,
    /// Opens the page field.
    pub on_jump_open: WindowAction,
    /// Focuses the open page field without clearing what is typed.
    pub on_jump_focus: WindowAction,
    /// One keystroke in the page field.
    pub on_jump_key: FieldKeyAction,
    /// One pointer gesture in the page field (T15).
    pub on_jump_pointer: FieldPointerAction,
}

/// What the bar's window-state controls ask the shell to do beyond the two GPUI can do alone.
///
/// Minimise is a window/platform call the bar owns; close and maximise change application state — the
/// tray's visibility and the stored layout — so they go through the shell's own paths (T20, T25).
#[derive(Clone)]
pub struct BarActions {
    /// Closes to the tray: flushes the reader and removes the window, the application stays alive.
    pub close: WindowAction,
    /// Toggles between full screen and the reader's remembered preset.
    pub toggle_maximize: WindowAction,
}

/// The bar itself. `maximized` is whether the window really is in the wide arrangement: the restore
/// drawing and the pressed control are the window's state, never a guess. `reader` is `Some` while a
/// document has the window and is not concentrating.
pub fn render(
    t: Translate,
    maximized: bool,
    actions: &BarActions,
    reader: Option<ReaderChrome<'_>>,
) -> AnyElement {
    let reading = reader.is_some();
    let on_double_click = actions.toggle_maximize.clone();
    let mut bar = div()
        .id("window-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(if reading { px(10.0) } else { theme::space_2() })
        .h(px(BAR_HEIGHT))
        .w_full()
        .pl(if reading { px(8.0) } else { theme::space_4() })
        .pr(if reading { px(6.0) } else { px(5.6) })
        .bg(theme::glass())
        .border_b_1()
        .border_color(theme::glass_border())
        // The bar is the window's drag handle: a press that is not a double click starts the move
        // gesture, and the second press of a double click toggles the window's two states, exactly as
        // the Svelte shell's top bar did (S4 of `window-drag.md`).
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if event.click_count >= 2 {
                on_double_click(window, cx);
            } else {
                window.start_window_move();
            }
        });

    if let Some(reader) = reader {
        bar = bar.justify_start().child(reader_work(reader, t)).child(
            div()
                .flex_none()
                .w(px(1.0))
                .h(px(18.0))
                .mx(px(2.0))
                .bg(theme::line_strong()),
        );
    } else {
        // The wordmark is the one place the product names itself. The dot is the mark: one accent,
        // small, and it is not a button and not a status.
        bar = bar.justify_between().child(
            div()
                .flex()
                .items_center()
                .gap(theme::space_2())
                .child(div().size(px(6.4)).rounded_full().bg(theme::brand()))
                .child(
                    div()
                        .text_size(px(15.2))
                        .font_family(theme::FONT_SANS)
                        .font_weight(theme::weight_semibold())
                        .text_color(theme::fg())
                        .child("mirk"),
                ),
        );
    }

    let mut buttons =
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(if reading { px(1.0) } else { px(2.0) });
    for control in controls(t, maximized) {
        let is_close = control.id == "window-close";
        // The maximised state is a state, not only a label: the control stays lifted while the window is
        // full screen, the same way a pressed toggle does (`WindowBar.svelte` `header button.pressed`).
        let pressed = control.id == "window-maximize" && maximized;
        let label = SharedString::from(control.label.clone());
        let icon_group = SharedString::from(format!("window-control-icon-{}", control.id));
        let close = actions.close.clone();
        let toggle_maximize = actions.toggle_maximize.clone();
        buttons = buttons.child(
            div()
                .id(SharedString::from(control.id))
                .group(icon_group.clone())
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
                        .bg(if is_close {
                            theme::danger()
                        } else {
                            theme::surface_2()
                        })
                        .text_color(if is_close {
                            theme::fg_on_loud()
                        } else {
                            theme::fg()
                        })
                })
                .on_click(move |_, window, cx: &mut App| {
                    cx.stop_propagation();
                    match control.id {
                        "window-minimize" => window.minimize_window(),
                        "window-maximize" => toggle_maximize(window, cx),
                        _ => close(window, cx),
                    }
                })
                // A control is a button, and pressing it must never also start a window drag. The
                // press reaches this handler first and stops here.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // GPUI paints an SVG with its own text colour, never the parent's: the glyph names the
                // colour here, and follows the button's hover through the button's group.
                .child(
                    svg()
                        .data(control.icon)
                        .size(px(16.0))
                        .text_color(if pressed {
                            theme::fg()
                        } else {
                            theme::fg_muted()
                        })
                        .group_hover(icon_group, move |style| {
                            style.text_color(if is_close {
                                theme::fg_on_loud()
                            } else {
                                theme::fg()
                            })
                        }),
                ),
        );
    }

    bar.child(buttons).into_any_element()
}

/// The work the bar carries while a reader has the window, and the page chip or field.
fn reader_work(reader: ReaderChrome<'_>, t: Translate) -> AnyElement {
    let compact = reader.layout == WindowLayout::Columns2;

    let back = reader.on_back.clone();
    let back_button = div()
        .id("reader-back")
        .group("reader-back-icon")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
        .aria_label(SharedString::from(t.get("reader.back")))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_event, window, cx| back(window, cx))
        .child(
            svg()
                .data(ICON_BACK)
                .size(px(16.0))
                .text_color(theme::fg_muted())
                .group_hover("reader-back-icon", |style| style.text_color(theme::fg())),
        );

    let cover: AnyElement = match reader.cover_path {
        Some(path) => img(path.to_path_buf())
            .flex_none()
            .w(px(24.0))
            .h(px(30.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::surface_1())
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .flex_none()
            .w(px(24.0))
            .h(px(30.0))
            .rounded(px(3.0))
            .bg(theme::brand())
            .into_any_element(),
    };

    let mut title = div()
        .text_size(px(if compact { 12.0 } else { 13.0 }))
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .child(SharedString::from(reader.title.to_string()));
    title = if compact {
        title.line_clamp(2)
    } else {
        title.whitespace_nowrap().text_ellipsis()
    };

    let mut meta = div()
        .flex()
        .flex_col()
        .justify_center()
        .flex_1()
        .min_w(px(0.0))
        .h(px(30.0))
        .gap(px(2.0))
        .child(title);
    if !compact && !reader.byline.is_empty() {
        meta = meta.child(
            div()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.0))
                .text_color(theme::fg_muted())
                .child(SharedString::from(reader.byline.to_string())),
        );
    }

    let chip_or_field: AnyElement = if reader.asking {
        let jump_label = t.get("reader.jump");
        let jump_key = reader.on_jump_key.clone();
        let field = text_input::render_field(
            SharedString::from("reader-jump"),
            reader.typed,
            reader.typed_edit,
            reader.jump_input,
            None,
            SharedString::from(jump_label.clone()),
            reader.jump_focus,
            reader.jump_focused,
            text_input::FieldLook::Compact,
            reader.on_jump_focus.clone(),
            Rc::new(
                move |key: text_input::FieldKey, window: &mut Window, cx: &mut App| {
                    // The page field is the reader's while it is open: the pages under it must not
                    // also page on the same key.
                    cx.stop_propagation();
                    jump_key(key, window, cx);
                },
            ),
            reader.on_jump_pointer.clone(),
        );
        let mut ask = div().flex().flex_none().items_center().gap(px(6.0));
        if !compact {
            ask = ask.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(jump_label)),
            );
        }
        ask.child(field).into_any_element()
    } else {
        let open = reader.on_jump_open.clone();
        let label = match reader.total {
            Some(total) => format!("{}: {} / {}", t.get("reader.jump"), reader.page, total),
            None => format!("{}: {}", t.get("reader.jump"), reader.page),
        };
        let mut chip = div()
            .id("reader-jump-chip")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .h(px(26.0))
            .px(px(9.0))
            .border_1()
            .border_color(theme::line())
            .rounded(theme::r_sm())
            .bg(theme::surface_1())
            .text_size(px(12.0))
            .text_color(theme::fg())
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(theme::surface_2())
                    .border_color(theme::line_strong())
            })
            .aria_label(SharedString::from(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_event, window, cx| open(window, cx))
            .child(
                div()
                    .font_weight(theme::weight_semibold())
                    .child(SharedString::from(reader.page.to_string())),
            );
        if let Some(total) = reader.total {
            chip = chip
                .child(
                    div()
                        .text_color(theme::fg_muted())
                        .child(SharedString::from("/")),
                )
                .child(
                    div()
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(total.to_string())),
                );
        }
        chip.into_any_element()
    };

    let mut work = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .flex_1()
        .min_w(px(0.0))
        .child(back_button)
        .child(cover)
        .child(meta)
        .child(chip_or_field);
    if let Some(view_controls) = reader.view_controls {
        work = work.child(view_controls);
    }
    work.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    fn ids(t: Translate, maximized: bool) -> Vec<&'static str> {
        controls(t, maximized)
            .iter()
            .map(|control| control.id)
            .collect()
    }

    #[test]
    fn the_bar_draws_three_controls_minimise_maximise_and_close() {
        let t = Locale::Es.translate();
        assert_eq!(
            ids(t, false),
            ["window-minimize", "window-maximize", "window-close"]
        );
        // The dedicated hide-to-the-tray control is gone: the X is the hide (T25).
        assert!(controls(t, false)
            .iter()
            .all(|control| control.id != "window-hide"));
    }

    #[test]
    fn the_maximise_control_words_and_draws_the_restore_in_full_screen() {
        let t = Locale::En.translate();
        let windowed = controls(t, false);
        assert_eq!(windowed[1].id, "window-maximize");
        assert_eq!(windowed[1].label, t.get("window.maximize"));
        assert_eq!(windowed[1].icon, ICON_MAXIMIZE);
        let restored = controls(t, true);
        assert_eq!(restored[1].label, t.get("window.restore"));
        assert_eq!(restored[1].icon, ICON_RESTORE);
        assert_ne!(ICON_MAXIMIZE, ICON_RESTORE);
    }
}
