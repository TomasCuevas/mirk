//! Ajustes → Biblioteca (`SettingsLibraryScreen.svelte`).
//!
//! The way back, the title, a card of watched folders, a card to scan, the suggestions switch and
//! one line of reach. Every card answers one question — what Mirk reads — and every action, its
//! confirmation and its failure sentence came here with them: a removal asks first and states how
//! many documents leave, and a folder a watched one already covers is refused before anything is
//! scanned. The suggestions card is the reader's switch over what Mirk observes (T23): a two-state
//! segment drawn like the language one, so on and off read at a glance.
//!
//! Every rule the screen states — the folders card's precedence, the covering-folder refusal, the scan
//! status and enablement, the removal's rows and the scan report's sentences — comes from
//! `mirk_ui_model::screens` or `mirk_library_model`; this module keeps the controls the reader is
//! holding and draws them. The "choose folder" control opens the native folder chooser (R11), whose
//! answer only fills the field: the scan stays the button that acts on it.

use gpui::{div, prelude::*, px, AnyElement, App, Entity, FocusHandle, SharedString, Window};
use mirk_i18n::Translate;
use mirk_library_model::library::{
    describe_scan_summary, scan_error_line, scan_failure_line, FailureReason, ScanReport,
};
use mirk_ui_model::screens::{
    covering_folder, describe_covered_folder, describe_removal, describe_watched_folders,
    settings_section_title, FolderRemoval, SettingsSection, WatchedFolder,
};
use mirk_ui_model::window::WindowLayout;

use crate::actions::{StrAction, ValueAction};
use crate::library_screen::{self, WindowAction};
use crate::modal::{Modal, ModalSize};
use crate::settings_screen::{back_button, heading};
use crate::text_input::{
    self, FieldInput, FieldKeyAction, FieldLink, FieldPointerAction, FieldState,
};
use crate::theme;

/// The two-column breakpoint the Svelte screen's `@media (min-width: 52rem)` names: 832 CSS pixels.
const WIDE_BREAKPOINT: f64 = 52.0 * 16.0;

/// The two states the suggestions control offers, in the order the segment draws them.
///
/// A fixed order, not `[enabled, !enabled]`: the segment reads the same before and after a click,
/// and the filled half is the only thing that moves.
pub const SUGGESTIONS_STATES: [bool; 2] = [true, false];

/// The word one state of the suggestions control shows, from the catalogue.
pub fn suggestions_state_label(enabled: bool, t: &Translate) -> String {
    if enabled {
        t.get("settings.suggestions.on")
    } else {
        t.get("settings.suggestions.off")
    }
}

/// What the folders card shows below its heading, in the Svelte screen's own precedence.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FoldersBody {
    /// The folders could not be read; it keeps `settings.folders.error`.
    Error(String),
    /// Still reading or genuinely empty — the model's own sentence.
    Message(String),
    /// There are folders to render.
    List,
}

/// Decides which of the three bodies the folders card draws.
///
/// A read failure is not an empty list, so the error wins; the model's own sentence (`still reading`
/// or `nothing recorded`) comes next and only then the list.
pub fn folders_body(
    folders: Option<&[WatchedFolder]>,
    folders_error: Option<&str>,
    t: &Translate,
) -> FoldersBody {
    if let Some(message) = folders_error {
        return FoldersBody::Error(t.with("settings.folders.error", &[("message", message)]));
    }
    match describe_watched_folders(folders, t) {
        Some(line) => FoldersBody::Message(line),
        None => FoldersBody::List,
    }
}

/// A folder refused before scanning because a watched folder already covers it (R22).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    /// The watched folder that already covers the choice.
    pub covered: WatchedFolder,
    /// The path the reader chose.
    pub candidate: String,
}

/// The refusal a chosen folder earns, or `None` when nothing watched covers it.
pub fn refusal_for(folders: &[WatchedFolder], candidate: &str) -> Option<Refusal> {
    covering_folder(folders, candidate).map(|covered| Refusal {
        covered: covered.clone(),
        candidate: candidate.to_string(),
    })
}

/// The sentence the refusal modal states.
pub fn refusal_sentence(refusal: &Refusal, t: &Translate) -> String {
    describe_covered_folder(&refusal.covered, &refusal.candidate, t)
}

/// The scan status line: what it says beside the dot and the folder that names the subject.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ScanStatus {
    /// The sentence beside the dot: scanning, or no folder chosen yet.
    pub line: Option<String>,
    /// The folder being acted on, when there is one to show.
    pub subject: Option<String>,
}

