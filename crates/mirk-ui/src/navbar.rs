//! The shell's permanent V2 navigation rail (S6).
//!
//! One 56 px rail at every width: the 26 px brand mark at the top, Inicio and Biblioteca beneath it,
//! and Ajustes pinned to the bottom. The destination marked current comes from `navbar_screen(view)` —
//! never from a per-screen guess, so a category list keeps Inicio marked. There is no bottom bar and
//! no width-dependent arrangement anymore.

use gpui::{deferred, div, prelude::*, px, svg, App, SharedString, Window};
use mirk_i18n::Translate;
use mirk_ui_model::screens::{navbar_screen, screen_label, Screen, View, SCREENS};

use crate::theme;

const ICON_HOME: &[u8] = include_bytes!("../assets/icons/nav_home.svg");
const ICON_LIBRARY: &[u8] = include_bytes!("../assets/icons/nav_library.svg");
const ICON_SETTINGS: &[u8] = include_bytes!("../assets/icons/nav_settings.svg");

const BUTTON_SIZE: f32 = 36.0;
const ICON_SIZE: f32 = 20.0;
const MARK_SIZE: f32 = 26.0;

/// The drawing for one destination, in the navigation's lighter hand.
fn icon_for(screen: Screen) -> &'static [u8] {
    match screen {
        Screen::Home => ICON_HOME,
        Screen::Library => ICON_LIBRARY,
        Screen::Settings => ICON_SETTINGS,
    }
}

/// The brand mark at the rail's top: the brand surface with the display-face `m`.
fn brand_mark() -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(MARK_SIZE))
        .mb(px(18.0))
        .rounded(theme::r_xs())
        .bg(theme::brand())
        .text_color(theme::fg_on_loud())
        .font_family(theme::FONT_DISPLAY)
        .text_size(px(17.0))
        .line_height(px(17.0))
        .child("m")
}

/// One destination button: 36 px, 20 px icon, active surface and the 2 px left brand-mid indicator.
fn destination_button(
    destination: Screen,
    active: Screen,
    t: Translate,
    on_select: impl Fn(Screen, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let is_active = destination == active;
    let label = screen_label(destination, &t);
    let icon_group = format!("nav-item-{}", destination.as_str());
    let icon_color = if is_active {
        theme::fg()
    } else {
        theme::fg_muted()
    };

    let indicator = div()
        .absolute()
        .left(px(-10.0))
        .top(px(9.0))
        .bottom(px(9.0))
        .w(px(2.0))
        .rounded(px(2.0))
        .bg(theme::brand_mid());

    // The label belongs to the rail, but it must float over the screen column beside it: GPUI paints
    // later siblings above the rail, so the tooltip is deferred into the overlay pass with an opaque
    // surface instead of being covered by (or letting the page show through) the screen content.
    let tooltip = deferred(
        div()
            .absolute()
            .left(px(44.0))
            .top(px(4.0))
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
            .opacity(0.0)
            .group_hover(icon_group.clone(), |style| style.opacity(1.0))
            .child(SharedString::from(label.clone())),
    );

    div()
        .id(SharedString::from(format!("nav-{}", destination.as_str())))
        .group(icon_group.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BUTTON_SIZE))
        .rounded(theme::r_sm())
        .cursor_pointer()
        .aria_label(SharedString::from(label))
        .aria_selected(is_active)
        .text_color(icon_color)
        .when(is_active, |item| item.bg(theme::surface_1()))
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .on_click(move |_event, window, cx| on_select(destination, window, cx))
        .when(is_active, |item| item.child(indicator))
        .child(
            div().flex_none().child(
                svg()
                    .data(icon_for(destination))
                    .size(px(ICON_SIZE))
                    .text_color(icon_color)
                    .group_hover(icon_group, |style| style.text_color(theme::fg())),
            ),
        )
        .child(tooltip)
}

/// Renders the permanent left rail with `navbar_screen(view)` marked current.
pub fn render(
    view: View,
    t: Translate,
    on_select: impl Fn(Screen, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let active = navbar_screen(view);
    let mut top = div().flex().flex_col().items_center().gap(px(4.0)).w_full();
    let mut foot = None;
    for destination in SCREENS {
        let button = destination_button(destination, active, t, on_select.clone());
        if destination == Screen::Settings {
            foot = Some(button);
        } else {
            top = top.child(button);
        }
    }

    let mut rail = div()
        .id("navbar")
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .w(px(theme::RAIL_WIDTH))
        .pt(px(14.0))
        .pb(px(16.0))
        .bg(theme::canvas())
        .border_r_1()
        .border_color(theme::line())
        .aria_label(SharedString::from(t.get("nav.ariaLabel")))
        .child(brand_mark())
        .child(top);

    if let Some(foot) = foot {
        rail = rail.child(div().flex_1()).child(foot);
    }
    rail
}
