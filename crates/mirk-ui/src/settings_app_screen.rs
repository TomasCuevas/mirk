//! Ajustes → Aplicación in the merged V2 Ajustes screen (S9, S11; boards 08–09 and states 06–07).
//!
//! Hairline rows, no nested cards: Idioma is a segmented English/Español control that persists
//! through the shell and re-words the tray; Versión states `Mirk <version> · al día.` (or the update
//! state machine's own line) beside the one update action that matches the state; Novedades de Mirk
//! reopens the update modal with every release up to the running version. An install in progress
//! draws its thin inline bar, a failed one is painted in the danger tone, and a waiting update keeps
//! a discreet dot.

use gpui::{div, prelude::*, px, relative, AnyElement, SharedString};
use mirk_i18n::{Locale, Translate, LOCALES};
use mirk_ui_model::update::{
    is_update_waiting, update_action, update_line, UpdateActionKind, UpdateState,
};

use crate::actions::{ValueAction, WindowAction};
use crate::theme;

/// What the Aplicación section's controls do in the shell.
pub struct SettingsAppActions {
    /// Chooses the interface language, storing it through the shell.
    pub set_locale: ValueAction<Locale>,
    /// Starts the signed update check the state machine offers from rest.
    pub check_update: WindowAction,
    /// Starts the verified install and relaunch the state machine offers when a version waits.
    pub install_update: WindowAction,
    /// Reopens the "Novedades de Mirk" modal with every release up to the running version.
    pub show_whats_new: WindowAction,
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

/// Whether the update line is the one good answer ("Mirk is up to date").
pub fn update_line_is_current(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Current)
}

/// The Versión row's detail: `Mirk 0.2.1 · al día.` when current, or the state machine's own line.
pub fn version_status_line(version: Option<&str>, update: &UpdateState, t: &Translate) -> String {
    match update {
        UpdateState::Current => match version.filter(|value| !value.trim().is_empty()) {
            Some(version) => t.with("settings.app.versionCurrent", &[("version", version)]),
            None => t.get("settings.update.current"),
        },
        other => update_line(other, t),
    }
}

/// The download bar's share while an install is running: `Some(percent)` while installing.
pub fn update_bar(state: &UpdateState) -> Option<Option<u32>> {
    match state {
        UpdateState::Installing { percent, .. } => Some(*percent),
        _ => None,
    }
}

/// Whether the update detail is a failure, painted in the danger tone.
fn update_is_failed(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Failed { .. })
}

