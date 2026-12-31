//! The custom 44 px top row (A2, S6/S8).
//!
//! The application is undecorated on purpose, so this row doubles as the title bar: pressing it moves
//! the window, a double click toggles the two window states, and it draws exactly three controls —
//! minimise, maximise/restore and close-to-tray. The bar is a drag handle, not a control; every press
//! that is not on one of the buttons becomes a window drag.
//!
//! Normal screens draw it as a hairline row on the canvas with no wordmark or glass; the permanent rail
//! already carries the brand. While a document is open the same 44 px row carries the way back, the
//! miniature cover and the stacked title/byline on the left, the maximized reader's page field, zoom
//! menu and concentration control before a hairline divider, and the three window controls on the
//! right. The bar renders what it is handed and holds none of that state.
//!
//! The bar stays visible in full screen so closing to the tray remains reachable there; concentration
//! hides the whole strip at the shell, because concentration is no chrome at all.

use std::path::Path;

use gpui::{
    div, img, prelude::*, px, svg, AnyElement, App, MouseButton, ObjectFit, SharedString, Window,
};
use mirk_i18n::Translate;
use mirk_ui_model::update::UpdateChip;
use mirk_ui_model::window::WindowLayout;

use crate::actions::WindowAction;
use crate::reader;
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

/// The widest the stacked title/byline may grow before it truncates, so it never collides with the
/// maximized reader's controls.
const TITLE_META_MAX_WIDTH: f32 = 560.0;

/// The byline's small uppercase size: 9 px in the approved reading-bar mockup.
pub(crate) const READER_BYLINE_TEXT_SIZE: f32 = 9.0;

/// The hairline divider separating the window controls from the content beside them.
const WINDOW_CONTROL_DIVIDER_WIDTH: f32 = 1.0;
const WINDOW_CONTROL_DIVIDER_HEIGHT: f32 = 20.0;
const WINDOW_CONTROL_DIVIDER_MARGIN: f32 = 6.0;
const WINDOW_CONTROL_DIVIDER_PADDING: f32 = 10.0;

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
/// The top row carries the way back, the miniature cover and the stacked title/byline on the left,
/// plus the maximized reader's controls before the divider when the document is ready.
pub struct ReaderChrome<'a> {
    /// The work's title, as the listing resolved it; names the miniature cover for assistive tech and
    /// on hover, and shows in full in the title tooltip when the bar truncates it.
    pub title: &'a str,
    /// The authors joined for the bar; empty when nobody is named.
    pub byline: &'a str,
    /// The work's cover on disk, when one exists.
    pub cover_path: Option<&'a Path>,
    /// The window's mode; the miniature cover is drawn in both the windowed and maximized layouts.
    pub layout: WindowLayout,
    /// The way out: back to the screen the document was opened from.
    pub on_back: WindowAction,
    /// The maximized reader's page, zoom and concentration controls; `None` in the windowed layout
    /// (where the bottom bar owns them).
    pub max_controls: Option<AnyElement>,
    /// F11 while focus is inside the bar (the page field or zoom control): toggles concentration like
    /// the pages do.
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
    let mut max_controls: Option<AnyElement> = None;
    let mut bar = div()
        .id("window-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(if reading { px(8.0) } else { theme::space_2() })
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

    if let Some(mut reader) = reader {
        max_controls = reader.max_controls.take();
        bar = bar.justify_start().child(reader_work(&reader, t));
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

    if let Some(controls) = max_controls {
        bar = bar.child(controls);
    }

    if let Some(update) = update {
        bar = bar.child(
            div()
                .flex_none()
                .mr(px(8.0))
                .child(update_chip_view(update, &actions.install_update)),
        );
    }

    if reading {
        bar.child(reader_window_controls(t, maximized, actions, 1.0))
            .into_any_element()
    } else {
        bar.child(control_buttons(t, maximized, actions, 2.0))
            .into_any_element()
    }
}

/// The three window controls with the hairline divider that separates them from the reader content
/// (and, when maximized, from the reading-controls group).
fn reader_window_controls(
    t: Translate,
    maximized: bool,
    actions: &BarActions,
    gap: f32,
) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .child(
            div()
                .flex_none()
                .w(px(WINDOW_CONTROL_DIVIDER_WIDTH))
                .h(px(WINDOW_CONTROL_DIVIDER_HEIGHT))
                .ml(px(WINDOW_CONTROL_DIVIDER_MARGIN))
                .mr(px(WINDOW_CONTROL_DIVIDER_PADDING))
                .bg(theme::line()),
        )
        .child(control_buttons(t, maximized, actions, gap))
        .into_any_element()
}

