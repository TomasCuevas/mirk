//! Ajustes → Biblioteca in the merged V2 Ajustes screen (S9, S11; boards 08–09 and states 03–05/08).
//!
//! The section lists the watched folders as hairline rows with the illustrated folder, its display
//! name, the full path, the document count and the always-on "incluye subcarpetas" fact. Adding a
//! folder opens the native picker and scans in the background through [`crate::folder_scan`], drawing
//! an inline scanning row with no live counts. Missing and unreadable folders stay inline with their
//! recovery actions, and removal confirms through the scoped glass dialog before calling the store.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::time::Duration;

use gpui::{div, prelude::*, px, relative, svg, AnyElement, App, FocusHandle, SharedString};
use mirk_i18n::Translate;
use mirk_library_model::library::LibraryEntry;
use mirk_ui_model::screens::{
    covering_folder, describe_covered_folder, describe_watched_folders, path_segments,
    FolderRemoval, WatchedFolder,
};

use crate::actions::{StrAction, ValueAction, WindowAction};
use crate::theme;

const ICON_FOLDER_READING: &[u8] = include_bytes!("../assets/illustrations/folder-reading.svg");
const ICON_FOLDER_PLAIN: &[u8] = include_bytes!("../assets/illustrations/folder-plain.svg");
const ICON_PLUS: &[u8] = include_bytes!("../assets/icons/plus.svg");
const ICON_WARNING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10.5 4.5Q12 1.8 13.5 4.5L22 19Q23 21 20.5 21H3.5Q1 21 2 19Z"/><path d="M12 9v5" stroke-width="2"/><circle cx="12" cy="17.3" r="1.15" fill="currentColor" stroke="none"/></svg>"#;
const ICON_ERROR: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.6"/><path d="M12 7.2v6.1" stroke-width="2"/><circle cx="12" cy="16.8" r="1.25" fill="currentColor" stroke="none"/></svg>"#;
const ICON_CHECK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.6"/><path d="m7.5 12 3 3.25 6.4-6.65" stroke-width="2"/></svg>"#;

/// The filesystem health of a watched folder at load time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FolderHealth {
    Ready,
    Missing,
    Permission,
}

/// Maps a directory probe's error kind to the inline state the row draws.
pub fn health_from_io(kind: Option<ErrorKind>) -> FolderHealth {
    match kind {
        None => FolderHealth::Ready,
        Some(ErrorKind::NotFound | ErrorKind::NotADirectory) => FolderHealth::Missing,
        Some(_) => FolderHealth::Permission,
    }
}

/// Probes one watched folder for its inline state without changing anything.
pub fn probe_folder_health(path: &str) -> FolderHealth {
    match std::fs::read_dir(path) {
        Ok(directory) => {
            drop(directory);
            FolderHealth::Ready
        }
        Err(error) => health_from_io(Some(error.kind())),
    }
}

/// The last path component, the display name every folder row carries.
pub fn folder_display_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', '\\']).find(|part| !part.is_empty());
    match last {
        Some(part) => part.to_string(),
        None if path.is_empty() => String::new(),
        None => "/".to_string(),
    }
}

/// How many library documents live under one watched folder, by whole path components.
pub fn folder_document_count(entries: &[LibraryEntry], folder_path: &str) -> usize {
    let folder = path_segments(folder_path);
    entries
        .iter()
        .filter(|entry| {
            if folder.is_empty() {
                return !entry.path.trim().is_empty();
            }
            let document = path_segments(&entry.path);
            document.len() >= folder.len()
                && folder
                    .iter()
                    .zip(&document)
                    .all(|(watched, part)| watched == part)
        })
        .count()
}

/// The section header count: `2 carpetas · 26 PDF`.
pub fn folders_count_line(folders: usize, documents: usize, t: &Translate) -> String {
    let key = if folders == 1 {
        "settings.folders.countOne"
    } else {
        "settings.folders.count"
    };
    t.with(
        key,
        &[
            ("folders", &folders.to_string()),
            ("documents", &documents.to_string()),
        ],
    )
}

/// A failed scan attempt for a folder that was not recorded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScanErrorRow {
    pub path: String,
    pub reason_code: String,
}

/// The inline sentence a failed scan attempt states.
pub fn scan_error_message(row: &ScanErrorRow, t: &Translate) -> String {
    if matches!(
        row.reason_code.as_str(),
        "folder-permission" | "folder-unreadable"
    ) {
        permission_message(t)
    } else {
        t.error_sentence(Some(&row.reason_code))
    }
}