/// The scan status line for what the screen is holding.
pub fn scan_status(scanning: bool, folder: &str, t: &Translate) -> ScanStatus {
    let subject = if folder.trim().is_empty() {
        None
    } else {
        Some(folder.to_string())
    };
    let line = if scanning {
        Some(t.get("scan.running"))
    } else if folder.is_empty() {
        Some(t.get("scan.noFolder"))
    } else {
        None
    };
    ScanStatus { line, subject }
}

/// Whether the scan can be submitted: not already running and a path to act on.
pub fn can_scan(scanning: bool, folder: &str) -> bool {
    !scanning && !folder.trim().is_empty()
}

/// What the folder field holds after the native chooser (`pick_folder`) answered (R11).
///
/// Cancelling is a normal answer and changes nothing; a real choice replaces the field with the path
/// the chooser returned. A dialog that cannot open at all is a failure with no screen to report it to,
/// so it leaves the field alone too — the caller writes the reason to stderr, where this application
/// reports what it cannot do.
pub fn folder_after_choice(current: &str, picked: Result<Option<String>, String>) -> String {
    match picked {
        Ok(Some(path)) => path,
        Ok(None) | Err(_) => current.to_string(),
    }
}

/// The removal confirmation's own rows, from the store's plan.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RemovalDialog {
    /// The size sentence `describe_removal` states.
    pub sentence: String,
    /// Whether the "another watched folder still covers" line is stated.
    pub kept: bool,
    /// Whether the "the reading position is kept by the viewer" line is stated.
    pub recover: bool,
}

/// The removal confirmation's rows for one plan.
///
/// Only a partial removal states the kept line: with nothing leaving, `describe_removal` has already
/// said the documents are covered by another watch and repeating it says nothing.
pub fn removal_dialog(removal: &FolderRemoval, t: &Translate) -> RemovalDialog {
    let documents = !removal.documents.is_empty();
    RemovalDialog {
        sentence: describe_removal(removal, t),
        kept: !removal.kept.is_empty() && documents,
        recover: documents,
    }
}

/// Which confirmation the screen draws over it, if any.
///
/// Only one can be open at a time, and the removal wins the tie with the refusal: it is the one that
/// was asked for by a click and the one waiting on an answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    Removal,
    Refusal,
    None,
}

/// The confirmation in force for what the screen is holding.
pub fn overlay(removal: bool, refusal: bool) -> Overlay {
    if removal {
        Overlay::Removal
    } else if refusal {
        Overlay::Refusal
    } else {
        Overlay::None
    }
}

/// The scope line under one watched folder: how far it reaches and whether its watch is on.
pub fn scope_line(folder: &WatchedFolder, t: &Translate) -> String {
    let reach = if folder.recursive {
        t.get("settings.folders.recursive")
    } else {
        t.get("settings.folders.notRecursive")
    };
    let enabled = if folder.enabled {
        t.get("settings.folders.enabled")
    } else {
        t.get("settings.folders.disabled")
    };
    format!("{reach} · {enabled}")
}

/// The screen's own controls and outcome, held as local view state.
pub struct SettingsLibraryState {
    /// The folder path typed in the manual route.
    pub folder: String,
    /// The folder field's caret and selection (T15).
    pub folder_edit: FieldState,
    /// The folder field's text-input adapter (T15).
    pub folder_input: Entity<FieldInput>,
    /// Whether the manual route's field is disclosed.
    pub manual_open: bool,
    /// True while a scan is running.
    pub scanning: bool,
    /// The last scan's report, when it produced one.
    pub scan_report: Option<ScanReport>,
    /// The last scan's own failure, in the log's words and the catalogue's code.
    pub scan_error: Option<FailureReason>,
    /// The removal confirmation waiting on an answer.
    pub removal: Option<FolderRemoval>,
    /// The refusal modal naming the folder that already covers the choice.
    pub refusal: Option<Refusal>,
    /// The manual folder field's focus handle.
    pub folder_focus: FocusHandle,
    /// The focus handle of whichever confirmation is open, so Escape reaches it.
    pub modal_focus: FocusHandle,
}

impl SettingsLibraryState {
    /// The screen as it opens: no path typed, the manual route closed, nothing read or asked yet.
    pub fn new(cx: &mut App, link: FieldLink) -> Self {
        let folder_focus = cx.focus_handle();
        let folder_input = cx.new(|_| FieldInput::new(link, folder_focus.clone()));
        Self {
            folder: String::new(),
            folder_edit: FieldState::new(),
            folder_input,
            manual_open: false,
            scanning: false,
            scan_report: None,
            scan_error: None,
            removal: None,
            refusal: None,
            folder_focus,
            modal_focus: cx.focus_handle(),
        }
    }
}

