//! The shell's permanent V2 navigation rail (S6).
//!
//! The compact 56 px rail is icon-only and centered in the windowed state. When the window is
//! maximized, the rail expands to 184 px and each destination shows its icon beside its localized
//! label. In both states the 26 px brand mark sits at the top, Inicio, Biblioteca and Historial
//! follow, and Ajustes is pinned to the bottom. The destination marked current comes from
//! `navbar_screen(view)` — never from a per-screen guess, so a category list keeps Inicio marked.
//! There is no bottom bar: the rail width is the only arrangement change.

use gpui::{div, prelude::*, px, svg, App, Pixels, Rgba, SharedString, Window};
use mirk_i18n::Translate;
use mirk_ui_model::screens::{navbar_screen, screen_label, Screen, View, SCREENS};

use crate::theme;

const ICON_HOME: &[u8] = include_bytes!("../assets/icons/nav_home.svg");
const ICON_LIBRARY: &[u8] = include_bytes!("../assets/icons/nav_library.svg");
const ICON_HISTORY: &[u8] = include_bytes!("../assets/icons/nav_history.svg");
const ICON_SETTINGS: &[u8] = include_bytes!("../assets/icons/nav_settings.svg");

const BUTTON_SIZE: f32 = 36.0;
const ICON_SIZE: f32 = 20.0;
const MARK_SIZE: f32 = 26.0;

/// The drawing for one destination, in the navigation's lighter hand.
fn icon_for(screen: Screen) -> &'static [u8] {
    match screen {
        Screen::Home => ICON_HOME,
        Screen::Library => ICON_LIBRARY,
        Screen::History => ICON_HISTORY,
        Screen::Settings => ICON_SETTINGS,
    }
}

/// The brand mark at the rail's top: Vigía, the owl that is a bookmark.
fn brand_mark() -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(MARK_SIZE))
        .mb(px(18.0))
        .child(
            theme::illustration(theme::BRAND_MARK)
                .w(px(MARK_SIZE))
                .h(px(MARK_SIZE)),
        )
}

/// The floating label shown when a rail destination is hovered.
struct NavTooltip {
    label: SharedString,
}