/// The top-bar chip that announces a newer version and starts its install when pressed, or names the
/// installed version when there is nothing newer.
///
/// It sits beside the window controls on every screen. While an offer or install is live it carries
/// the download glyph; while installing it is a quiet status pill, never a second press. Without an
/// offer it is the installed version as neutral text, no glyph and no press.
fn update_chip_view(update: UpdateChip, install: &WindowAction) -> AnyElement {
    let label = SharedString::from(update.label);
    let accessible_label = SharedString::from(update.accessible_label);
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
        .aria_label(accessible_label);
    if update.installable {
        let handler = install.clone();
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
        chip = chip
            .border_color(theme::line_strong())
            .bg(theme::surface_1())
            .text_color(theme::fg_muted());
    }
    if update.show_icon {
        let mut icon = svg().data(ICON_DOWNLOAD).size(px(13.0)).flex_none();
        if update.installable {
            icon = icon
                .text_color(theme::brand())
                .group_hover("update-chip-icon", |style| {
                    style.text_color(theme::fg_on_loud())
                });
        } else {
            icon = icon.text_color(theme::fg_subtle());
        }
        chip = chip.child(icon);
    }
    chip.child(label).into_any_element()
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
                .aria_label(label.clone())
                .tooltip(control_tooltip(label))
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

/// Whether the miniature work cover is drawn beside the back button: both the windowed and the
/// maximized layouts show it.
pub fn cover_visible(layout: WindowLayout) -> bool {
    matches!(layout, WindowLayout::Columns3 | WindowLayout::Auto)
}

/// The quiet tooltip that names the open work when the pointer rests on its miniature cover.
struct ReaderCoverTooltip {
    label: SharedString,
}

/// The compact bubble every reader option tooltip draws: canvas ground, strong hairline, menu shadow,
/// small padding and one nowrap line of 12 px foreground text.
fn reader_tooltip_bubble(label: SharedString) -> impl IntoElement {
    div()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(theme::r_sm())
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::canvas())
        .shadow(theme::menu_shadow())
        .text_size(px(12.0))
        .font_weight(theme::weight_regular())
        .text_color(theme::fg())
        .whitespace_nowrap()
        .child(label)
}

/// The hover label of a reader option; matches `ReaderTitleTooltip`'s compact popover style.
struct ReaderControlTooltip {
    label: SharedString,
}

impl gpui::Render for ReaderControlTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        reader_tooltip_bubble(self.label.clone())
    }
}

/// Builds the hover popover for a reader option from its localized label.
pub(crate) fn control_tooltip(
    label: SharedString,
) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    move |_window, cx| {
        cx.new(|_| ReaderControlTooltip {
            label: label.clone(),
        })
        .into()
    }
}

/// The tooltip that always shows the work's full title when the pointer rests on the truncated title.
struct ReaderTitleTooltip {
    label: SharedString,
}

impl gpui::Render for ReaderTitleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        reader_tooltip_bubble(self.label.clone())
    }
}

/// The back control's label, shared by its accessible name and its hover tooltip.
fn reader_back_label(t: &Translate) -> SharedString {
    SharedString::from(t.get("reader.back"))
}

/// The byline is drawn in small uppercase letters; GPUI has no text-transform, so uppercase here.
fn reader_byline_label(byline: &str) -> String {
    byline.to_uppercase()
}

/// The label the title tooltip always carries in full, even when the bar truncates the title.
fn reader_title_tooltip(title: &str) -> SharedString {
    SharedString::from(title.to_string())
}

impl gpui::Render for ReaderCoverTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(theme::r_sm())
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::canvas())
            .shadow(theme::menu_shadow())
            .text_size(theme::text_sm())
            .text_color(theme::fg())
            .whitespace_nowrap()
            .child(self.label.clone())
    }
}

