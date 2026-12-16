//! The shell's navigation (`Navbar.svelte`).
//!
//! One list of three destinations in two arrangements: the bottom bar over a narrow window, and the
//! left sidebar in the full-screen arrangement that has the room for it. `mirk_ui_model::window::nav_mode`
//! decides which arrangement a layout and measured width allow (the 838 px line), and the destination
//! marked current comes from `navbar_screen(view)` — never from a per-screen guess, so a category list
//! keeps Inicio marked and the suggestions queue keeps Biblioteca marked.

use gpui::{App, SharedString, Window, div, prelude::*, px, svg};
use mirk_i18n::Translate;
use mirk_ui_model::screens::{navbar_screen, screen_label, Screen, View, SCREENS};
use mirk_ui_model::window::NavMode;

use crate::theme;

const ICON_HOME: &[u8] = include_bytes!("../assets/icons/nav_home.svg");
const ICON_LIBRARY: &[u8] = include_bytes!("../assets/icons/nav_library.svg");
const ICON_SETTINGS: &[u8] = include_bytes!("../assets/icons/nav_settings.svg");

/// The sidebar's visual width in the full-screen arrangement: 10.5 rem at the 18 px full-screen root
/// (`Navbar.svelte` L15), which is what leaves the grid its column for a page of fourteen documents.
pub(crate) const SIDEBAR_WIDTH: f32 = 189.0;

/// The drawing for one destination, in the navigation's lighter 1.2 hand.
fn icon_for(screen: Screen) -> &'static [u8] {
    match screen {
        Screen::Home => ICON_HOME,
        Screen::Library => ICON_LIBRARY,
        Screen::Settings => ICON_SETTINGS,
    }
}

/// The navigation, in the arrangement `mode` names and with `navbar_screen(view)` marked current.
///
/// `on_select` is handed the destination the reader pressed; the shell owns the navigation so the bar
/// never keeps a screen of its own.
pub fn render(
    mode: NavMode,
    view: View,
    t: Translate,
    on_select: impl Fn(Screen, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let active = navbar_screen(view);
    let side = mode == NavMode::Side;

    let mut nav = div()
        .id("navbar")
        .flex()
        .flex_none()
        .bg(theme::glass())
        .aria_label(SharedString::from(t.get("nav.ariaLabel")));

    nav = if side {
        nav.flex_col()
            .w(px(SIDEBAR_WIDTH))
            .gap(px(3.6))
            .pt(px(12.6))
            .pb(px(12.6))
            .pl(px(9.9))
            .pr(px(9.9))
            .border_r_1()
            .border_color(theme::glass_border())
    } else {
        nav.flex_row()
            .w_full()
            .gap(px(3.2))
            .pt(px(4.8))
            .pb(px(5.6))
            .pl(px(8.0))
            .pr(px(8.0))
            .border_t_1()
            .border_color(theme::glass_border())
    };

    for destination in SCREENS {
        let is_active = destination == active;
        let label = screen_label(destination, &t);
        let select = on_select.clone();

        let icon_group = format!("nav-icon-{}", destination.as_str());
        let mut item = div()
            .id(SharedString::from(format!("nav-{}", destination.as_str())))
            .group(icon_group.clone())
            .flex()
            .items_center()
            .cursor_pointer()
            .rounded(theme::r_md())
            .aria_label(SharedString::from(label.clone()))
            .aria_selected(is_active)
            .text_color(if is_active { theme::fg() } else { theme::fg_subtle() })
            .font_weight(theme::weight_medium())
            .when(is_active, |item| item.bg(theme::nav_active_fill()))
            .hover(move |style| {
                if is_active {
                    style
                } else {
                    style.text_color(theme::fg())
                }
            })
            .on_click(move |_event, window, cx| select(destination, window, cx));

        item = if side {
            item.w_full()
                .min_h(px(52.2))
                .justify_start()
                .gap(px(11.7))
                .pt(px(9.0))
                .pb(px(9.0))
                .pl(px(12.6))
                .pr(px(12.6))
                .text_size(theme::text_sm())
        } else {
            item.flex_1()
                .min_w(px(0.0))
                .min_h(px(46.4))
                .flex_col()
                .justify_center()
                .gap(px(1.6))
                .pt(px(4.0))
                .pb(px(4.0))
                .pl(px(5.6))
                .pr(px(5.6))
                .text_size(theme::text_xs())
        };

        let icon_size = if side { 22.0 } else { 20.0 };
        let icon_color = if is_active {
            theme::nav_active_icon()
        } else {
            theme::fg_subtle()
        };

        item = item
            .child(
                div().flex_none().child({
                    let glyph = svg()
                        .data(icon_for(destination))
                        .size(px(icon_size))
                        .text_color(icon_color);
                    if is_active {
                        glyph
                    } else {
                        glyph.group_hover(icon_group, |style| style.text_color(theme::fg()))
                    }
                }),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(SharedString::from(label)),
            );

        nav = nav.child(item);
    }

    nav
}