/// What the Biblioteca sub-screen's controls do in the shell.
pub struct SettingsLibraryActions {
    /// Returns to the Ajustes index.
    pub back: WindowAction,
    /// Opens a watched folder itself in the file manager.
    pub open_folder: StrAction,
    /// Asks the store what removing one watch would take and opens the confirmation.
    pub ask_removal: ValueAction<i64>,
    /// Carries out the removal the confirmation states.
    pub confirm_removal: WindowAction,
    /// Closes the confirmation, changing nothing.
    pub cancel_removal: WindowAction,
    /// Closes the refusal modal, changing nothing.
    pub close_refusal: WindowAction,
    /// Switches suggestions on or off, storing it and applying it in the shell at once (T23).
    pub set_suggestions: ValueAction<bool>,
    /// Scans the folder the form holds.
    pub scan: WindowAction,
    /// Opens the native folder chooser and fills the field with the folder chosen (R11).
    pub choose_folder: WindowAction,
    /// Opens or closes the manual route's field.
    pub toggle_manual: WindowAction,
    /// Focuses the manual folder field.
    pub folder_focus: WindowAction,
    /// One keystroke in the manual folder field.
    pub folder_key: FieldKeyAction,
    /// One pointer gesture in the manual folder field.
    pub folder_pointer: FieldPointerAction,
}

/// Renders Ajustes → Biblioteca over the shell's folders and this screen's own controls.
#[allow(clippy::too_many_arguments)]
pub fn render(
    state: &SettingsLibraryState,
    folders: Option<&[WatchedFolder]>,
    folders_error: Option<&str>,
    suggestions_enabled: bool,
    layout: WindowLayout,
    window_width: Option<f64>,
    t: Translate,
    actions: &SettingsLibraryActions,
    window: &Window,
) -> AnyElement {
    let available = library_screen::content_width(layout, window_width);
    let wide = window_width.is_some_and(|width| width >= WIDE_BREAKPOINT);
    let panels_max = if wide { 46.0 * 16.0 } else { 34.0 * 16.0 };
    let usable = available.min(panels_max);
    let gap = if wide { 14.0 } else { 10.0 };
    let (folders_width, scan_width) = if wide {
        let each = (usable - gap).max(0.0);
        (each * 1.15 / 2.15, each / 2.15)
    } else {
        (usable, usable)
    };

    let folders_panel = folders_panel(folders, folders_error, folders_width, &t, actions);
    let scan_panel = scan_panel(state, scan_width, &t, actions, window);
    let suggestions_panel = suggestions_panel(suggestions_enabled, usable, &t, actions);

    let back = actions.back.clone();
    let mut panels = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(gap))
        .max_w(px(panels_max));
    panels = panels.child(folders_panel).child(scan_panel);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(back_button(&t, move |window, cx| back(window, cx)))
        .child(heading(settings_section_title(
            SettingsSection::Library,
            &t,
        )))
        .child(panels)
        .child(suggestions_panel)
        .child(
            div()
                .text_size(theme::text_xs())
                .line_height(px(19.5))
                .text_color(theme::fg_subtle())
                .max_w(px(panels_max))
                .child(SharedString::from(t.get("settings.library.reach"))),
        )
        .into_any_element()
}

/// The block's name as an eyebrow: small caps tells the reader this line names the block below it.
fn panel_heading(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .font_weight(theme::weight_semibold())
        .text_color(theme::fg_muted())
        .child(SharedString::from(text.to_uppercase()))
}

/// The name and the count on the other side of the same line, shared by both cards.
fn panel_head(title: String, badge: Option<usize>) -> impl IntoElement {
    let mut head = div()
        .flex()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(px(8.0))
        .pt(px(11.0))
        .pb(px(9.0))
        .px(px(13.0))
        .child(panel_heading(title));
    if let Some(count) = badge {
        head = head.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(17.6))
                .h(px(17.6))
                .px(px(5.6))
                .rounded_full()
                .bg(theme::surface_2())
                .text_size(theme::text_xs())
                .text_color(theme::fg_subtle())
                .child(SharedString::from(count.to_string())),
        );
    }
    head
}

/// The panel card: one hairline, one radius, one surface.
fn panel(width: f32) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w(px(width))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
        .bg(theme::surface())
        .overflow_hidden()
}