/// Whether a failed scan earned the permission sentence and its error mark.
pub fn scan_error_is_permission(row: &ScanErrorRow) -> bool {
    matches!(
        row.reason_code.as_str(),
        "folder-permission" | "folder-unreadable"
    )
}

/// The inline notice left under Biblioteca after an action.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LibraryNotice {
    Refused(String),
    Added { name: String, count: usize },
    NoPdfs { name: String },
}

/// How long the success notice stays before the shell auto-dismisses it.
pub const ADDED_NOTICE_DURATION: Duration = Duration::from_secs(4);

/// Whether a notice is the success notice that auto-dismisses; refusals and zero-PDF notices stay.
pub fn notice_auto_dismisses(notice: &LibraryNotice) -> bool {
    matches!(notice, LibraryNotice::Added { .. })
}

/// Clears `notice` only when it is still exactly the success notice a timer was scheduled for.
///
/// A refusal, error, newer scan notice or already-cleared notice is left untouched.
pub fn dismiss_added_notice(notice: &mut Option<LibraryNotice>, shown: &LibraryNotice) -> bool {
    if notice_auto_dismisses(shown) && notice.as_ref() == Some(shown) {
        *notice = None;
        true
    } else {
        false
    }
}

/// The notice a scan completion earns: an added folder or the zero-PDF refusal.
pub fn scan_finished_notice(path: &str, discovered: usize) -> LibraryNotice {
    let name = folder_display_name(path);
    if discovered > 0 {
        LibraryNotice::Added {
            name,
            count: discovered,
        }
    } else {
        LibraryNotice::NoPdfs { name }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoticeTone {
    Ok,
    Danger,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NoticeText {
    pub title: Option<String>,
    pub body: Option<String>,
    pub tone: NoticeTone,
}

/// The words and tone one inline notice states.
pub fn notice_text(notice: &LibraryNotice, t: &Translate) -> NoticeText {
    match notice {
        LibraryNotice::Refused(message) => NoticeText {
            title: None,
            body: Some(message.clone()),
            tone: NoticeTone::Danger,
        },
        LibraryNotice::Added { name, count } => NoticeText {
            title: Some(t.with("settings.library.addedTitle", &[("name", name)])),
            body: Some(t.with(
                "settings.library.addedBody",
                &[("count", &count.to_string())],
            )),
            tone: NoticeTone::Ok,
        },
        LibraryNotice::NoPdfs { name } => NoticeText {
            title: Some(t.with("settings.library.noPdfs", &[("name", name)])),
            body: Some(t.get("settings.library.noPdfsBody")),
            tone: NoticeTone::Danger,
        },
    }
}

/// The wording of the scoped removal confirmation.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RemovalDialogParts {
    pub title: String,
    pub body: String,
    pub hint: String,
}

pub fn removal_dialog_parts(removal: &FolderRemoval, t: &Translate) -> RemovalDialogParts {
    let name = folder_display_name(&removal.folder.path);
    RemovalDialogParts {
        title: t.with("settings.folders.removeTitle", &[("name", &name)]),
        body: t.with(
            "settings.folders.removeBody",
            &[
                ("count", &removal.documents.len().to_string()),
                ("path", &removal.folder.path),
            ],
        ),
        hint: t.get("settings.folders.removeHint"),
    }
}

/// The inline refusal a chosen folder earns when a watched folder already covers it.
pub fn refusal_message(
    folders: &[WatchedFolder],
    candidate: &str,
    t: &Translate,
) -> Option<String> {
    covering_folder(folders, candidate)
        .map(|covered| describe_covered_folder(covered, candidate, t))
}

/// The missing-folder sentence, with the count of documents Mirk can no longer read.
pub fn missing_folder_message(count: usize, t: &Translate) -> String {
    t.with("settings.folders.missing", &[("count", &count.to_string())])
}

/// The permission-failure sentence of state 04.
pub fn permission_message(t: &Translate) -> String {
    t.get("settings.folders.permission")
}

/// The screen's own controls and outcome, held as local view state.
pub struct SettingsLibraryState {
    /// The folder being scanned in the background, when one is running.
    pub scanning: Option<String>,
    /// The last inline notice: refusal, scan finished or zero PDFs.
    pub notice: Option<LibraryNotice>,
    /// A failed scan attempt for a folder that was not recorded.
    pub scan_error: Option<ScanErrorRow>,
    /// The removal confirmation waiting on an answer.
    pub removal: Option<FolderRemoval>,
    /// The focus handle of the removal dialog, so Escape and safe Enter cancel it.
    pub modal_focus: FocusHandle,
}

impl SettingsLibraryState {
    /// The screen as it opens: nothing scanned, no notice, no confirmation.
    pub fn new(cx: &mut App) -> Self {
        Self {
            scanning: None,
            notice: None,
            scan_error: None,
            removal: None,
            modal_focus: cx.focus_handle(),
        }
    }
}

/// What the Biblioteca section's controls do in the shell.
pub struct SettingsLibraryActions {
    /// Opens a watched folder itself in the file manager.
    pub open_folder: StrAction,
    /// Opens the native folder picker and adds/scans the chosen folder.
    pub choose_folder: WindowAction,
    /// Stops the running background scan and rolls back a newly recorded folder.
    pub stop_scan: WindowAction,
    /// Retries the last failed scan attempt.
    pub retry_scan: WindowAction,
    /// Re-probes the watched folders after a permission failure.
    pub recheck_folders: WindowAction,
    /// Asks the store what removing one watch would take and opens the confirmation.
    pub ask_removal: ValueAction<i64>,
    /// Carries out the removal the confirmation states.
    pub confirm_removal: WindowAction,
    /// Closes the confirmation, changing nothing.
    pub cancel_removal: WindowAction,
}

/// The shell state and actions the Biblioteca section draws from for a frame.
pub struct LibraryRowsView<'a> {
    pub state: &'a SettingsLibraryState,
    pub folders: Option<&'a [WatchedFolder]>,
    pub folders_error: Option<&'a str>,
    pub folder_health: &'a HashMap<i64, FolderHealth>,
    pub entries: &'a [LibraryEntry],
    pub maximized: bool,
    pub t: Translate,
    pub actions: &'a SettingsLibraryActions,
}

/// The loud "Agregar carpeta" action shared by the windowed list and the maximized mast.
pub fn add_folder_button(
    t: &Translate,
    action: WindowAction,
    margin_top: Option<f32>,
    stretch: bool,
) -> AnyElement {
    let label = t.get("settings.library.addFolder");
    let mut button = div()
        .id("settings-add-folder")
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .flex_none()
        .px(px(14.0))
        .py(px(9.0))
        .rounded(theme::r_sm())
        .bg(theme::fg())
        .text_color(theme::fg_on_loud())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_semibold())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(theme::primary_hover()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(
            svg()
                .data(ICON_PLUS)
                .flex_none()
                .size(px(16.0))
                .text_color(theme::fg_on_loud()),
        )
        .child(SharedString::from(label));
    if stretch {
        button = button.w_full().min_h(px(44.0));
    }
    if let Some(top) = margin_top {
        button = button.mt(px(top));
    }
    button.into_any_element()
}

/// Renders the Biblioteca section's rows: folders, inline scanning/error/notice and, windowed, the
/// scope note with the add-folder action.
pub fn render_rows(view: LibraryRowsView<'_>) -> AnyElement {
    let LibraryRowsView {
        state,
        folders,
        folders_error,
        folder_health,
        entries,
        maximized,
        t,
        actions,
    } = view;

    let icon_size = if maximized { 54.0 } else { 46.0 };
    let gap = if maximized { 16.0 } else { 12.0 };
    let pad = if maximized { 22.0 } else { 20.0 };

    let mut body = div().flex().flex_col().w_full();

    if let Some(error) = folders_error {
        body = body.child(
            div()
                .pt(px(12.0))
                .pb(px(4.0))
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::danger())
                .child(SharedString::from(
                    t.with("settings.folders.error", &[("message", error)]),
                )),
        );
    } else {
        match folders {
            Some(list) if !list.is_empty() => {
                let mut rows = div().flex().flex_col().w_full();
                for (index, folder) in list.iter().enumerate() {
                    let health = folder_health
                        .get(&folder.id)
                        .copied()
                        .unwrap_or(FolderHealth::Ready);
                    rows = rows.child(match health {
                        FolderHealth::Ready => {
                            normal_row(folder, entries, index, icon_size, gap, pad, &t, actions)
                        }
                        FolderHealth::Missing => {
                            missing_row(folder, entries, icon_size, gap, &t, actions)
                        }
                        FolderHealth::Permission => {
                            permission_row(folder, entries, icon_size, gap, &t, actions)
                        }
                    });
                }
                body = body.child(rows);
            }
            _ => {
                let message = describe_watched_folders(folders, &t)
                    .unwrap_or_else(|| t.get("settings.folders.empty"));
                body = body.child(
                    div()
                        .pt(px(12.0))
                        .pb(px(4.0))
                        .text_size(theme::text_sm())
                        .line_height(px(19.5))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(message)),
                );
            }
        }
    }

    if let Some(path) = state.scanning.as_deref() {
        body = body.child(scanning_row(path, icon_size, gap, &t, actions));
    }
    if let Some(error) = state.scan_error.as_ref() {
        body = body.child(scan_error_row(error, icon_size, gap, &t, actions));
    }
    if let Some(notice) = state.notice.as_ref() {
        body = body.child(notice_row(notice, &t));
    }
    if !maximized {
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .pt(px(16.0))
                .w_full()
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(19.5))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(t.get("settings.library.pdfStay"))),
                )
                .child(add_folder_button(
                    &t,
                    actions.choose_folder.clone(),
                    None,
                    false,
                )),
        );
    }

    body.into_any_element()
}