/// The miniature cover beside the back button, or the V2 placeholder when the work has no cover
/// path. The work's title names it in its accessible label and its tooltip.
fn work_cover(path: Option<&Path>, title: &str) -> AnyElement {
    let cover: AnyElement = match path {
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
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
    };
    let tooltip_label = title.to_string();
    div()
        .id("reader-cover")
        .flex_none()
        .aria_label(SharedString::from(title.to_string()))
        .tooltip(move |_window, cx| {
            cx.new(|_| ReaderCoverTooltip {
                label: SharedString::from(tooltip_label.clone()),
            })
            .into()
        })
        .child(cover)
        .into_any_element()
}

/// The work chrome on the left of the top row while a reader has the window: the way back, the
/// miniature cover and the stacked title/byline.
fn reader_work(reader: &ReaderChrome<'_>, t: Translate) -> AnyElement {
    let back = reader.on_back.clone();
    let back_label = reader_back_label(&t);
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
        .aria_label(back_label.clone())
        .tooltip(control_tooltip(back_label))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_event, window, cx| back(window, cx))
        .child(
            svg()
                .data(ICON_BACK)
                .size(px(16.0))
                .text_color(theme::fg_muted())
                .group_hover("reader-back-icon", |style| style.text_color(theme::fg())),
        );

    let title_text = SharedString::from(reader.title.to_string());
    let tooltip_title = reader_title_tooltip(reader.title);
    let title = div()
        .id("reader-title")
        .w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .font_family(theme::FONT_DISPLAY)
        .text_size(px(15.0))
        .line_height(px(16.5))
        .font_weight(theme::weight_regular())
        .text_color(theme::fg())
        .tooltip(move |_window, cx| {
            cx.new(|_| ReaderTitleTooltip {
                label: tooltip_title.clone(),
            })
            .into()
        })
        .child(title_text);

    let mut meta = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(1.0))
        .flex_1()
        .min_w(px(0.0))
        .max_w(px(TITLE_META_MAX_WIDTH))
        .ml(px(2.0))
        .pr(px(10.0))
        .child(title);
    if !reader.byline.is_empty() {
        let byline = SharedString::from(reader_byline_label(reader.byline));
        let byline_text = div()
            .id("reader-byline")
            .w_full()
            .min_w(px(0.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(READER_BYLINE_TEXT_SIZE))
            .line_height(px(12.0))
            .font_weight(theme::weight_medium())
            .text_color(theme::fg_muted())
            .child(byline);
        meta = meta.child(byline_text);
    }

    let mut work = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .flex_1()
        .min_w(px(0.0))
        .child(back_button);
    if cover_visible(reader.layout) {
        work = work.child(work_cover(reader.cover_path, reader.title));
    }
    work.child(meta).into_any_element()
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
    fn the_miniature_cover_is_drawn_in_both_layouts() {
        assert!(cover_visible(WindowLayout::Columns3));
        assert!(cover_visible(WindowLayout::Auto));
    }

    #[test]
    fn the_reader_top_bar_chrome_carries_title_byline_and_max_controls() {
        let long_title = "Ficciones y otros cuentos completos de la biblioteca personal";
        let chrome = ReaderChrome {
            title: long_title,
            byline: "Jorge Luis Borges",
            cover_path: None,
            layout: WindowLayout::Columns3,
            on_back: std::rc::Rc::new(|_, _| {}),
            max_controls: None,
            on_toggle_concentration: std::rc::Rc::new(|_, _| {}),
        };
        assert_eq!(chrome.title, long_title);
        assert_eq!(reader_byline_label(chrome.byline), "JORGE LUIS BORGES");
        assert_eq!(
            reader_title_tooltip(chrome.title).to_string(),
            long_title.to_string()
        );
        assert_eq!(TITLE_META_MAX_WIDTH, 560.0);
        assert!(cover_visible(chrome.layout));
        // The top row's only buttons are the three window controls; reading controls live below
        // in the windowed layout and come in as `max_controls` in the maximized one.
        let t = Locale::Es.translate();
        assert_eq!(
            ids(t, false),
            ["window-minimize", "window-maximize", "window-close"]
        );
    }

    #[test]
    fn the_reader_title_tooltip_always_shows_the_full_title() {
        let long_title = "Ficciones y otros cuentos completos de la biblioteca personal";
        let tip = ReaderTitleTooltip {
            label: reader_title_tooltip(long_title),
        };
        assert_eq!(tip.label.to_string(), long_title.to_string());
    }

    #[test]
    fn the_reader_byline_uses_the_9_px_small_caps_rule() {
        assert_eq!(READER_BYLINE_TEXT_SIZE, 9.0);
        let source = include_str!("window_bar.rs");
        let byline = source
            .split("let byline_text = div()")
            .nth(1)
            .and_then(|rest| rest.split(".child(SharedString::from(byline));").next())
            .expect("the byline element");
        assert!(byline.contains(".text_size(px(READER_BYLINE_TEXT_SIZE))"));
        assert!(byline.contains(".text_color(theme::fg_muted())"));
    }

    #[test]
    fn the_back_and_window_control_tooltips_match_their_localized_labels() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(reader_back_label(&es).to_string(), "Volver");
        assert_eq!(reader_back_label(&en).to_string(), "Back");
        assert_eq!(Locale::Es.translate().get("reader.back"), "Volver");
        for t in [es, en] {
            let windowed = controls(t, false);
            assert_eq!(windowed[0].label, t.get("window.minimize"));
            assert_eq!(windowed[1].label, t.get("window.maximize"));
            assert_eq!(windowed[2].label, t.get("window.close"));
            let restored = controls(t, true);
            assert_eq!(restored[1].label, t.get("window.restore"));
        }
        let source = include_str!("window_bar.rs");
        let controls_source = source
            .split("pub(crate) fn control_buttons(")
            .nth(1)
            .and_then(|rest| rest.split("/// Whether the miniature work cover").next())
            .expect("control_buttons");
        assert!(controls_source.contains(".aria_label(label.clone())"));
        assert!(controls_source.contains(".tooltip(control_tooltip(label))"));
        let back_source = source
            .split("let back_button = div()")
            .nth(1)
            .and_then(|rest| rest.split("let title_text =").next())
            .expect("the back button");
        assert!(back_source.contains(".aria_label(back_label.clone())"));
        assert!(back_source.contains(".tooltip(control_tooltip(back_label))"));
    }

    #[test]
    fn the_update_chip_draws_the_icon_only_when_asked_and_uses_its_accessible_label() {
        let source = include_str!("window_bar.rs");
        let chip_source = source
            .split("fn update_chip_view(")
            .nth(1)
            .and_then(|rest| rest.split("/// The three window controls").next())
            .expect("update_chip_view");
        assert!(chip_source.contains(".aria_label(accessible_label)"));
        let icon_block = chip_source
            .split("if update.show_icon {")
            .nth(1)
            .and_then(|rest| rest.split(".child(label)").next())
            .expect("the conditional icon block");
        assert!(icon_block.contains("svg().data(ICON_DOWNLOAD)"));
        let before_icon = chip_source
            .split("if update.show_icon {")
            .next()
            .expect("everything before the icon block");
        assert!(!before_icon.contains("ICON_DOWNLOAD"));
    }

    #[test]
    fn the_window_controls_are_separated_by_a_hairline_divider() {
        assert_eq!(WINDOW_CONTROL_DIVIDER_WIDTH, 1.0);
        assert_eq!(WINDOW_CONTROL_DIVIDER_HEIGHT, 20.0);
        assert_eq!(WINDOW_CONTROL_DIVIDER_MARGIN, 6.0);
        assert_eq!(WINDOW_CONTROL_DIVIDER_PADDING, 10.0);
    }

    #[test]
    fn the_title_and_byline_are_single_line_with_ellipsis() {
        let source = include_str!("window_bar.rs");
        let title = source
            .split("let title = div()")
            .nth(1)
            .and_then(|rest| rest.split(".child(title_text);").next())
            .expect("the title element");
        for needle in [
            ".overflow_hidden()",
            ".whitespace_nowrap()",
            ".text_ellipsis()",
            ".min_w(px(0.0))",
            ".font_family(theme::FONT_DISPLAY)",
            ".text_size(px(15.0))",
            ".font_weight(theme::weight_regular())",
        ] {
            assert!(title.contains(needle), "the title is missing {needle}");
        }
        let byline = source
            .split("let byline_text = div()")
            .nth(1)
            .and_then(|rest| rest.split(".child(SharedString::from(byline));").next())
            .expect("the byline element");
        for needle in [
            ".overflow_hidden()",
            ".whitespace_nowrap()",
            ".text_ellipsis()",
            ".min_w(px(0.0))",
            ".text_size(px(READER_BYLINE_TEXT_SIZE))",
            ".font_weight(theme::weight_medium())",
        ] {
            assert!(byline.contains(needle), "the byline is missing {needle}");
        }
    }
}