/// The watched folders card: the list, the model's message, or the read's failure.
fn folders_panel(
    folders: Option<&[WatchedFolder]>,
    folders_error: Option<&str>,
    width: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let badge = folders
        .filter(|list| !list.is_empty())
        .map(<[WatchedFolder]>::len);
    let mut card = panel(width).child(panel_head(t.get("settings.folders.heading"), badge));

    match folders_body(folders, folders_error, t) {
        FoldersBody::Error(line) | FoldersBody::Message(line) => {
            let is_error = folders_error.is_some();
            card = card.child(
                div()
                    .px(px(13.0))
                    .pb(px(13.0))
                    .text_size(theme::text_sm())
                    .text_color(if is_error {
                        theme::danger()
                    } else {
                        theme::fg_muted()
                    })
                    .child(SharedString::from(line)),
            );
        }
        FoldersBody::List => {
            for watched in folders.unwrap_or(&[]) {
                let path = watched.path.clone();
                let open = actions.open_folder.clone();
                let ask = actions.ask_removal.clone();
                let id = watched.id;
                let open_label = t.with("settings.folders.open", &[("path", &watched.path)]);
                let remove_label =
                    t.with("settings.folders.removeFolder", &[("path", &watched.path)]);
                card = card.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(10.0))
                        .px(px(13.0))
                        .py(px(10.0))
                        .border_t_1()
                        .border_color(theme::line())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("settings-folder-{id}")))
                                        .min_w(px(0.0))
                                        .text_size(theme::text_sm())
                                        .text_color(theme::fg())
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .overflow_hidden()
                                        .cursor_pointer()
                                        .hover(|style| style.text_color(theme::brand()))
                                        .aria_label(SharedString::from(open_label))
                                        .on_click(move |_event, window, cx| {
                                            open(path.as_str(), window, cx)
                                        })
                                        .child(SharedString::from(watched.path.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(theme::text_xs())
                                        .text_color(theme::fg_subtle())
                                        .child(SharedString::from(scope_line(watched, t))),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("settings-folder-remove-{id}")))
                                .flex_none()
                                .px(px(9.0))
                                .py(px(2.0))
                                .border_1()
                                .border_color(theme::line())
                                .rounded(theme::r_full())
                                .text_size(theme::text_xs())
                                .line_height(px(16.5))
                                .text_color(theme::fg_muted())
                                .cursor_pointer()
                                .hover(|style| {
                                    style
                                        .text_color(theme::danger())
                                        .border_color(theme::danger_edge_hover())
                                })
                                .aria_label(SharedString::from(remove_label))
                                .on_click(move |_event, window, cx| ask(id, window, cx))
                                .child(SharedString::from(t.get("settings.folders.remove"))),
                        ),
                );
            }
        }
    }

    card.into_any_element()
}