/// One watched folder row with its illustrated icon, name, path, facts and quiet remove action.
#[allow(clippy::too_many_arguments)]
fn normal_row(
    folder: &WatchedFolder,
    entries: &[LibraryEntry],
    index: usize,
    icon_size: f32,
    gap: f32,
    pad: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let name = folder_display_name(&folder.path);
    let count = folder_document_count(entries, &folder.path);
    let icon = if index == 0 {
        ICON_FOLDER_READING
    } else {
        ICON_FOLDER_PLAIN
    };
    let open_path = folder.path.clone();
    let open = actions.open_folder.clone();
    let open_label = t.with("settings.folders.open", &[("path", &folder.path)]);
    let ask = actions.ask_removal.clone();
    let id = folder.id;
    let remove_label = t.with("settings.folders.removeAria", &[("name", &name)]);

    div()
        .id(SharedString::from(format!("settings-folder-{id}")))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(gap))
        .w_full()
        .pt(px(if index == 0 { 16.0 } else { pad }))
        .pb(px(pad))
        .border_b_1()
        .border_color(theme::line())
        .child(
            theme::illustration(icon)
                .flex_none()
                .w(px(icon_size))
                .h(px(icon_size))
                .object_fit(gpui::ObjectFit::Contain),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(theme::text_base())
                        .font_weight(theme::weight_semibold())
                        .line_height(px(19.0))
                        .text_color(theme::fg())
                        .child(SharedString::from(name.clone())),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("settings-folder-path-{id}")))
                        .text_size(theme::text_sm())
                        .line_height(px(19.0))
                        .text_color(theme::fg_muted())
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                        .cursor_pointer()
                        .hover(|style| style.text_color(theme::fg()))
                        .aria_label(SharedString::from(open_label))
                        .on_click(move |_event, window, cx| open(open_path.as_str(), window, cx))
                        .child(SharedString::from(folder.path.clone())),
                )
                .child(facts_row(count, t)),
        )
        .child(
            div()
                .id(SharedString::from(format!("settings-folder-remove-{id}")))
                .flex()
                .flex_none()
                .items_center()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(theme::r_sm())
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .cursor_pointer()
                .hover(|style| style.text_color(theme::danger()).bg(theme::surface_1()))
                .aria_label(SharedString::from(remove_label))
                .on_click(move |_event, window, cx| ask(id, window, cx))
                .child(SharedString::from(t.get("settings.folders.remove"))),
        )
        .into_any_element()
}

