//! The one merged V2 Ajustes screen (S9, S11; boards 08–09 and states 03–08).
//!
//! There is no index and no sub-screen: windowed (634) stacks the heading, the compact hero and the
//! Biblioteca and Aplicación sections in one column with the footer colophon; maximized centers a
//! bounded two-column plate with the mast (title, lede, loud add-folder action, large illustration
//! and note) on the left and both sections on the right. The removal confirmation is the scoped glass
//! dialog over the whole window.

use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement, SharedString};
use mirk_i18n::{Locale, Translate};
use mirk_library_model::library::LibraryEntry;
use mirk_ui_model::screens::{FolderRemoval, WatchedFolder};
use mirk_ui_model::update::UpdateState;
use mirk_ui_model::window::WindowLayout;

use crate::settings_app_screen::{self, SettingsAppActions};
use crate::settings_library_screen::{
    self, add_folder_button, removal_dialog_parts, FolderHealth, SettingsLibraryActions,
    SettingsLibraryState,
};
use crate::theme;

const HERO_COMPACT: &[u8] = include_bytes!("../assets/illustrations/settings-hero-compact.svg");
const HERO_LARGE: &[u8] = include_bytes!("../assets/illustrations/settings-hero.svg");
const ICON_FOLDER_REMOVE: &[u8] = include_bytes!("../assets/illustrations/folder-remove.svg");
const ICON_COLOPHON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 26" width="20" height="26" fill="none" stroke-linecap="round" stroke-linejoin="round"><path d="M3 2H13L18 7V24H3ZM13 2V7H18M6 16H15M6 20H12" stroke="#a79fbb" stroke-width="1.4"/><path d="M6 2V12L8.3 10.2 10.6 12V2Z" fill="#c47aa838" stroke="#c47aa8" stroke-width="1.2"/></svg>"##;

/// Whether the maximized two-column plate is used instead of the windowed single column.
pub fn is_plate(layout: WindowLayout) -> bool {
    layout == WindowLayout::Auto
}

/// The shell state and actions the merged Ajustes screen draws from for a frame.
pub struct SettingsScreenView<'a> {
    pub library: &'a SettingsLibraryState,
    pub folders: Option<&'a [WatchedFolder]>,
    pub folders_error: Option<&'a str>,
    pub folder_health: &'a HashMap<i64, FolderHealth>,
    pub entries: &'a [LibraryEntry],
    pub locale: Locale,
    pub version: Option<&'a str>,
    pub update: &'a UpdateState,
    pub layout: WindowLayout,
    pub t: Translate,
    pub library_actions: &'a SettingsLibraryActions,
    pub app_actions: &'a SettingsAppActions,
}

