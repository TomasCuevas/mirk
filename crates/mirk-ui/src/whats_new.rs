//! The "What's new" modal shown once after an update (S1, S4, S6, S7).

use gpui::{div, prelude::*, px, rgba, svg, AnyElement, FocusHandle, SharedString};
use mirk_i18n::Translate;

use crate::actions::WindowAction;
use crate::state::AppState;
use crate::theme;

/// The dialog's width from the approved maximized board: 816 px, 50% wider than the original 544.
const MODAL_MAX_WIDTH: f32 = 816.0;
const COMPACT_MAX_WIDTH: f32 = 480.0;
const COMPACT_MAX_HEIGHT: f32 = 620.0;

const ICON_SPARKLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3ZM19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15ZM5.5 15l.7 1.8 1.8.7-1.8.7L5.5 20l-.7-1.8-1.8-.7 1.8-.7.7-1.8Z"/></svg>"##;
const ICON_CLOSE: &[u8] = include_bytes!("../assets/icons/close.svg");

/// The shell state and actions the "What's new" modal draws from for a frame.
pub struct WhatsNewView<'a> {
    pub state: &'a AppState,
    pub t: Translate,
    pub focus: &'a FocusHandle,
    pub dismiss: &'a WindowAction,
    pub viewport_height: f32,
    /// Viewport width, capping the chosen width when the window is too narrow.
    pub viewport_width: f32,
    /// Whether the window is actually maximized; restored wide windows stay compact (S8).
    pub maximized: bool,
}

/// The localized subtitle naming the current version, and the previous one when known.
pub fn subtitle_text(
    t: &Translate,
    previous: Option<&str>,
    current: &str,
    release_count: usize,
) -> String {
    match previous {
        None => t.with("whatsNew.subtitle.all", &[("current", current)]),
        Some(previous) if release_count > 1 => {
            let count = release_count.to_string();
            t.with(
                "whatsNew.subtitle.multi",
                &[
                    ("current", current),
                    ("previous", previous),
                    ("count", &count),
                ],
            )
        }
        Some(_) => t.with("whatsNew.subtitle.single", &[("current", current)]),
    }
}

/// The accessible name of one version section.
pub fn version_aria(t: &Translate, version: &str) -> String {
    t.with("whatsNew.versionLabel", &[("version", version)])
}

fn modal_max_width(viewport_width: f32, maximized: bool) -> f32 {
    let preferred = if maximized {
        MODAL_MAX_WIDTH
    } else {
        COMPACT_MAX_WIDTH
    };
    preferred.min((viewport_width - 48.0).max(240.0))
}

fn modal_max_height(viewport_height: f32, maximized: bool) -> f32 {
    let available = (viewport_height - 32.0).max(200.0);
    if maximized {
        available
    } else {
        available.min(COMPACT_MAX_HEIGHT)
    }
}

