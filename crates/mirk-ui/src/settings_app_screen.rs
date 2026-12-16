//! Ajustes → Aplicación (`SettingsAppScreen.svelte`).
//!
//! One card, three rows: the setting on the left, what it is worth on the right, in the order a reader
//! reads them. Idioma is a segmented control because it is a choice between two things; Versión is a
//! value; Actualizaciones is a state AND the one action that matches it. Nothing else is on the card.
//!
//! The update check's state is the shell's, not this screen's: the shell owns the check, and the mark
//! on the Ajustes index reads the same value. The control is the one action the state machine names:
//! a check from rest, an install when a version waits, and a visibly inert label while either is
//! already running (T12B).

use gpui::{div, prelude::*, px, AnyElement, SharedString};
use mirk_i18n::{Locale, Translate, LOCALES};
use mirk_ui_model::screens::{settings_section_title, SettingsSection};
use mirk_ui_model::update::{update_action, update_line, UpdateActionKind, UpdateState};

use crate::actions::ValueAction;
use crate::library_screen::WindowAction;
use crate::settings_screen::{back_button, heading};
use crate::theme;

/// What the Aplicación screen's controls do in the shell.
pub struct SettingsAppActions {
    /// Returns to the Ajustes index.
    pub back: WindowAction,
    /// Chooses the interface language, storing it through the shell.
    pub set_locale: ValueAction<Locale>,
    /// Starts the signed update check the state machine offers from rest.
    pub check_update: WindowAction,
    /// Starts the verified install and relaunch the state machine offers when a version waits.
    pub install_update: WindowAction,
}

/// The words the one update control shows: the state machine's own action label, or the label of the
/// action already under way when a check or an install is running.
pub fn update_control_label(state: &UpdateState, t: &Translate) -> String {
    match update_action(state, t) {
        Some(action) => action.label,
        None => match state {
            UpdateState::Installing { .. } => t.get("settings.update.install"),
            _ => t.get("settings.update.check"),
        },
    }
}

/// Whether the update line is the one good answer ("Mirk is up to date"), which the board paints green.
pub fn update_line_is_current(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Current)
}

/// Renders Ajustes → Aplicación: the way back, the heading and the three-row card.
pub fn render(
    locale: Locale,
    version: Option<&str>,
    update: &UpdateState,
    t: Translate,
    actions: &SettingsAppActions,
) -> AnyElement {
    let back = actions.back.clone();
    let mut rows = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(46.0 * 16.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
        .bg(theme::surface())
        .overflow_hidden();

    // ---- Idioma: two options are not a dropdown; both are on screen and the chosen half is filled ----
    let mut segment = div()
        .id("settings-language")
        .flex()
        .flex_row()
        .gap(px(2.0))
        .p(px(2.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_full())
        .bg(theme::surface_1())
        .aria_label(SharedString::from(t.get("settings.language.heading")));
    for option in LOCALES {
        let active = locale == option;
        let choose = actions.set_locale.clone();
        let label = t.get(&format!("language.{}", option.as_str()));
        segment = segment.child(
            div()
                .id(SharedString::from(format!(
                    "settings-language-{}",
                    option.as_str()
                )))
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(26.0))
                .px(px(11.0))
                .rounded(theme::r_full())
                .text_size(theme::text_xs())
                .text_color(if active {
                    theme::fg_on_loud()
                } else {
                    theme::fg_muted()
                })
                .font_weight(if active {
                    theme::weight_semibold()
                } else {
                    theme::weight_regular()
                })
                .when(active, |button| button.bg(theme::fg()))
                .when(!active, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.text_color(theme::fg()))
                })
                .aria_label(SharedString::from(label.clone()))
                .aria_selected(active)
                .on_click(move |_event, window, cx| choose(option, window, cx))
                .child(SharedString::from(label)),
        );
    }
    rows = rows.child(row(
        t.get("settings.language.heading"),
        segment.into_any_element(),
        true,
    ));

    // ---- Versión: a value, drawn only once the shell knows which build is running ----
    if let Some(version) = version.filter(|value| !value.trim().is_empty()) {
        rows = rows.child(row(
            t.get("settings.app.versionLabel"),
            value_line(version.to_string(), false).into_any_element(),
            false,
        ));
    }

    // ---- Actualizaciones: the state on the left of the action that matches it ----
    let line = update_line(update, &t);
    let action = update_action(update, &t);
    let control_label = update_control_label(update, &t);
    let mut control = div()
        .id("settings-update-action")
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(28.0))
        .px(px(11.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_sm())
        .bg(theme::surface_1())
        .text_size(theme::text_xs());
    control = match action {
        Some(action) => {
            let handler = match action.kind {
                UpdateActionKind::Check => actions.check_update.clone(),
                UpdateActionKind::Install => actions.install_update.clone(),
            };
            control
                .text_color(theme::fg())
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(theme::surface_2())
                        .border_color(theme::line_strong())
                })
                .on_click(move |_event, window, cx| handler(window, cx))
        }
        None => control.text_color(theme::fg_subtle()).cursor_default(),
    };
    control = control
        .aria_label(SharedString::from(control_label.clone()))
        .child(SharedString::from(control_label));
    let update_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(value_line(line, update_line_is_current(update)))
        .child(control);
    rows = rows.child(row(
        t.get("settings.update.heading"),
        update_row.into_any_element(),
        false,
    ));

    div()
        .flex()
        .flex_col()
        .w_full()
        .child(
            div()
                .mb(px(8.0))
                .self_start()
                .child(back_button(&t, move |window, cx| back(window, cx))),
        )
        .child(
            div()
                .mb(px(14.0))
                .child(heading(settings_section_title(SettingsSection::App, &t))),
        )
        .child(rows)
        .into_any_element()
}

/// One row of the card: the setting on the left, what it is worth on the right, with the divider
/// between rows and never above the first one.
fn row(what: String, value: AnyElement, first: bool) -> impl IntoElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(13.0))
        .py(px(11.0));
    if !first {
        row = row.border_t_1().border_color(theme::line());
    }
    row.child(
        div()
            .text_size(theme::text_sm())
            .text_color(theme::fg())
            .child(SharedString::from(what)),
    )
    .child(value)
}

/// A value is read, not chosen, so it is the muted voice of the pair; "up to date" is the one good
/// answer and gets the success colour.
fn value_line(text: String, ok: bool) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .text_color(if ok {
            theme::success()
        } else {
            theme::fg_muted()
        })
        .child(SharedString::from(text))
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
                percent: Some(42),
            },
            UpdateState::Installing {
                offer: offer(),
                percent: None,
            },
            UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: None,
            },
        ]
    }

    #[test]
    fn the_control_names_the_action_matching_the_state_or_the_one_under_way() {
        let english = Locale::En.translate();
        let spanish = Locale::Es.translate();
        for state in every_state() {
            let label = update_control_label(&state, &english);
            let installing = matches!(
                state,
                UpdateState::Available { .. } | UpdateState::Installing { .. }
            );
            assert_eq!(
                label,
                if installing {
                    "Update and restart"
                } else {
                    "Check for updates"
                },
                "{state:?}"
            );
            assert_eq!(
                update_control_label(&state, &spanish),
                if installing {
                    "Actualizar y reiniciar"
                } else {
                    "Buscar actualizaciones"
                },
                "{state:?}"
            );
        }
    }

    #[test]
    fn only_the_up_to_date_state_is_painted_as_the_good_answer() {
        for state in every_state() {
            assert_eq!(
                update_line_is_current(&state),
                matches!(state, UpdateState::Current),
                "{state:?}"
            );
        }
    }
}