/// Renders the merged Ajustes screen.
pub fn render(view: SettingsScreenView<'_>) -> AnyElement {
    let SettingsScreenView {
        library,
        folders,
        folders_error,
        folder_health,
        entries,
        locale,
        version,
        update,
        layout,
        t,
        library_actions,
        app_actions,
    } = view;
    let plate = is_plate(layout);
    let count = folders
        .filter(|_| folders_error.is_none())
        .map(|list| settings_library_screen::folders_count_line(list.len(), entries.len(), &t));

    let library_section = div()
        .flex()
        .flex_col()
        .w_full()
        .child(section_head(t.get("settings.library.title"), count, plate))
        .child(settings_library_screen::render_rows(
            settings_library_screen::LibraryRowsView {
                state: library,
                folders,
                folders_error,
                folder_health,
                entries,
                maximized: plate,
                t,
                actions: library_actions,
            },
        ));

    let app_section = div()
        .flex()
        .flex_col()
        .w_full()
        .mt(px(if plate { 40.0 } else { 24.0 }))
        .child(section_head(t.get("settings.app.title"), None, plate))
        .child(settings_app_screen::render_rows(
            locale,
            version,
            update,
            &t,
            app_actions,
        ));

    if plate {
        let mast = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(384.0))
            .min_w(px(0.0))
            .child(heading(t.get("settings.heading")))
            .child(
                div()
                    .mt(px(10.0))
                    .text_size(theme::text_base())
                    .line_height(px(21.7))
                    .text_color(theme::fg_muted())
                    .whitespace_normal()
                    .max_w(px(280.0))
                    .child(SharedString::from(t.get("settings.intro"))),
            )
            .child(add_folder_button(
                &t,
                library_actions.choose_folder.clone(),
                Some(22.0),
                true,
            ))
            .child(
                div()
                    .mt(px(28.0))
                    .w_full()
                    .max_w(px(340.0))
                    .self_center()
                    .child(
                        theme::illustration(HERO_LARGE)
                            .w(px(340.0))
                            .h(px(208.25))
                            .object_fit(gpui::ObjectFit::Contain),
                    ),
            )
            .child(
                div()
                    .mt(px(20.0))
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(theme::line())
                    .text_size(theme::text_sm())
                    .line_height(px(19.5))
                    .text_color(theme::fg_muted())
                    .whitespace_normal()
                    .max_w(px(330.0))
                    .child(SharedString::from(t.get("settings.colophon"))),
            );

        return div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .pt(px(56.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .w_full()
                    .max_w(px(1072.0))
                    .gap(px(64.0))
                    .child(mast)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .border_l_1()
                            .border_color(theme::line_strong())
                            .pl(px(63.0))
                            .child(library_section)
                            .child(app_section),
                    ),
            )
            .into_any_element();
    }

    div()
        .flex()
        .flex_col()
        .w_full()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .w_full()
                .pt(px(8.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::line())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(heading(t.get("settings.heading")))
                        .child(
                            div()
                                .mt(px(6.0))
                                .text_size(theme::text_sm())
                                .line_height(px(19.5))
                                .text_color(theme::fg_muted())
                                .whitespace_normal()
                                .max_w(px(330.0))
                                .child(SharedString::from(t.get("settings.intro"))),
                        ),
                )
                .child(
                    theme::illustration(HERO_COMPACT)
                        .flex_none()
                        .w(px(104.0))
                        .h(px(84.0))
                        .object_fit(gpui::ObjectFit::Contain),
                ),
        )
        .child(div().mt(px(24.0)).w_full().child(library_section))
        .child(app_section)
        .child(colophon(&t))
        .into_any_element()
}

fn heading(text: String) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(text))
}

/// The small uppercase section label, its hairline rule and, when asked, its count.
fn section_head(title: String, meta: Option<String>, plate: bool) -> impl IntoElement {
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .mb(px(if plate { 8.0 } else { 12.0 }))
        .child(
            div()
                .flex_none()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(title.to_uppercase())),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme::line()));
    if let Some(meta) = meta {
        head = head.child(
            div()
                .flex_none()
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(meta)),
        );
    }
    head
}

/// The windowed footer colophon (board 08).
fn colophon(t: &Translate) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .w_full()
        .mt(px(24.0))
        .pt(px(16.0))
        .border_t_1()
        .border_color(theme::line())
        .child(
            theme::illustration(ICON_COLOPHON)
                .flex_none()
                .w(px(20.0))
                .h(px(26.0))
                .object_fit(gpui::ObjectFit::Contain),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .max_w(px(360.0))
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(t.get("settings.colophon"))),
        )
}