/// The facts under a folder's path: `18 PDF · incluye subcarpetas`, always recursive (S3).
fn facts_row(count: usize, t: &Translate) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .text_size(theme::text_sm())
        .line_height(px(19.0))
        .text_color(theme::fg_muted())
        .child(
            div()
                .text_color(theme::fg())
                .font_weight(theme::weight_medium())
                .child(SharedString::from(t.with(
                    "onboarding.summary.pdfCount",
                    &[("count", &count.to_string())],
                ))),
        )
        .child(
            div()
                .flex_none()
                .w(px(3.0))
                .h(px(3.0))
                .rounded_full()
                .bg(theme::fg_subtle()),
        )
        .child(SharedString::from(t.get("settings.folders.recursive")))
}

/// A watched folder whose path is gone (state 03).
fn missing_row(
    folder: &WatchedFolder,
    entries: &[LibraryEntry],
    icon_size: f32,
    gap: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let count = folder_document_count(entries, &folder.path);
    let name = folder_display_name(&folder.path);
    let choose = actions.choose_folder.clone();
    let ask = actions.ask_removal.clone();
    let id = folder.id;
    feedback_row(
        ICON_FOLDER_PLAIN,
        icon_size,
        gap,
        theme::warning(),
        ICON_WARNING,
        theme::warning(),
        &name,
        &folder.path,
        &missing_folder_message(count, t),
        vec![
            ButtonSpec::ghost(
                format!("settings-folder-choose-{id}"),
                t.get("settings.folders.chooseAnother"),
                choose,
            ),
            ButtonSpec::quiet(
                format!("settings-folder-forget-{id}"),
                t.get("settings.folders.forget"),
                ask_removal_action(ask, id),
            ),
        ],
    )
}

