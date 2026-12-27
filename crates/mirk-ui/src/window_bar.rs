//! The custom 44 px top row (A2, S6/S8).
//!
//! The application is undecorated on purpose, so this row doubles as the title bar: pressing it moves
//! the window, a double click toggles the two window states, and it draws exactly three controls —
//! minimise, maximise/restore and close-to-tray. The bar is a drag handle, not a control; every press
//! that is not on one of the buttons becomes a window drag.
//!
//! Normal screens draw it as a hairline row on the canvas with no wordmark or glass; the permanent rail
//! already carries the brand. While a document is open the same 44 px row carries the work and the
//! reader's view controls. The bar renders what it is handed and holds none of that state.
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
use mirk_ui_model::update::UpdateChip;
use mirk_ui_model::window::{reader_wide_mode, WindowLayout};

use crate::actions::WindowAction;
use crate::reader;
use crate::text_input::{self, FieldInput, FieldKeyAction, FieldPointerAction, FieldState};
use crate::theme;

const ICON_MINIMIZE: &[u8] = include_bytes!("../assets/icons/minimize.svg");
const ICON_MAXIMIZE: &[u8] = include_bytes!("../assets/icons/maximize.svg");
const ICON_RESTORE: &[u8] = include_bytes!("../assets/icons/restore.svg");
const ICON_CLOSE: &[u8] = include_bytes!("../assets/icons/close.svg");
const ICON_BACK: &[u8] = include_bytes!("../assets/icons/chevron_left.svg");
const ICON_DOWNLOAD: &[u8] = include_bytes!("../assets/icons/download.svg");
const COVER_PLACEHOLDER: &[u8] = include_bytes!("../assets/illustrations/cover-ficciones-mini.svg");

/// The height of the top row: 2.75 rem at the 16 px root the interface uses.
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
    /// The reader's own view controls, always drawn in this top row (no footer).
    pub view_controls: AnyElement,
    /// The window's mode; the miniature cover beside the title is drawn only maximized.
    pub layout: WindowLayout,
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
    /// F11 while focus is inside the bar (the page field): toggles concentration like the pages do.
    pub on_toggle_concentration: WindowAction,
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
    /// Starts the offered update's verified download, install and restart.
    pub install_update: WindowAction,
}

/// The bar itself. `maximized` is whether the window really is in the wide arrangement: the restore
/// drawing and the pressed control are the window's state, never a guess. `reader` is `Some` while a
/// document has the window and is not concentrating.
pub fn render(
    t: Translate,
    maximized: bool,
    actions: &BarActions,
    update: Option<UpdateChip>,
    reader: Option<ReaderChrome<'_>>,
    crumb: Option<&str>,
) -> AnyElement {
    let reading = reader.is_some();
    let on_double_click = actions.toggle_maximize.clone();
    let reader_toggle_concentration = reader
        .as_ref()
        .map(|reader| reader.on_toggle_concentration.clone());
    let mut bar = div()
        .id("window-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(if reading { px(10.0) } else { theme::space_2() })
        .h(px(BAR_HEIGHT))
        .w_full()
        .pl(if reading { px(20.0) } else { theme::space_4() })
        .pr(if reading { px(20.0) } else { px(5.6) })
        .bg(theme::canvas())
        .border_b_1()
        .border_color(theme::line())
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

    if let Some(toggle) = reader_toggle_concentration {
        bar = bar.on_key_down(move |event, window, cx| {
            if reader::reader_key(event) == Some(reader::ReaderKey::ToggleConcentration) {
                cx.stop_propagation();
                toggle(window, cx);
            }
        });
    }

    if let Some(reader) = reader {
        bar = bar.justify_start().child(reader_work(reader, t));
    } else if let Some(crumb) = crumb {
        // A screen that names itself in the top row keeps the quiet uppercase crumb on the left; the
        // three window controls stay on the right.
        bar = bar
            .child(
                div()
                    .flex_none()
                    .text_size(theme::text_xs())
                    .font_weight(theme::weight_medium())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(crumb.to_uppercase())),
            )
            .child(div().flex_1());
    } else {
        // V2 normal screens draw no duplicate wordmark or glass: the rail carries the brand and this
        // hairline row only carries the three window controls.
        bar = bar.justify_end();
    }

    if let Some(update) = update {
        bar = bar.child(update_chip_view(update, &actions.install_update));
    }

    bar.child(control_buttons(
        t,
        maximized,
        actions,
        if reading { 1.0 } else { 2.0 },
    ))
    .into_any_element()
}