/// The scan card: the readout the actions act on, the scan itself, the manual route, and what the
/// last scan said.
fn scan_panel(
    state: &SettingsLibraryState,
    width: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
    window: &Window,
) -> AnyElement {
    let status = scan_status(state.scanning, &state.folder, t);
    let mut readout = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .w_full()
        .min_w(px(0.0))
        .px(px(8.8))
        .py(px(7.2))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_sm())
        .bg(theme::surface_1())
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .w(px(12.0))
                .h(px(12.0))
                .rounded_full()
                .bg(theme::info_halo())
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(theme::info())),
        );
    if let Some(line) = status.line {
        readout = readout.child(
            div()
                .flex_none()
                .text_size(theme::text_sm())
                .text_color(if state.scanning {
                    theme::fg()
                } else {
                    theme::fg_subtle()
                })
                .child(SharedString::from(line)),
        );
    }
    if let Some(subject) = status.subject {
        readout = readout.child(
            div()
                .min_w(px(0.0))
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(SharedString::from(subject)),
        );
    }

    let scan_label = t.get("scan.action");
    let enabled = can_scan(state.scanning, &state.folder);
    let run_scan = actions.scan.clone();
    let mut button = div()
        .id("settings-scan-action")
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(px(12.8))
        .py(px(7.2))
        .border_1()
        .rounded(theme::r_md())
        .text_size(theme::text_sm())
        .aria_label(SharedString::from(scan_label.clone()));
    // A disabled primary action gives up the loud fill entirely: it sits on a quiet surface with a
    // muted label, so it reads as unavailable instead of as a grey slab of the primary colour.
    button = if enabled {
        button
            .border_color(theme::fg())
            .bg(theme::fg())
            .text_color(theme::fg_on_loud())
            .cursor_pointer()
            .hover(|style| style.bg(theme::primary_hover()))
            .on_click(move |_event, window, cx| run_scan(window, cx))
    } else {
        button
            .border_color(theme::line())
            .bg(theme::surface_1())
            .text_color(theme::fg_subtle())
            .cursor_default()
    };
    button = button.child(SharedString::from(scan_label));

    let toggle = actions.toggle_manual.clone();
    let manual_label = t.get("scan.manual");
    let mut manual = div().flex().flex_col().gap(px(6.4)).child(
        div()
            .id("settings-scan-manual")
            .self_start()
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .underline()
            .cursor_pointer()
            .hover(|style| style.text_color(theme::fg()))
            .aria_expanded(state.manual_open)
            .on_click(move |_event, window, cx| toggle(window, cx))
            .child(SharedString::from(manual_label)),
    );
    if state.manual_open {
        let placeholder = t.get("scan.placeholder");
        let label = t.get("scan.folderLabel");
        manual = manual.child(div().w_full().child(text_input::render_field(
            SharedString::from("settings-scan-folder"),
            &state.folder,
            &state.folder_edit,
            &state.folder_input,
            Some(&placeholder),
            SharedString::from(label),
            &state.folder_focus,
            state.folder_focus.is_focused(window),
            text_input::FieldLook::Standard,
            actions.folder_focus.clone(),
            actions.folder_key.clone(),
            actions.folder_pointer.clone(),
        )));
    }

    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(9.6))
        .pt(px(2.0))
        .pb(px(13.0))
        .px(px(13.0))
        .child(readout)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .child(choose_folder_button(t, actions.choose_folder.clone()))
                .child(button),
        )
        .child(manual);

    if let Some(failure) = state.scan_error.as_ref() {
        body = body.child(
            div()
                .text_size(theme::text_xs())
                .whitespace_normal()
                .text_color(theme::danger())
                .child(SharedString::from(scan_error_line(failure, t))),
        );
    }
    if let Some(report) = state.scan_report.as_ref() {
        let mut result = div().flex().flex_col().gap(px(5.6)).child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_subtle())
                .child(SharedString::from(describe_scan_summary(report, t))),
        );
        if !report.failures.is_empty() {
            let mut failures = div()
                .flex()
                .flex_col()
                .gap(px(5.6))
                .text_size(theme::text_xs())
                .text_color(theme::danger());
            for failure in &report.failures {
                failures = failures.child(
                    div()
                        .whitespace_normal()
                        .child(SharedString::from(scan_failure_line(failure, t))),
                );
            }
            result = result.child(failures);
        }
        body = body.child(result);
    }

    panel(width)
        .child(panel_head(t.get("settings.folders.scanHeading"), None))
        .child(body)
        .into_any_element()
}

/// The suggestions card: the setting's name, its one-line explanation, and the on/off segment (T23).
///
/// The segment is the language control's shape — both states on screen, the chosen half filled —
/// because the choice is between two things and neither is a consequence of the other.
fn suggestions_panel(
    suggestions_enabled: bool,
    width: f32,
    t: &Translate,
    actions: &SettingsLibraryActions,
) -> AnyElement {
    let mut segment = div()
        .id("settings-suggestions")
        .flex()
        .flex_none()
        .flex_row()
        .gap(px(2.0))
        .p(px(2.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_full())
        .bg(theme::surface_1())
        .aria_label(SharedString::from(t.get("settings.suggestions.heading")));
    for option in SUGGESTIONS_STATES {
        let active = suggestions_enabled == option;
        let choose = actions.set_suggestions.clone();
        let label = suggestions_state_label(option, t);
        segment = segment.child(
            div()
                .id(SharedString::from(format!(
                    "settings-suggestions-{}",
                    if option { "on" } else { "off" }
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

    let body = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .px(px(13.0))
        .pt(px(2.0))
        .pb(px(13.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .whitespace_normal()
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("settings.suggestions.hint"))),
        )
        .child(segment);

    panel(width)
        .child(panel_head(t.get("settings.suggestions.heading"), None))
        .child(body)
        .into_any_element()
}

/// The "choose folder" control: the secondary action that opens the system folder browser (R11).
///
/// It sits beside the scan button and changes nothing by itself — the folder it returns fills the
/// field, and the scan is still the action that reads it.
fn choose_folder_button(t: &Translate, on_click: WindowAction) -> impl IntoElement {
    let label = t.get("scan.choose");
    div()
        .id("settings-scan-choose")
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px(px(12.8))
        .py(px(7.2))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_md())
        .bg(theme::surface_1())
        .text_size(theme::text_sm())
        .text_color(theme::fg())
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::surface_2())
                .border_color(theme::line_strong())
        })
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(SharedString::from(label))
}

/// What one modal button looks like.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    /// The loud primary action: the canvas' own fg fill.
    Primary,
    /// A raised surface with a hairline.
    Secondary,
    /// Destruction's own colour.
    Danger,
}