/// Adapts the value-carrying removal request to one folder's quiet action.
fn ask_removal_action(ask: ValueAction<i64>, id: i64) -> WindowAction {
    std::rc::Rc::new(move |window, cx| ask(id, window, cx))
}

/// A watched folder whose path exists but cannot be read (state 04).
fn permission_row(
    folder: &WatchedFolder,
    _entries: &[LibraryEntry],
    icon_size: f32,
    gap: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let name = folder_display_name(&folder.path);
    let id = folder.id;
    let ask = actions.ask_removal.clone();
    feedback_row(
        ICON_FOLDER_PLAIN,
        icon_size,
        gap,
        theme::danger(),
        ICON_ERROR,
        theme::danger(),
        &name,
        &folder.path,
        &permission_message(t),
        vec![
            ButtonSpec::ghost(
                format!("settings-folder-retry-{id}"),
                t.get("settings.folders.retry"),
                actions.recheck_folders.clone(),
            ),
            ButtonSpec::quiet(
                format!("settings-folder-choose-{id}"),
                t.get("settings.folders.chooseAnother"),
                actions.choose_folder.clone(),
            ),
            ButtonSpec::quiet(
                format!("settings-folder-forget-{id}"),
                t.get("settings.folders.forget"),
                ask_removal_action(ask, id),
            ),
        ],
    )
}

/// A failed scan for a folder that was not recorded (state 04 and its other causes).
fn scan_error_row(
    error: &ScanErrorRow,
    icon_size: f32,
    gap: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let name = folder_display_name(&error.path);
    let permission = scan_error_is_permission(error);
    let accent = if permission {
        theme::danger()
    } else {
        theme::warning()
    };
    let (icon, icon_tone) = if permission {
        (ICON_ERROR, theme::danger())
    } else {
        (ICON_WARNING, theme::warning())
    };
    feedback_row(
        ICON_FOLDER_PLAIN,
        icon_size,
        gap,
        accent,
        icon,
        icon_tone,
        &name,
        &error.path,
        &scan_error_message(error, t),
        vec![
            ButtonSpec::ghost(
                "settings-scan-retry".to_string(),
                t.get("settings.folders.retry"),
                actions.retry_scan.clone(),
            ),
            ButtonSpec::quiet(
                "settings-scan-choose-other".to_string(),
                t.get("settings.folders.chooseAnother"),
                actions.choose_folder.clone(),
            ),
        ],
    )
}

enum ButtonSpec {
    Ghost {
        id: String,
        label: String,
        action: WindowAction,
    },
    Quiet {
        id: String,
        label: String,
        action: WindowAction,
    },
}

impl ButtonSpec {
    fn ghost(id: String, label: String, action: WindowAction) -> Self {
        Self::Ghost { id, label, action }
    }

    fn quiet(id: String, label: String, action: WindowAction) -> Self {
        Self::Quiet { id, label, action }
    }
}

#[allow(clippy::too_many_arguments)]
fn feedback_row(
    folder_icon: &'static [u8],
    icon_size: f32,
    gap: f32,
    accent: gpui::Rgba,
    message_icon: &'static [u8],
    message_tone: gpui::Rgba,
    name: &str,
    path: &str,
    message: &str,
    buttons: Vec<ButtonSpec>,
) -> AnyElement {
    let mut actions_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .mt(px(8.0));
    for button in buttons {
        actions_row = actions_row.child(match button {
            ButtonSpec::Ghost { id, label, action } => ghost_button(id, label, action),
            ButtonSpec::Quiet { id, label, action } => quiet_button(id, label, action),
        });
    }

    div()
        .id(SharedString::from(format!(
            "settings-folder-feedback-{path}"
        )))
        .flex()
        .flex_row()
        .items_start()
        .gap(px(gap))
        .w_full()
        .py(px(12.0))
        .pl(px(12.0))
        .border_l_2()
        .border_b_1()
        .border_color(accent)
        .child(
            theme::illustration(folder_icon)
                .flex_none()
                .w(px(icon_size))
                .h(px(icon_size))
                .object_fit(gpui::ObjectFit::Contain),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(theme::text_base())
                        .font_weight(theme::weight_semibold())
                        .line_height(px(19.0))
                        .text_color(theme::fg())
                        .child(SharedString::from(name.to_string())),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(19.0))
                        .text_color(theme::fg_muted())
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                        .child(SharedString::from(path.to_string())),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.0))
                        .mt(px(5.0))
                        .child(
                            svg()
                                .data(message_icon)
                                .flex_none()
                                .size(px(16.0))
                                .mt(px(1.0))
                                .text_color(message_tone),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(theme::text_sm())
                                .line_height(px(19.0))
                                .text_color(theme::fg())
                                .whitespace_normal()
                                .child(SharedString::from(message.to_string())),
                        ),
                )
                .child(actions_row),
        )
        .into_any_element()
}