/// Renders the "What's new" modal over the shell, or `None` when no update is waiting.
pub fn whats_new_modal(view: WhatsNewView<'_>) -> Option<AnyElement> {
    let WhatsNewView {
        state,
        t,
        focus,
        dismiss,
        viewport_height,
        viewport_width,
        maximized,
    } = view;
    let pending = state.pending_whats_new.as_ref()?;
    let max_width = modal_max_width(viewport_width, maximized);
    let max_height = modal_max_height(viewport_height, maximized);
    let dismiss_backdrop = dismiss.clone();
    let dismiss_key = dismiss.clone();
    let dismiss_close = dismiss.clone();
    let dismiss_done = dismiss.clone();

    let title = t.get("whatsNew.title");
    let subtitle = subtitle_text(
        &t,
        pending.previous.as_deref(),
        &pending.current,
        pending.releases.len(),
    );
    let done_label = t.get("whatsNew.done");

    let header = div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .w_full()
        .flex_none()
        .px(px(22.0))
        .pt(px(22.0))
        .pb(px(16.0))
        .border_b_1()
        .border_color(theme::line())
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(38.0))
                .rounded(theme::r_full())
                .bg(theme::brand_mid_soft())
                .border_1()
                .border_color(theme::brand().alpha(0.24))
                .child(
                    svg()
                        .data(ICON_SPARKLE)
                        .flex_none()
                        .size(px(19.0))
                        .text_color(theme::brand()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(theme::weight_semibold())
                                .text_color(theme::fg_muted())
                                .child(SharedString::from(t.get("whatsNew.kicker").to_uppercase())),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .px(px(7.0))
                                .py(px(1.0))
                                .rounded(theme::r_full())
                                .bg(theme::brand_mid_soft())
                                .border_1()
                                .border_color(theme::brand().alpha(0.22))
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(theme::weight_semibold())
                                .text_color(theme::fg())
                                .child(SharedString::from(pending.current.clone())),
                        ),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(theme::weight_regular())
                        .text_size(theme::display())
                        .line_height(px(31.5))
                        .text_color(theme::fg())
                        .whitespace_normal()
                        .child(SharedString::from(title.clone())),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(theme::text_sm())
                        .line_height(px(18.85))
                        .text_color(theme::fg_muted())
                        .whitespace_normal()
                        .child(SharedString::from(subtitle)),
                ),
        )
        .child(
            div()
                .id("whats-new-close")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.0))
                .mt(px(-2.0))
                .rounded(theme::r_sm())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(t.get("whatsNew.close")))
                .on_click(move |_event, window, cx| {
                    cx.stop_propagation();
                    dismiss_close(window, cx);
                })
                .child(
                    svg()
                        .data(ICON_CLOSE)
                        .flex_none()
                        .size(px(16.0))
                        .text_color(theme::fg_muted()),
                ),
        );

    let mut body = div()
        .id("whats-new-body")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .px(px(22.0))
        .focusable()
        .aria_label(SharedString::from(t.get("whatsNew.listLabel")));

    for (index, release) in pending.releases.iter().enumerate() {
        let mut section = div()
            .id(SharedString::from(format!(
                "whats-new-release-{}",
                release.version
            )))
            .flex()
            .flex_col()
            .w_full()
            .pt(px(17.0))
            .pb(px(18.0))
            .aria_label(SharedString::from(version_aria(&t, release.version)));
        if index > 0 {
            section = section.border_t_1().border_color(theme::line());
        }

        let mut release_head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .mb(px(10.0))
            .child(version_pill(release.version))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get(release.date_key))),
            );
        if release.version == pending.current {
            release_head = release_head.child(
                div()
                    .ml_auto()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(10.0))
                    .font_weight(theme::weight_semibold())
                    .text_color(theme::fg_muted())
                    .child(
                        div()
                            .size(px(5.0))
                            .rounded(theme::r_full())
                            .bg(theme::brand()),
                    )
                    .child(SharedString::from(
                        t.get("whatsNew.currentVersion").to_uppercase(),
                    )),
            );
        }

        let mut changes = div().flex().flex_col().gap(px(8.0));
        for key in release.change_keys {
            changes = changes.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .w(px(14.0))
                            .justify_center()
                            .pt(px(7.0))
                            .child(
                                div()
                                    .size(px(5.0))
                                    .rounded(theme::r_full())
                                    .bg(theme::brand_mid()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(13.5))
                            .line_height(px(20.0))
                            .text_color(theme::fg())
                            .whitespace_normal()
                            .child(SharedString::from(t.get(key))),
                    ),
            );
        }
        section = section.child(release_head).child(changes);
        body = body.child(section);
    }

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .flex_none()
        .px(px(22.0))
        .pt(px(14.0))
        .pb(px(16.0))
        .border_t_1()
        .border_color(theme::line())
        .bg(rgba(0x0a07146b))
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("whatsNew.escHint"))),
        )
        .child(
            div()
                .id("whats-new-done")
                .flex()
                .items_center()
                .justify_center()
                .h(px(34.0))
                .px(px(18.0))
                .border_1()
                .border_color(theme::fg())
                .rounded(theme::r_md())
                .bg(theme::fg())
                .text_size(theme::text_sm())
                .font_weight(theme::weight_semibold())
                .text_color(theme::fg_on_loud())
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(theme::primary_hover())
                        .border_color(theme::primary_hover())
                })
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(done_label.clone()))
                .on_click(move |_event, window, cx| {
                    cx.stop_propagation();
                    dismiss_done(window, cx);
                })
                .child(SharedString::from(done_label)),
        );

    let dialog = div()
        .id("whats-new-dialog")
        .track_focus(focus)
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(max_width))
        .max_h(px(max_height))
        .overflow_hidden()
        .bg(theme::dialog_surface())
        .border_1()
        .border_color(theme::glass_border())
        .rounded(theme::r_xl())
        .shadow(theme::modal_shadow())
        .role(gpui::Role::Dialog)
        .aria_label(SharedString::from(title))
        .on_click(|_event, _window, cx| cx.stop_propagation())
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                dismiss_key(window, cx);
            }
        })
        .child(header)
        .child(body)
        .child(footer);

    Some(
        div()
            .id("whats-new-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_click(move |_event, window, cx| {
                cx.stop_propagation();
                dismiss_backdrop(window, cx);
            })
            .child(dialog)
            .into_any_element(),
    )
}