impl gpui::Render for NavTooltip {
    fn render(
        &mut self,
        _window: &mut Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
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

/// The geometry and visibility rules for the rail's compact and expanded states.
#[derive(Clone, Copy, PartialEq, Debug)]
struct RailMetrics {
    width: f32,
    pad_x: f32,
    item_height: f32,
    item_pad_x: f32,
    item_gap: f32,
    indicator_left: f32,
    radius: Pixels,
    full_width_items: bool,
    show_labels: bool,
    show_tooltip: bool,
    label_size: f32,
    active_surface: Rgba,
}

/// The rail metrics for the current window state.
fn rail_metrics(expanded: bool) -> RailMetrics {
    if expanded {
        RailMetrics {
            width: theme::rail_width(true),
            pad_x: 12.0,
            item_height: 38.0,
            item_pad_x: 10.0,
            item_gap: 10.0,
            indicator_left: -12.0,
            radius: theme::r_md(),
            full_width_items: true,
            show_labels: true,
            show_tooltip: false,
            label_size: 13.5,
            active_surface: theme::surface_2(),
        }
    } else {
        RailMetrics {
            width: theme::rail_width(false),
            pad_x: 0.0,
            item_height: BUTTON_SIZE,
            item_pad_x: 0.0,
            item_gap: 0.0,
            indicator_left: -10.0,
            radius: theme::r_sm(),
            full_width_items: false,
            show_labels: false,
            show_tooltip: true,
            label_size: 13.5,
            active_surface: theme::surface_1(),
        }
    }
}

/// One destination button: 36 px icon-only windowed, or a full-width 38 px row with its label
/// expanded. The active row keeps the 2 px left brand-mid indicator at the rail's edge.
fn destination_button(
    destination: Screen,
    active: Screen,
    t: Translate,
    expanded: bool,
    on_select: impl Fn(Screen, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let metrics = rail_metrics(expanded);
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
        .left(px(metrics.indicator_left))
        .top(px(9.0))
        .bottom(px(9.0))
        .w(px(2.0))
        .rounded(px(2.0))
        .bg(theme::brand_mid());

    let tooltip_label = SharedString::from(label.clone());
    let mut item = div()
        .id(SharedString::from(format!("nav-{}", destination.as_str())))
        .group(icon_group.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .rounded(metrics.radius)
        .cursor_pointer()
        .aria_label(SharedString::from(label.clone()))
        .aria_selected(is_active)
        .when(!metrics.full_width_items, |item| {
            item.size(px(metrics.item_height)).justify_center()
        })
        .when(metrics.full_width_items, |item| {
            item.h(px(metrics.item_height))
                .w_full()
                .justify_start()
                .gap(px(metrics.item_gap))
                .px(px(metrics.item_pad_x))
        })
        .text_color(icon_color)
        .when(is_active, |item| item.bg(metrics.active_surface))
        .hover(move |style| {
            style
                .bg(if is_active {
                    metrics.active_surface
                } else {
                    theme::surface_1()
                })
                .text_color(theme::fg())
        })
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
        );
    if metrics.show_labels {
        item = item.child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_size(px(metrics.label_size))
                .line_height(px(metrics.label_size))
                .font_weight(theme::weight_medium())
                .child(SharedString::from(label)),
        );
    }
    if metrics.show_tooltip {
        item = item.tooltip(move |_window, cx| {
            cx.new(|_| NavTooltip {
                label: tooltip_label.clone(),
            })
            .into()
        });
    }
    item
}

/// Renders the permanent left rail with `navbar_screen(view)` marked current.
pub fn render(
    view: View,
    t: Translate,
    expanded: bool,
    on_select: impl Fn(Screen, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let metrics = rail_metrics(expanded);
    let active = navbar_screen(view);
    let mut top = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .w_full()
        .when(expanded, |top| top.items_start())
        .when(!expanded, |top| top.items_center());
    let mut foot = None;
    for destination in SCREENS {
        let button = destination_button(destination, active, t, expanded, on_select.clone());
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
        .when(expanded, |rail| rail.items_start().px(px(metrics.pad_x)))
        .when(!expanded, |rail| rail.items_center())
        .w(px(metrics.width))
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

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    #[test]
    fn the_rail_is_184_with_text_rows_when_maximized_and_56_centered_when_windowed() {
        let compact = rail_metrics(false);
        assert_eq!(compact.width, 56.0);
        assert_eq!(compact.pad_x, 0.0);
        assert_eq!(compact.item_height, BUTTON_SIZE);
        assert_eq!(compact.item_pad_x, 0.0);
        assert_eq!(compact.item_gap, 0.0);
        assert_eq!(compact.indicator_left, -10.0);
        assert_eq!(compact.radius, theme::r_sm());
        assert!(!compact.full_width_items);
        assert!(!compact.show_labels);
        assert!(compact.show_tooltip);
        assert_eq!(compact.active_surface, theme::surface_1());

        let expanded = rail_metrics(true);
        assert_eq!(expanded.width, 184.0);
        assert_eq!(expanded.pad_x, 12.0);
        assert_eq!(expanded.item_height, 38.0);
        assert_eq!(expanded.item_pad_x, 10.0);
        assert_eq!(expanded.item_gap, 10.0);
        assert_eq!(expanded.indicator_left, -12.0);
        assert_eq!(expanded.radius, theme::r_md());
        assert!(expanded.full_width_items);
        assert!(expanded.show_labels);
        assert!(!expanded.show_tooltip);
        assert_eq!(expanded.label_size, 13.5);
        assert_eq!(expanded.active_surface, theme::surface_2());
    }

    #[test]
    fn the_visible_labels_are_the_existing_localized_destination_names() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(screen_label(Screen::Home, &es), "Inicio");
        assert_eq!(screen_label(Screen::Library, &es), "Biblioteca");
        assert_eq!(screen_label(Screen::History, &es), "Historial");
        assert_eq!(screen_label(Screen::Settings, &es), "Ajustes");
        assert_eq!(screen_label(Screen::Home, &en), "Home");
        assert_eq!(screen_label(Screen::Library, &en), "Library");
        assert_eq!(screen_label(Screen::History, &en), "History");
        assert_eq!(screen_label(Screen::Settings, &en), "Settings");
    }
}