/// The inline scanning row (state 05): name, path, "Buscando PDF…", Detener and a thin brand bar.
fn scanning_row(
    path: &str,
    icon_size: f32,
    gap: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let name = folder_display_name(path);
    let stop = actions.stop_scan.clone();
    let stop_label = t.get("settings.library.stopScan");
    let bar_label = t.with("settings.library.scanningAria", &[("name", &name)]);
    div()
        .id("settings-folder-scanning")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(gap))
        .w_full()
        .py(px(14.0))
        .border_b_1()
        .border_color(theme::line())
        .child(
            theme::illustration(ICON_FOLDER_PLAIN)
                .flex_none()
                .w(px(icon_size))
                .h(px(icon_size))
                .object_fit(gpui::ObjectFit::Contain),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(theme::text_base())
                        .font_weight(theme::weight_semibold())
                        .line_height(px(19.0))
                        .text_color(theme::fg())
                        .child(SharedString::from(name)),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .line_height(px(19.0))
                        .text_color(theme::fg_muted())
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                        .child(SharedString::from(path.to_string())),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .mt(px(6.0))
                        .child(
                            div()
                                .text_size(theme::text_sm())
                                .text_color(theme::fg_muted())
                                .child(SharedString::from(t.get("settings.library.scanning"))),
                        )
                        .child(
                            div()
                                .id("settings-scan-stop")
                                .flex()
                                .items_center()
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(theme::r_sm())
                                .text_size(theme::text_sm())
                                .text_color(theme::fg_muted())
                                .cursor_pointer()
                                .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
                                .aria_label(SharedString::from(stop_label.clone()))
                                .on_click(move |_event, window, cx| stop(window, cx))
                                .child(SharedString::from(stop_label.clone())),
                        ),
                )
                .child(
                    div()
                        .id("settings-scan-bar")
                        .w_full()
                        .h(px(2.0))
                        .mt(px(6.0))
                        .rounded(px(2.0))
                        .bg(theme::surface_3())
                        .overflow_hidden()
                        .aria_label(SharedString::from(bar_label))
                        .child(
                            div()
                                .h_full()
                                .w(relative(0.34))
                                .rounded(px(2.0))
                                .bg(theme::brand_mid()),
                        ),
                ),
        )
        .into_any_element()
}

/// The hairline inline notice (state 08): strong title, supporting body and success/danger mark.
fn notice_row(notice: &LibraryNotice, t: &Translate) -> AnyElement {
    let text = notice_text(notice, t);
    let (tone, icon) = match text.tone {
        NoticeTone::Ok => (theme::success(), ICON_CHECK),
        NoticeTone::Danger => (theme::danger(), ICON_ERROR),
    };
    let mut body = div().flex().flex_col().flex_1().min_w(px(0.0));
    if let Some(title) = text.title {
        body = body.child(
            div()
                .text_size(theme::text_sm())
                .font_weight(theme::weight_medium())
                .line_height(px(19.5))
                .text_color(theme::fg())
                .whitespace_normal()
                .child(SharedString::from(title)),
        );
    }
    if let Some(message) = text.body {
        body = body.child(
            div()
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(message)),
        );
    }
    div()
        .id("settings-library-notice")
        .flex()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .w_full()
        .mt(px(12.0))
        .py(px(10.0))
        .pl(px(12.1))
        .border_l_2()
        .border_color(tone)
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(17.0))
                .mt(px(1.0))
                .text_color(tone),
        )
        .child(body)
        .into_any_element()
}