/// Renders the Aplicación section's two rows.
pub fn render_rows(
    locale: Locale,
    version: Option<&str>,
    update: &UpdateState,
    t: &Translate,
    actions: &SettingsAppActions,
) -> AnyElement {
    let mut rows = div().flex().flex_col().w_full();

    // ---- Idioma: two options are not a dropdown; both are on screen and the chosen half is filled ----
    let mut segment = div()
        .id("settings-language")
        .flex()
        .flex_row()
        .gap(px(2.0))
        .p(px(2.0))
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_sm())
        .bg(theme::surface())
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
                .px(px(12.0))
                .py(px(6.0))
                .rounded(theme::r_xs())
                .text_size(theme::text_sm())
                .text_color(if active {
                    theme::fg()
                } else {
                    theme::fg_muted()
                })
                .font_weight(if active {
                    theme::weight_medium()
                } else {
                    theme::weight_regular()
                })
                .when(active, |button| button.bg(theme::brand_mid_soft()))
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
    rows = rows.child(
        pref_row(true)
            .child(
                div().flex().flex_col().flex_1().min_w(px(0.0)).child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(19.0))
                        .font_weight(theme::weight_medium())
                        .text_color(theme::fg())
                        .child(SharedString::from(t.get("settings.language.heading"))),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(segment),
            ),
    );

    // ---- Versión: the build plus the update state, with the one matching action on the right ----
    let status = version_status_line(version, update, t);
    let status_color = if update_is_failed(update) {
        theme::danger()
    } else if update_line_is_current(update) {
        theme::success()
    } else {
        theme::fg_muted()
    };
    let mut meta = div().flex().flex_col().flex_1().min_w(px(0.0));
    let mut label_row = div().flex().flex_row().items_center().gap(px(6.0)).child(
        div()
            .text_size(theme::text_sm())
            .line_height(px(19.0))
            .font_weight(theme::weight_medium())
            .text_color(theme::fg())
            .child(SharedString::from(t.get("settings.app.versionLabel"))),
    );
    if is_update_waiting(update) {
        label_row = label_row.child(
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
                .aria_label(SharedString::from(t.get("settings.update.dot")))
                .child(
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(theme::brand()),
                ),
        );
    }
    meta = meta.child(label_row).child(
        div()
            .mt(px(2.0))
            .text_size(theme::text_sm())
            .line_height(px(19.0))
            .text_color(status_color)
            .whitespace_normal()
            .child(SharedString::from(status)),
    );
    if let Some(percent) = update_bar(update) {
        let bar = div()
            .w_full()
            .max_w(px(240.0))
            .h(px(2.0))
            .mt(px(8.0))
            .rounded(px(2.0))
            .bg(theme::surface_3())
            .overflow_hidden();
        let fill = match percent {
            Some(percent) => div()
                .h_full()
                .w(relative((percent.min(100) as f32) / 100.0))
                .rounded(px(2.0))
                .bg(theme::brand_mid()),
            None => div()
                .h_full()
                .w(relative(0.34))
                .rounded(px(2.0))
                .bg(theme::brand_mid()),
        };
        meta = meta.child(bar.child(fill));
    }

    let action = update_action(update, t);
    let control_label = update_control_label(update, t);
    let mut control = div()
        .id("settings-update-action")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .py(px(8.0))
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_sm())
        .bg(theme::surface())
        .text_size(theme::text_sm())
        .text_color(theme::fg());
    control = match action {
        Some(action) => {
            let handler = match action.kind {
                UpdateActionKind::Check => actions.check_update.clone(),
                UpdateActionKind::Install => actions.install_update.clone(),
            };
            control
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()))
                .on_click(move |_event, window, cx| handler(window, cx))
        }
        None => control.text_color(theme::fg_subtle()).cursor_default(),
    };
    control = control
        .aria_label(SharedString::from(control_label.clone()))
        .child(SharedString::from(control_label));

    rows = rows.child(
        pref_row(true).child(meta).child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .child(control),
        ),
    );

    // ---- Novedades: reopen the update notes whenever the reader wants ----
    let news_handler = actions.show_whats_new.clone();
    let news_control = div()
        .id("settings-whats-new")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .py(px(8.0))
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_sm())
        .bg(theme::surface())
        .text_size(theme::text_sm())
        .text_color(theme::fg())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()))
        .role(gpui::Role::Button)
        .aria_label(SharedString::from(t.get("settings.app.whatsNewAction")))
        .on_click(move |_event, window, cx| news_handler(window, cx))
        .child(SharedString::from(t.get("settings.app.whatsNewAction")));
    let news_meta = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .child(
            div()
                .text_size(theme::text_sm())
                .line_height(px(19.0))
                .font_weight(theme::weight_medium())
                .text_color(theme::fg())
                .child(SharedString::from(t.get("whatsNew.title"))),
        )
        .child(
            div()
                .mt(px(2.0))
                .text_size(theme::text_sm())
                .line_height(px(19.0))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(t.get("settings.app.whatsNewDetail"))),
        );
    rows = rows.child(
        pref_row(false)
            .child(news_meta)
            .child(div().flex().flex_none().items_center().child(news_control)),
    );

    rows.into_any_element()
}

/// One hairline preference row: 20 px vertical padding, divider under every row but the last.
fn pref_row(divider: bool) -> gpui::Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .w_full()
        .py(px(20.0));
    if divider {
        row = row.border_b_1().border_color(theme::line());
    }
    row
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
    fn the_version_row_says_the_version_and_up_to_date_or_the_state_line() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(
            version_status_line(Some("0.2.1"), &UpdateState::Current, &es),
            "Mirk 0.2.1 · al día."
        );
        assert_eq!(
            version_status_line(Some("0.2.1"), &UpdateState::Current, &en),
            "Mirk 0.2.1 · up to date."
        );
        assert_eq!(
            version_status_line(None, &UpdateState::Current, &en),
            en.get("settings.update.current")
        );
        let checking = UpdateState::Checking;
        assert_eq!(
            version_status_line(Some("0.2.1"), &checking, &en),
            update_line(&checking, &en)
        );
        let available = UpdateState::Available { offer: offer() };
        assert_eq!(
            version_status_line(Some("0.2.1"), &available, &es),
            update_line(&available, &es)
        );
    }

    #[test]
    fn the_whats_new_row_uses_the_plain_reopen_copy() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(es.get("whatsNew.title"), "Novedades de Mirk");
        assert_eq!(en.get("whatsNew.title"), "What's new in Mirk");
        assert_eq!(
            es.get("settings.app.whatsNewDetail"),
            "Volvé a ver los cambios de las últimas versiones."
        );
        assert_eq!(
            en.get("settings.app.whatsNewDetail"),
            "See the changes from recent versions again."
        );
        assert_eq!(es.get("settings.app.whatsNewAction"), "Ver novedades");
        assert_eq!(en.get("settings.app.whatsNewAction"), "See what's new");
    }

    #[test]
    fn the_inline_update_bar_exists_only_while_installing() {
        assert_eq!(update_bar(&UpdateState::Idle), None);
        assert_eq!(update_bar(&UpdateState::Checking), None);
        assert_eq!(update_bar(&UpdateState::Current), None);
        assert_eq!(update_bar(&UpdateState::Available { offer: offer() }), None);
        assert_eq!(
            update_bar(&UpdateState::Installing {
                offer: offer(),
                percent: Some(38),
            }),
            Some(Some(38))
        );
        assert_eq!(
            update_bar(&UpdateState::Installing {
                offer: offer(),
                percent: None,
            }),
            Some(None)
        );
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