/// One modal button with its catalogue label.
fn action_button(
    id: &'static str,
    label: String,
    kind: ButtonKind,
    on_click: WindowAction,
) -> impl IntoElement {
    let mut button = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.8))
        .py(px(7.2))
        .border_1()
        .rounded(theme::r_md())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| on_click(window, cx))
        .child(SharedString::from(label));
    match kind {
        ButtonKind::Primary => {
            button = button
                .border_color(theme::fg())
                .bg(theme::fg())
                .text_color(theme::fg_on_loud())
                .hover(|style| style.bg(theme::primary_hover()));
        }
        ButtonKind::Secondary => {
            button = button
                .border_color(theme::line())
                .bg(theme::surface_1())
                .text_color(theme::fg())
                .hover(|style| {
                    style
                        .bg(theme::surface_2())
                        .border_color(theme::line_strong())
                });
        }
        ButtonKind::Danger => {
            button = button
                .border_color(theme::danger())
                .bg(theme::danger())
                .text_color(theme::fg_on_loud());
        }
    }
    button
}

/// The modals this screen can open over the window: the removal wins the tie with the refusal, because
/// it is the one that was asked for by a click and the one waiting on an answer.
pub fn modals(
    state: &SettingsLibraryState,
    t: Translate,
    actions: &SettingsLibraryActions,
) -> Vec<AnyElement> {
    let mut rendered = Vec::new();

    match overlay(state.removal.is_some(), state.refusal.is_some()) {
        Overlay::None => {}
        Overlay::Removal => {
            let Some(removal) = state.removal.as_ref() else {
                return rendered;
            };
            let dialog = removal_dialog(removal, &t);
            let modal = Modal::new(
                "settings-removal",
                t.get("settings.folders.removalTitle"),
                ModalSize::Narrow,
                state.modal_focus.clone(),
            );
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(9.6))
                .child(
                    div()
                        .whitespace_normal()
                        .text_size(theme::text_xs())
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(removal.folder.path.clone())),
                )
                .child(
                    div()
                        .whitespace_normal()
                        .text_size(theme::text_sm())
                        .line_height(px(19.5))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(dialog.sentence)),
                );
            if dialog.kept {
                body = body.child(detail(t.get("settings.folders.removalKept")));
            }
            if dialog.recover {
                body = body.child(detail(t.get("settings.folders.removalRecover")));
            }
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(8.0))
                    .child(action_button(
                        "settings-removal-cancel",
                        t.get("settings.folders.removalCancel"),
                        ButtonKind::Secondary,
                        actions.cancel_removal.clone(),
                    ))
                    .child(action_button(
                        "settings-removal-confirm",
                        t.get("settings.folders.removalConfirm"),
                        ButtonKind::Danger,
                        actions.confirm_removal.clone(),
                    )),
            );
            let close = actions.cancel_removal.clone();
            rendered.push(
                modal
                    .render(move |window, cx| close(window, cx), body)
                    .into_any_element(),
            );
        }
        Overlay::Refusal => {
            let Some(refusal) = state.refusal.as_ref() else {
                return rendered;
            };
            let modal = Modal::new(
                "settings-refusal",
                t.get("scan.refusedTitle"),
                ModalSize::Narrow,
                state.modal_focus.clone(),
            );
            let body = div()
                .flex()
                .flex_col()
                .gap(px(9.6))
                .child(
                    div()
                        .whitespace_normal()
                        .text_size(theme::text_sm())
                        .line_height(px(19.5))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(refusal_sentence(refusal, &t))),
                )
                .child(div().flex().flex_row().justify_end().child(action_button(
                    "settings-refusal-close",
                    t.get("scan.refusedClose"),
                    ButtonKind::Primary,
                    actions.close_refusal.clone(),
                )));
            let close = actions.close_refusal.clone();
            rendered.push(
                modal
                    .render(move |window, cx| close(window, cx), body)
                    .into_any_element(),
            );
        }
    }

    rendered
}