/// The top-bar chip that announces a newer version and starts its install when pressed.
///
/// It sits beside the window controls on every screen, and only while an offer or an install is
/// live: an idle, current or failed check leaves the row exactly as it was. While installing it is
/// a quiet status pill, never a second press.
fn update_chip_view(update: UpdateChip, install: &WindowAction) -> AnyElement {
    let label = SharedString::from(update.label);
    let mut icon = svg().data(ICON_DOWNLOAD).size(px(13.0)).flex_none();
    let mut chip = div()
        .id("update-chip")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .h(px(26.0))
        .px(px(10.0))
        .rounded(theme::r_full())
        .border_1()
        .text_size(px(11.5))
        .font_weight(theme::weight_medium())
        .aria_label(label.clone());
    if update.installable {
        let handler = install.clone();
        icon = icon
            .text_color(theme::brand())
            .group_hover("update-chip-icon", |style| {
                style.text_color(theme::fg_on_loud())
            });
        chip = chip
            .group("update-chip-icon")
            .border_color(theme::brand_mid())
            .bg(theme::brand_mid_soft())
            .text_color(theme::fg())
            .cursor_pointer()
            .hover(|style| {
                style
                    .border_color(theme::brand())
                    .bg(theme::brand_mid())
                    .text_color(theme::fg_on_loud())
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_event, window, cx| handler(window, cx));
    } else {
        icon = icon.text_color(theme::fg_subtle());
        chip = chip
            .border_color(theme::line_strong())
            .bg(theme::surface_1())
            .text_color(theme::fg_muted());
    }
    chip.child(icon).child(label).into_any_element()
}

/// The three window controls shared by the normal bar and the onboarding top row.
///
/// Both rows draw the same 28 px buttons in the same order with the same labels, aria names and
/// behaviours: minimise, maximise/restore and close-to-the-tray.
pub(crate) fn control_buttons(
    t: Translate,
    maximized: bool,
    actions: &BarActions,
    gap: f32,
) -> impl IntoElement {
    let mut buttons = div().flex_none().flex().items_center().gap(px(gap));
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
    buttons
}

/// Whether the miniature work cover beside the title is drawn: only in the maximized state (S8).
pub fn cover_visible(layout: WindowLayout) -> bool {
    reader_wide_mode(layout)
}

/// The two pieces the page field visually shows: the current page and `/ total`.
pub fn page_field_parts(page: u32, total: Option<u32>) -> (String, Option<String>) {
    (
        page.to_string(),
        total.map(|total_pages| format!("/ {total_pages}")),
    )
}

/// The page field's full visual text, such as `63 / 174`.
pub fn page_field_text(page: u32, total: Option<u32>) -> String {
    let (current, total) = page_field_parts(page, total);
    match total {
        Some(total) => format!("{current} {total}"),
        None => current,
    }
}

/// The page field's accessible label: the localized jump control and the visual position.
pub fn page_field_aria_label(page: u32, total: Option<u32>, t: &Translate) -> String {
    format!("{}: {}", t.get("reader.jump"), page_field_text(page, total))
}

/// The miniature cover beside the title in the maximized reader, or the V2 placeholder when the
/// work has no cover path.
fn work_cover(path: Option<&Path>) -> AnyElement {
    match path {
        Some(path) => img(path.to_path_buf())
            .flex_none()
            .w(px(24.0))
            .h(px(36.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::surface_1())
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => theme::illustration(COVER_PLACEHOLDER)
            .flex_none()
            .w(px(24.0))
            .h(px(36.0))
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element(),
    }
}

/// The work the bar carries while a reader has the window, and the page chip or field.
fn reader_work(reader: ReaderChrome<'_>, t: Translate) -> AnyElement {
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

    let title = div()
        .min_w(px(0.0))
        .overflow_hidden()
        .text_size(px(13.0))
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .whitespace_nowrap()
        .text_ellipsis()
        .child(SharedString::from(reader.title.to_string()));

    let mut meta = div()
        .flex()
        .items_baseline()
        .gap(px(10.0))
        .flex_1()
        .min_w(px(0.0))
        .h(px(30.0))
        .child(title);
    if !reader.byline.is_empty() {
        meta = meta.child(
            div()
                .flex_none()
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
            SharedString::from(jump_label),
            reader.jump_focus,
            reader.jump_focused,
            text_input::FieldLook::Compact,
            reader.on_jump_focus.clone(),
            Rc::new(
                move |key: text_input::FieldKey, window: &mut Window, cx: &mut App| {
                    // The page field is the reader's while it is open: the pages under it must not
                    // also page on the same key. A key the field has no use for keeps bubbling, so
                    // F11 still reaches the bar's own concentration shortcut.
                    if !matches!(key, text_input::FieldKey::None) {
                        cx.stop_propagation();
                    }
                    jump_key(key, window, cx);
                },
            ),
            reader.on_jump_pointer.clone(),
        );
        let mut ask = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .child(field);
        if let Some(total) = reader.total {
            ask = ask.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(format!("/ {total}"))),
            );
        }
        ask.into_any_element()
    } else {
        let open = reader.on_jump_open.clone();
        let label = page_field_aria_label(reader.page, reader.total, &t);
        let (current, total) = page_field_parts(reader.page, reader.total);
        let mut field = div()
            .id("reader-page-field")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(26.0))
            .mx(px(8.0))
            .px(px(2.0))
            .border_b_1()
            .border_color(theme::line_strong())
            .text_size(px(11.0))
            .text_color(theme::fg_muted())
            .cursor_text()
            .aria_label(SharedString::from(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_event, window, cx| open(window, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .w(px(32.0))
                    .text_size(px(13.0))
                    .text_color(theme::fg())
                    .child(SharedString::from(current)),
            );
        if let Some(total) = total {
            field = field.child(SharedString::from(total));
        }
        field.into_any_element()
    };

    let mut work = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .flex_1()
        .min_w(px(0.0))
        .child(back_button);
    if cover_visible(reader.layout) {
        work = work.child(work_cover(reader.cover_path));
    }
    work = work
        .child(meta)
        .child(reader.view_controls)
        .child(chip_or_field);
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

    #[test]
    fn the_miniature_cover_is_drawn_beside_the_title_only_maximized() {
        assert!(!cover_visible(WindowLayout::Columns3));
        assert!(cover_visible(WindowLayout::Auto));
    }

    #[test]
    fn the_page_field_reads_current_over_total() {
        assert_eq!(
            page_field_parts(63, Some(174)),
            ("63".to_string(), Some("/ 174".to_string()))
        );
        assert_eq!(page_field_text(63, Some(174)), "63 / 174");
        assert_eq!(page_field_text(7, None), "7");
        let es = Locale::Es.translate();
        assert_eq!(
            page_field_aria_label(63, Some(174), &es),
            "Ir a la página: 63 / 174"
        );
    }
}
