//! Ajustes: the index of three cards (`SettingsScreen.svelte`).
//!
//! Ajustes is an index, one card per kind of setting: an icon, a name and ONE line saying what lives
//! inside. There is no intro paragraph and no fourth section. The whole card is the target, not a link
//! at its end, and the Aplicación card carries a small waiting mark when a newer version sits
//! unclaimed — the notice opens once per version, so after a refusal this mark is the only trace left.

use std::rc::Rc;

use gpui::{div, prelude::*, px, svg, AnyElement, App, SharedString, Window};
use mirk_i18n::Translate;
use mirk_ui_model::screens::{
    settings_section_summary, settings_section_title, SettingsSection, SETTINGS_SECTIONS,
};
use mirk_ui_model::update::{is_update_waiting, UpdateState};
use mirk_ui_model::window::WindowLayout;

use crate::library_screen;
use crate::theme;

const ICON_LIBRARY: &[u8] = include_bytes!("../assets/icons/settings_library.svg");
const ICON_WINDOW: &[u8] = include_bytes!("../assets/icons/settings_window.svg");
const ICON_APP: &[u8] = include_bytes!("../assets/icons/settings_app.svg");
const ICON_CHEVRON: &[u8] = include_bytes!("../assets/icons/chevron_right.svg");
const ICON_BACK: &[u8] = include_bytes!("../assets/icons/arrow_left.svg");

/// The index's two-column breakpoint: the `@media (min-width: 52rem)` the Svelte screen names.
const WIDE_BREAKPOINT: f64 = 52.0 * 16.0;

/// What opening one section does: route to its sub-screen through the shell's own navigation.
pub type OpenSectionAction = Rc<dyn Fn(SettingsSection, &mut Window, &mut App)>;

/// The drawing that names one section in the index, in the navigation's own hand.
fn section_icon(section: SettingsSection) -> &'static [u8] {
    match section {
        SettingsSection::Library => ICON_LIBRARY,
        SettingsSection::Window => ICON_WINDOW,
        SettingsSection::App => ICON_APP,
    }
}

/// Whether the index draws the waiting mark on this section's card.
///
/// The mark sits on Aplicación, which is where the decision lives, and only while a newer version
/// waits unclaimed (`mirk_ui_model::update::is_update_waiting`).
pub fn section_shows_update_mark(section: SettingsSection, update: &UpdateState) -> bool {
    section == SettingsSection::App && is_update_waiting(update)
}

/// The way back the three Ajustes sub-screens share: a 28 px pill with its own border, a chevron in
/// the brand colour and the catalogue's own words.
pub(crate) fn back_button(
    t: &Translate,
    back: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id("settings-back")
        .flex()
        .flex_none()
        .self_start()
        .items_center()
        .gap(px(4.8))
        .h(px(28.0))
        .pl(px(8.0))
        .pr(px(11.2))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_full())
        .bg(theme::surface_1())
        .text_size(theme::text_xs())
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::surface_2())
                .border_color(theme::line_strong())
        })
        .aria_label(SharedString::from(t.get("settings.backLabel")))
        .on_click(move |_event, window, cx| back(window, cx))
        .child(
            div().flex_none().text_color(theme::brand()).child(
                svg()
                    .data(ICON_BACK)
                    .size(px(12.0))
                    .text_color(theme::brand()),
            ),
        )
        .child(SharedString::from(t.get("settings.back")))
}

/// The screen's title in the display face.
pub(crate) fn heading(text: String) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(text))
}

/// Renders the Ajustes index: its heading and the three cards in the owner's order.
pub fn render(
    update: &UpdateState,
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    on_open_section: OpenSectionAction,
) -> AnyElement {
    let available = library_screen::content_width(layout, window_width);
    let wide = window_width.is_some_and(|width| width >= WIDE_BREAKPOINT);
    let gap = if wide { 12.0 } else { 9.6 };
    let card_width = if wide {
        ((available - 12.0) / 2.0).max(0.0)
    } else {
        available
    };
    let card_min_height = if wide { 104.0 } else { 86.0 };

    let mut cards = div().flex().flex_row().flex_wrap().gap(px(gap)).w_full();

    for section in SETTINGS_SECTIONS {
        let open = on_open_section.clone();
        let name = settings_section_title(section, &t);
        let summary = settings_section_summary(section, &t);
        let mark = section_shows_update_mark(section, update);
        let dot_label = t.get("settings.update.dot");

        let mut name_row = div().flex().flex_row().items_center().gap(px(5.6)).child(
            div()
                .text_size(theme::text_base())
                .font_weight(theme::weight_semibold())
                .text_color(theme::fg())
                .child(SharedString::from(name.clone())),
        );
        if mark {
            name_row = name_row.child(
                div()
                    .id("settings-update-dot")
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(theme::brand_mid_soft())
                    .aria_label(SharedString::from(dot_label))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(theme::brand()),
                    ),
            );
        }

        cards = cards.child(
            div()
                .id(SharedString::from(format!(
                    "settings-card-{}",
                    section.as_str()
                )))
                .group(format!("settings-card-{}", section.as_str()))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .w(px(card_width))
                .min_h(px(card_min_height))
                .pt(px(12.0))
                .pb(px(12.0))
                .pl(px(12.8))
                .pr(px(12.0))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::line())
                .rounded(theme::r_lg())
                .text_color(theme::fg())
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(theme::surface_1())
                        .border_color(theme::line_strong())
                })
                .aria_label(SharedString::from(name))
                .aria_description(SharedString::from(summary.clone()))
                .on_click(move |_event, window, cx| open(section, window, cx))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(38.0))
                        .h(px(38.0))
                        .rounded(theme::r_md())
                        .border_1()
                        .border_color(theme::line())
                        .bg(theme::surface_1())
                        .text_color(theme::brand())
                        .child(
                            svg()
                                .data(section_icon(section))
                                .size(px(20.0))
                                .text_color(theme::brand()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(name_row)
                        .child(
                            div()
                                .text_size(theme::text_xs())
                                .text_color(theme::fg_muted())
                                .child(SharedString::from(summary)),
                        ),
                )
                .child(
                    div().flex_none().child(
                        svg()
                            .data(ICON_CHEVRON)
                            .size(px(16.0))
                            .text_color(theme::fg_subtle())
                            .group_hover(format!("settings-card-{}", section.as_str()), |style| {
                                style.text_color(theme::fg())
                            }),
                    ),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .w_full()
        .child(heading(t.get("settings.heading")))
        .child(cards)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_ui_model::update::UpdateOffer;

    fn offer() -> UpdateOffer {
        UpdateOffer {
            version: "0.4.0".to_string(),
            notes: None,
        }
    }

    fn every_state() -> Vec<UpdateState> {
        vec![
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Current,
            UpdateState::Available { offer: offer() },
            UpdateState::Installing {
                offer: offer(),
                percent: Some(40),
            },
            UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: None,
            },
        ]
    }

    #[test]
    fn the_waiting_mark_sits_only_on_the_app_card_and_only_when_an_update_waits() {
        for state in every_state() {
            let waiting = matches!(state, UpdateState::Available { .. });
            for section in [
                SettingsSection::Library,
                SettingsSection::Window,
                SettingsSection::App,
            ] {
                assert_eq!(
                    section_shows_update_mark(section, &state),
                    waiting && section == SettingsSection::App,
                    "{section:?} in {state:?}"
                );
            }
        }
    }
}