/// The scoped removal confirmation dialog over the dimmed window, or `None` when nothing waits.
pub fn removal_modal(
    state: &SettingsLibraryState,
    t: Translate,
    actions: &SettingsLibraryActions,
) -> Option<AnyElement> {
    let removal: &FolderRemoval = state.removal.as_ref()?;
    let parts = removal_dialog_parts(removal, &t);
    let focus = state.modal_focus.clone();
    let cancel = actions.cancel_removal.clone();
    let cancel_backdrop = cancel.clone();
    let cancel_key = cancel.clone();
    let cancel_for_click = cancel;
    let confirm = actions.confirm_removal.clone();

    let cancel_label = t.get("settings.folders.removalCancel");
    let confirm_label = t.get("settings.folders.removalConfirm");

    Some(
        div()
            .id("settings-removal-backdrop")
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
                cancel_backdrop(window, cx);
            })
            .child(
                div()
                    .id("settings-removal-dialog")
                    .track_focus(&focus)
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(px(396.0))
                    .p(px(22.0))
                    .pb(px(18.0))
                    .bg(theme::dialog_surface())
                    .border_1()
                    .border_color(theme::glass_border())
                    .rounded(theme::r_lg())
                    .shadow(theme::modal_shadow())
                    .on_click(|_event, _window, cx| cx.stop_propagation())
                    // Safe default: Escape and Enter both choose Cancelar; confirming takes a click.
                    .on_key_down(move |event, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "escape" || key == "enter" {
                            cx.stop_propagation();
                            cancel_key(window, cx);
                        }
                    })
                    .child(
                        theme::illustration(ICON_FOLDER_REMOVE)
                            .flex_none()
                            .w(px(52.0))
                            .h(px(46.0))
                            .mb(px(14.0))
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .font_family(theme::FONT_DISPLAY)
                            .font_weight(theme::weight_regular())
                            .text_size(px(24.0))
                            .line_height(px(28.3))
                            .text_color(theme::fg())
                            .whitespace_normal()
                            .child(SharedString::from(parts.title)),
                    )
                    .child(
                        div()
                            .mt(px(8.0))
                            .text_size(theme::text_sm())
                            .line_height(px(20.15))
                            .text_color(theme::fg_muted())
                            .whitespace_normal()
                            .child(SharedString::from(parts.body)),
                    )
                    .child(
                        div()
                            .mt(px(8.0))
                            .text_size(theme::text_sm())
                            .line_height(px(20.15))
                            .text_color(theme::fg_muted())
                            .whitespace_normal()
                            .child(SharedString::from(parts.hint)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .mt(px(20.0))
                            .child(
                                div()
                                    .id("settings-removal-cancel")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .border_1()
                                    .border_color(theme::line_focus())
                                    .rounded(theme::r_sm())
                                    .bg(theme::surface())
                                    .text_size(theme::text_sm())
                                    .font_weight(theme::weight_medium())
                                    .text_color(theme::fg())
                                    .cursor_pointer()
                                    .hover(|style| style.bg(theme::surface_2()))
                                    .aria_label(SharedString::from(cancel_label.clone()))
                                    .on_click(move |_event, window, cx| {
                                        cancel_for_click(window, cx)
                                    })
                                    .child(SharedString::from(cancel_label)),
                            )
                            .child(
                                div()
                                    .id("settings-removal-confirm")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(theme::r_sm())
                                    .bg(theme::danger())
                                    .text_size(theme::text_sm())
                                    .font_weight(theme::weight_semibold())
                                    .text_color(theme::fg_on_loud())
                                    .cursor_pointer()
                                    .hover(|style| style.opacity(0.92))
                                    .aria_label(SharedString::from(confirm_label.clone()))
                                    .on_click(move |_event, window, cx| confirm(window, cx))
                                    .child(SharedString::from(confirm_label)),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    #[test]
    fn the_plate_is_used_only_in_the_maximized_window() {
        assert!(is_plate(WindowLayout::Auto));
        assert!(!is_plate(WindowLayout::Columns3));
    }

    #[test]
    fn the_merged_screen_copy_matches_the_boards_in_both_languages() {
        let es = Locale::Es.translate();
        let en = Locale::En.translate();
        assert_eq!(es.get("settings.heading"), "Ajustes");
        assert_eq!(
            es.get("settings.intro"),
            "Elegí dónde buscar tus PDF y en qué idioma usar Mirk."
        );
        assert_eq!(
            es.get("settings.library.pdfStay"),
            "Los PDF se quedan en su carpeta."
        );
        assert_eq!(
            es.get("settings.colophon"),
            "Mirk guarda las portadas y tu progreso de lectura por separado, sin modificar los PDF originales."
        );
        assert_eq!(
            es.with("settings.app.versionCurrent", &[("version", "0.2.1")]),
            "Mirk 0.2.1 · al día."
        );
        assert_eq!(es.get("settings.library.title"), "Biblioteca");
        assert_eq!(es.get("settings.app.title"), "Aplicación");
        assert_eq!(es.get("settings.crumb"), "Configuración");

        assert_eq!(en.get("settings.heading"), "Settings");
        assert_eq!(en.get("settings.library.title"), "Library");
        assert_eq!(en.get("settings.app.title"), "Application");
        assert_eq!(
            en.get("settings.colophon"),
            "Mirk stores covers and your reading progress separately, without changing the original PDFs."
        );
        assert_ne!(en.get("settings.intro"), es.get("settings.intro"));
    }
}