fn ghost_button(id: String, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .px(px(10.0))
        .py(px(6.0))
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_sm())
        .bg(theme::surface())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn quiet_button(id: String, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

#[cfg(test)]
mod v2_helpers {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_library_model::library::LibraryEntry;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn spanish() -> Translate {
        Locale::Es.translate()
    }

    fn folder(id: i64, path: &str) -> WatchedFolder {
        WatchedFolder {
            id,
            path: path.to_string(),
            recursive: true,
            enabled: true,
        }
    }

    fn entry(id: i64, path: &str) -> LibraryEntry {
        LibraryEntry {
            id,
            path: path.to_string(),
            title: format!("Book {id}"),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: None,
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        }
    }

    #[test]
    fn the_row_name_is_the_last_path_component() {
        assert_eq!(
            folder_display_name("/home/ana/Documentos/Lecturas"),
            "Lecturas"
        );
        assert_eq!(
            folder_display_name("/home/ana/Documentos/Lecturas/"),
            "Lecturas"
        );
        assert_eq!(folder_display_name("Lecturas"), "Lecturas");
        assert_eq!(folder_display_name("/"), "/");
        assert_eq!(folder_display_name(""), "");
    }

    #[test]
    fn counts_only_documents_under_the_folder_by_whole_components() {
        let entries = vec![
            entry(1, "/lib/pdfs/a.pdf"),
            entry(2, "/lib/pdfs/nested/b.pdf"),
            entry(3, "/lib/pdfs-old/c.pdf"),
            entry(4, "/lib/other/d.pdf"),
        ];
        assert_eq!(folder_document_count(&entries, "/lib/pdfs"), 2);
        assert_eq!(folder_document_count(&entries, "/lib/pdfs/"), 2);
        assert_eq!(folder_document_count(&entries, "/"), 4);
        assert_eq!(folder_document_count(&entries, "/missing"), 0);
    }

    #[test]
    fn the_section_count_reads_folders_and_pdfs() {
        assert_eq!(folders_count_line(2, 26, &spanish()), "2 carpetas · 26 PDF");
        assert_eq!(folders_count_line(2, 26, &english()), "2 folders · 26 PDF");
        assert_eq!(folders_count_line(1, 3, &english()), "1 folder · 3 PDF");
        assert_eq!(folders_count_line(1, 3, &spanish()), "1 carpeta · 3 PDF");
        assert_eq!(folders_count_line(0, 0, &english()), "0 folders · 0 PDF");
    }

    #[test]
    fn a_folder_probe_maps_ready_missing_and_permission() {
        assert_eq!(health_from_io(None), FolderHealth::Ready);
        assert_eq!(
            health_from_io(Some(ErrorKind::NotFound)),
            FolderHealth::Missing
        );
        assert_eq!(
            health_from_io(Some(ErrorKind::NotADirectory)),
            FolderHealth::Missing
        );
        assert_eq!(
            health_from_io(Some(ErrorKind::PermissionDenied)),
            FolderHealth::Permission
        );
        assert_eq!(
            health_from_io(Some(ErrorKind::Other)),
            FolderHealth::Permission
        );

        let missing =
            std::env::temp_dir().join(format!("mirk-settings-missing-{}", std::process::id()));
        assert_eq!(
            probe_folder_health(&missing.to_string_lossy()),
            FolderHealth::Missing
        );
        assert_eq!(
            probe_folder_health(&std::env::temp_dir().to_string_lossy()),
            FolderHealth::Ready
        );
    }

    #[test]
    fn the_scan_error_sentences_name_permission_and_the_generic_cause() {
        let permission = ScanErrorRow {
            path: "/home/ana/Documentos/Revistas".to_string(),
            reason_code: "folder-permission".to_string(),
        };
        assert_eq!(
            scan_error_message(&permission, &spanish()),
            "No tenés permiso para leer esta carpeta. No se agregó nada a tu biblioteca."
        );
        assert_eq!(
            scan_error_message(
                &ScanErrorRow {
                    path: "/x".to_string(),
                    reason_code: "folder-unreadable".to_string(),
                },
                &english()
            ),
            "You don't have permission to read this folder. Nothing was added to your library."
        );
        let missing = ScanErrorRow {
            path: "/x".to_string(),
            reason_code: "folder-missing".to_string(),
        };
        assert_eq!(
            scan_error_message(&missing, &english()),
            english().get("error.folder-missing")
        );
    }

    #[test]
    fn a_finished_scan_yields_an_added_or_empty_notice() {
        assert_eq!(
            scan_finished_notice("/home/ana/Documentos/Revistas", 8),
            LibraryNotice::Added {
                name: "Revistas".to_string(),
                count: 8
            }
        );
        assert_eq!(
            scan_finished_notice("/home/ana/Documentos/Revistas", 0),
            LibraryNotice::NoPdfs {
                name: "Revistas".to_string()
            }
        );
    }

    #[test]
    fn the_added_notice_auto_dismisses_only_while_it_is_still_the_one_shown() {
        let added = scan_finished_notice("/home/ana/Documentos/Revistas", 8);
        assert_eq!(ADDED_NOTICE_DURATION, std::time::Duration::from_secs(4));
        assert!(notice_auto_dismisses(&added));

        let mut notice = Some(added.clone());
        assert!(dismiss_added_notice(&mut notice, &added));
        assert_eq!(notice, None);

        // A newer error or a newer success notice is never cleared by the older timer.
        let refused = LibraryNotice::Refused("That folder is already watched.".to_string());
        let mut notice = Some(refused.clone());
        assert!(!dismiss_added_notice(&mut notice, &added));
        assert_eq!(notice, Some(refused));

        let newer = scan_finished_notice("/home/ana/Documentos/Otras", 2);
        let mut notice = Some(newer.clone());
        assert!(!dismiss_added_notice(&mut notice, &added));
        assert_eq!(notice, Some(newer));

        // The zero-PDF notice is a failure-style state and does not auto-dismiss.
        let empty = scan_finished_notice("/home/ana/Documentos/Vacia", 0);
        assert!(!notice_auto_dismisses(&empty));
        let mut notice = Some(empty.clone());
        assert!(!dismiss_added_notice(&mut notice, &empty));
        assert_eq!(notice, Some(empty));
    }

    #[test]
    fn the_added_notice_names_the_folder_and_the_new_count() {
        let added = notice_text(
            &LibraryNotice::Added {
                name: "Revistas".to_string(),
                count: 8,
            },
            &spanish(),
        );
        assert_eq!(
            added.title.as_deref(),
            Some("Revistas se agregó a tu biblioteca.")
        );
        assert_eq!(added.body.as_deref(), Some("8 PDF nuevos disponibles."));
        assert_eq!(added.tone, NoticeTone::Ok);

        let empty = notice_text(
            &LibraryNotice::NoPdfs {
                name: "Revistas".to_string(),
            },
            &spanish(),
        );
        assert_eq!(
            empty.title.as_deref(),
            Some("No encontramos PDF en Revistas.")
        );
        assert_eq!(
            empty.body.as_deref(),
            Some("No se agregó nada a tu biblioteca.")
        );
        assert_eq!(empty.tone, NoticeTone::Danger);

        let refused = notice_text(
            &LibraryNotice::Refused("That folder is already watched.".to_string()),
            &english(),
        );
        assert_eq!(refused.title, None);
        assert_eq!(
            refused.body.as_deref(),
            Some("That folder is already watched.")
        );
        assert_eq!(refused.tone, NoticeTone::Danger);
    }

    #[test]
    fn the_removal_confirmation_names_folder_count_path_and_hint() {
        let removal = FolderRemoval {
            folder: folder(1, "/home/ana/Documentos/Lecturas"),
            documents: (0..18)
                .map(|index| format!("/home/ana/Documentos/Lecturas/{index}.pdf"))
                .collect(),
            kept: Vec::new(),
        };
        let es = removal_dialog_parts(&removal, &spanish());
        assert_eq!(es.title, "¿Quitar Lecturas de Mirk?");
        assert_eq!(
            es.body,
            "Los 18 PDF de /home/ana/Documentos/Lecturas salen de tu biblioteca. Los archivos siguen en su carpeta."
        );
        assert_eq!(es.hint, "Podés volver a agregarla cuando quieras.");

        let en = removal_dialog_parts(&removal, &english());
        assert_eq!(en.title, "Remove Lecturas from Mirk?");
        assert_eq!(
            en.body,
            "The 18 PDFs in /home/ana/Documentos/Lecturas leave your library. The files stay in their folder."
        );
        assert_eq!(en.hint, "You can add it back whenever you want.");
    }

    #[test]
    fn the_inline_refusal_names_the_covering_folder_without_a_modal() {
        let folders = vec![folder(1, "/lib/pdfs")];
        assert_eq!(
            refusal_message(&folders, "/lib/pdfs", &english()).as_deref(),
            Some("That folder is already watched, so it was not added.")
        );
        assert_eq!(
            refusal_message(&folders, "/lib/pdfs/novelas", &english()).as_deref(),
            Some("That folder is inside /lib/pdfs, which is already watched, so it was not added.")
        );
        assert_eq!(refusal_message(&folders, "/music", &english()), None);
    }

    #[test]
    fn the_missing_and_permission_sentences_match_the_gallery() {
        assert_eq!(
            missing_folder_message(8, &spanish()),
            "La carpeta ya no está en esa ruta. Mirk no puede leer sus 8 PDF."
        );
        assert_eq!(
            missing_folder_message(8, &english()),
            "The folder is no longer at that path. Mirk can't read its 8 PDFs."
        );
        assert_eq!(
            permission_message(&spanish()),
            "No tenés permiso para leer esta carpeta. No se agregó nada a tu biblioteca."
        );
        assert_eq!(
            permission_message(&english()),
            "You don't have permission to read this folder. Nothing was added to your library."
        );
    }
}