fn version_pill(version: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .h(px(22.0))
        .px(px(9.0))
        .rounded(theme::r_full())
        .bg(theme::brand_mid_soft())
        .border_1()
        .border_color(theme::brand().alpha(0.22))
        .text_size(theme::text_xs())
        .font_weight(theme::weight_semibold())
        .text_color(theme::fg())
        .child(SharedString::from(version.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_ui_model::whats_new::RELEASES;

    #[test]
    fn subtitle_names_the_version_and_the_update_it_came_from() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();

        assert_eq!(
            subtitle_text(&es, Some("0.6.1"), "0.7.0", 1),
            "Estás en la 0.7.0. Estos son los cambios de esta versión."
        );
        assert_eq!(
            subtitle_text(&es, Some("0.4.0"), "0.7.0", 4),
            "Estás en la 0.7.0. Estos son todos los cambios desde la 0.4.0 — 4 versiones nuevas."
        );
        assert_eq!(
            subtitle_text(&es, None, "0.7.0", 7),
            "Estos son todos los cambios que incorporó Mirk hasta la 0.7.0."
        );

        assert_eq!(
            subtitle_text(&en, Some("0.6.1"), "0.7.0", 1),
            "You're on 0.7.0. These are the changes in this version."
        );
        assert_eq!(
            subtitle_text(&en, Some("0.4.0"), "0.7.0", 4),
            "You're on 0.7.0. These are all the changes since 0.4.0 — 4 new versions."
        );
        assert_eq!(
            subtitle_text(&en, None, "0.7.0", 7),
            "These are all the changes Mirk has added up to 0.7.0."
        );
    }

    #[test]
    fn version_sections_carry_a_localized_accessible_name() {
        let es = mirk_i18n::Locale::Es.translate();
        let en = mirk_i18n::Locale::En.translate();
        assert_eq!(version_aria(&es, "0.7.0"), "Versión 0.7.0");
        assert_eq!(version_aria(&en, "0.7.0"), "Version 0.7.0");
    }

    #[test]
    fn the_dialog_height_stays_inside_the_viewport_margin() {
        assert_eq!(modal_max_width(634.0, false), 480.0);
        assert_eq!(modal_max_width(430.0, false), 382.0);
        assert_eq!(modal_max_width(1440.0, false), 480.0);
        assert_eq!(modal_max_width(1440.0, true), 816.0);
        assert_eq!(modal_max_width(700.0, true), 652.0);
        assert_eq!(modal_max_height(844.0, false), 620.0);
        assert_eq!(modal_max_height(844.0, true), 812.0);
        assert_eq!(modal_max_height(900.0, true), 868.0);
        assert_eq!(modal_max_height(300.0, false), 268.0);
        assert_eq!(modal_max_height(100.0, false), 200.0);
    }

    #[test]
    fn every_release_wording_is_plain_text_in_both_languages() {
        for locale in mirk_i18n::LOCALES {
            let t = locale.translate();
            for release in RELEASES {
                let keys =
                    std::iter::once(release.date_key).chain(release.change_keys.iter().copied());
                for key in keys {
                    let text = t.get(key);
                    assert!(!text.trim().is_empty(), "{key} must have words");
                    assert!(
                        !text.contains('<') && !text.contains('>'),
                        "{key} must be plain text, not markup: {text}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_modal_renders_the_approved_accessible_structure() {
        let source = include_str!("whats_new.rs");
        let code = source
            .split("#[cfg(test)]")
            .next()
            .expect("the implementation before the tests");
        for marker in [
            "Role::Dialog",
            ".track_focus(focus)",
            "key == \"escape\"",
            ".overflow_y_scroll()",
            ".focusable()",
            "whatsNew.listLabel",
            "whatsNew.versionLabel",
            "whatsNew.close",
            "whatsNew.done",
            "whatsNew.escHint",
            "whatsNew.kicker",
            "whatsNew.title",
            "whatsNew.currentVersion",
            ".max_h(px(max_height))",
            "dismiss_backdrop(window, cx)",
            "dismiss_key(window, cx)",
            "dismiss_close(window, cx)",
            "dismiss_done(window, cx)",
        ] {
            assert!(
                code.contains(marker),
                "the modal must keep its approved structure: missing {marker}"
            );
        }
    }
}