/// One small secondary line of a modal body.
fn detail(text: String) -> impl IntoElement {
    div()
        .text_size(theme::text_xs())
        .text_color(theme::fg_muted())
        .child(SharedString::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_library_model::library::{CountedDocument, ScanFailure};
    use mirk_ui_model::screens::describe_covered_folder;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn spanish() -> Translate {
        Locale::Es.translate()
    }

    fn watched(id: i64, path: &str) -> WatchedFolder {
        WatchedFolder {
            id,
            path: path.to_string(),
            recursive: true,
            enabled: true,
        }
    }

    fn removal(documents: usize, kept: usize) -> FolderRemoval {
        FolderRemoval {
            folder: watched(1, "/lib/pdfs"),
            documents: (0..documents)
                .map(|index| format!("/lib/pdfs/{index}.pdf"))
                .collect(),
            kept: (0..kept)
                .map(|index| format!("/lib/inner/{index}.pdf"))
                .collect(),
        }
    }

    #[test]
    fn the_folders_card_states_an_error_first_then_its_message_then_the_list() {
        let t = english();
        let list = vec![watched(1, "/lib/pdfs")];
        assert_eq!(
            folders_body(None, Some("disk"), &t),
            FoldersBody::Error("Could not read the watched folders: disk".to_string())
        );
        // The error wins over a list that is still in hand.
        assert_eq!(
            folders_body(Some(&list), Some("disk"), &t),
            FoldersBody::Error("Could not read the watched folders: disk".to_string())
        );
        assert_eq!(
            folders_body(None, None, &t),
            FoldersBody::Message("Reading the folders the store has recorded…".to_string())
        );
        assert_eq!(
            folders_body(Some(&[]), None, &t),
            FoldersBody::Message(
                "No folder has been recorded yet. A scan records one.".to_string()
            )
        );
        assert_eq!(folders_body(Some(&list), None, &t), FoldersBody::List);
    }

    #[test]
    fn refuses_only_a_folder_a_watched_one_already_covers_and_names_the_tightest() {
        let folders = vec![watched(1, "/lib"), watched(2, "/lib/pdfs")];

        let same = refusal_for(&folders, "/lib/pdfs").expect("covered by itself");
        assert_eq!(same.covered.id, 2);
        assert_eq!(same.candidate, "/lib/pdfs");
        assert_eq!(
            refusal_sentence(&same, &english()),
            describe_covered_folder(&folders[1], "/lib/pdfs", &english())
        );
        assert_eq!(
            refusal_sentence(&same, &english()),
            "That folder is already watched, so it was not added."
        );

        let inner =
            refusal_for(&folders, "/lib/pdfs/novelas").expect("covered by the tighter watch");
        assert_eq!(inner.covered.id, 2);
        assert!(refusal_sentence(&inner, &spanish()).contains("está dentro de /lib/pdfs"));

        // A sibling sharing the string prefix is not inside the watch, and nothing covers an unrelated
        // path. (`/lib` would cover `/lib/pdfs-old` honestly, so this uses the single watch.)
        assert_eq!(
            refusal_for(&[watched(1, "/lib/pdfs")], "/lib/pdfs-old"),
            None
        );
        assert_eq!(refusal_for(&folders, "/music"), None);
        assert_eq!(refusal_for(&[], "/lib/pdfs"), None);
    }

    #[test]
    fn the_scan_status_names_the_subject_and_says_what_is_happening() {
        let t = english();
        let running = scan_status(true, "/lib/pdfs", &t);
        assert_eq!(running.line.as_deref(), Some("Scanning…"));
        assert_eq!(running.subject.as_deref(), Some("/lib/pdfs"));

        // A blank subject is not named beside "Scanning…".
        let running_blank = scan_status(true, "   ", &t);
        assert_eq!(running_blank.line.as_deref(), Some("Scanning…"));
        assert_eq!(running_blank.subject, None);

        let chosen = scan_status(false, "/lib/pdfs", &t);
        assert_eq!(chosen.line, None);
        assert_eq!(chosen.subject.as_deref(), Some("/lib/pdfs"));

        let empty = scan_status(false, "", &t);
        assert_eq!(empty.line.as_deref(), Some("No folder chosen yet."));
        assert_eq!(empty.subject, None);

        // Whitespace is not a chosen folder for the button, and the empty sentence is not shown
        // unless the field is literally empty — the screen's own rule.
        let blank = scan_status(false, "   ", &t);
        assert_eq!(blank.line, None);
        assert_eq!(blank.subject, None);
    }

    #[test]
    fn the_scan_waits_for_a_real_path_and_no_scan_already_running() {
        assert!(can_scan(false, "/lib/pdfs"));
        assert!(!can_scan(false, ""));
        assert!(!can_scan(false, "   "));
        assert!(!can_scan(true, "/lib/pdfs"));
    }

    #[test]
    fn a_cancelled_or_failed_folder_choice_leaves_the_field_as_it_was() {
        assert_eq!(folder_after_choice("/typed", Ok(None)), "/typed");
        assert_eq!(
            folder_after_choice("/typed", Err("no portal".to_string())),
            "/typed"
        );
        assert_eq!(
            folder_after_choice("", Ok(Some("/library/pdfs".to_string()))),
            "/library/pdfs",
            "a chosen folder becomes the field's value"
        );
    }

    #[test]
    fn the_removal_modal_states_only_the_rows_the_plan_justifies() {
        let t = english();
        let leaving = removal_dialog(&removal(7, 3), &t);
        assert_eq!(
            leaving.sentence,
            "7 documents of this folder leave your library."
        );
        assert!(leaving.kept);
        assert!(leaving.recover);

        let all_kept = removal_dialog(&removal(0, 3), &t);
        assert_eq!(
            all_kept.sentence,
            "Every document of this folder stays: another watched folder still covers it."
        );
        // Nothing leaves, so the kept line would only repeat the sentence, and no reading position is
        // involved.
        assert!(!all_kept.kept);
        assert!(!all_kept.recover);

        let none = removal_dialog(&removal(0, 0), &t);
        assert_eq!(
            none.sentence,
            "No document of this folder is in your library, so only the watch is removed."
        );
        assert!(!none.kept);
        assert!(!none.recover);

        let single = removal_dialog(&removal(1, 0), &t);
        assert_eq!(
            single.sentence,
            "1 document of this folder leaves your library."
        );
        assert!(!single.kept);
        assert!(single.recover);
    }

    #[test]
    fn the_removal_confirmation_wins_the_tie_with_the_refusal() {
        assert_eq!(overlay(false, false), Overlay::None);
        assert_eq!(overlay(true, false), Overlay::Removal);
        assert_eq!(overlay(false, true), Overlay::Refusal);
        assert_eq!(overlay(true, true), Overlay::Removal);
    }

    #[test]
    fn a_folder_row_states_its_reach_and_whether_its_watch_is_on_in_the_catalogue_words() {
        let t = english();
        let mut folder = watched(1, "/lib/pdfs");
        assert_eq!(
            scope_line(&folder, &t),
            "includes subfolders · watcher enabled"
        );

        folder.recursive = false;
        assert_eq!(scope_line(&folder, &t), "top level only · watcher enabled");

        folder.enabled = false;
        assert_eq!(scope_line(&folder, &t), "top level only · watcher disabled");

        folder.recursive = true;
        assert_eq!(
            scope_line(&folder, &t),
            "includes subfolders · watcher disabled"
        );

        // The Spanish row reads from the Spanish catalogue, not from a second sentence here.
        assert_eq!(
            scope_line(&watched(1, "/lib/pdfs"), &spanish()),
            "incluye subcarpetas · vigilancia activada"
        );
    }

    #[test]
    fn the_suggestions_card_offers_both_states_in_the_catalogue_words() {
        // T23: the two-state control names each state from the catalogue, in both languages, and the
        // card's own name and explanation are catalogue words rather than literals here.
        let en = english();
        let es = spanish();
        assert_eq!(suggestions_state_label(true, &en), "On");
        assert_eq!(suggestions_state_label(false, &en), "Off");
        assert_eq!(suggestions_state_label(true, &es), "Activadas");
        assert_eq!(suggestions_state_label(false, &es), "Desactivadas");
        for t in [&en, &es] {
            assert_ne!(
                t.get("settings.suggestions.heading"),
                "settings.suggestions.heading"
            );
            assert_ne!(
                t.get("settings.suggestions.hint"),
                "settings.suggestions.hint"
            );
        }
    }

    #[test]
    fn a_scan_report_is_rendered_with_the_models_own_sentences() {
        // The report shape the screen consumes, so a field rename in the model breaks here first.
        let report = ScanReport {
            root: "/lib/pdfs".to_string(),
            discovered: vec!["/lib/pdfs/a.pdf".to_string()],
            counted: vec![CountedDocument {
                path: "/lib/pdfs/a.pdf".to_string(),
                pages: 3,
                title: None,
                author: None,
            }],
            skipped: Vec::new(),
            failures: vec![ScanFailure {
                path: "/lib/pdfs/b.pdf".to_string(),
                reason: "the file is corrupt".to_string(),
                reason_code: Some("document-corrupt".to_string()),
            }],
        };
        let t = english();
        assert_eq!(
            describe_scan_summary(&report, &t),
            "Counted 1 of 1 PDFs in /lib/pdfs."
        );
        assert!(scan_failure_line(&report.failures[0], &t).starts_with("/lib/pdfs/b.pdf: "));
        assert!(scan_failure_line(&report.failures[0], &t).contains("damaged"));
    }
}
