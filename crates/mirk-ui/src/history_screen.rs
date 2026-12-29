//! Historial: the year heatmap calendar, the selected day's week strip and its day log (S1–S9).
//!
//! The screen is a projection of `mirk_ui_model::history`: it reads the current local year's facts
//! when the screen opens, paints the Monday-first year grid, and lets a click select a day whose
//! week and entries fill the panel below (windowed) or beside it (maximized). Nothing here writes to
//! the store; re-entering the screen takes a fresh snapshot.

use std::rc::Rc;

use gpui::{div, img, prelude::*, px, svg, AnyElement, FocusHandle, ObjectFit, SharedString};
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{display_title, LibraryEntry};
use mirk_store::{HistoryBackupInfo, Store};
use mirk_ui_model::history::{
    build_history, fetch_window_secs, format_day_stat, format_day_tooltip, format_empty_day_line,
    format_entry_meta, format_week_aria, format_week_heading, format_weekday_date, month_columns,
    month_short, week_dates, weekday_short, DayCell, DayEntry, DayEntryKind, History, LocalDate,
    LocalZone, SystemZone,
};
use mirk_ui_model::screens::{
    clear_dialog_parts, delete_dialog_parts, format_history_backup_counts,
    format_history_backup_date, history_notice_text, restore_dialog_parts, HistoryDialogParts,
    HistoryNotice, HistoryNoticeTone,
};
use mirk_ui_model::window::{screen_padding, WindowLayout};

use crate::actions::{ValueAction, WindowAction};
use crate::covers::CoverCache;
use crate::theme;

const THUMB_CUT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9" width="9" height="9"><path d="M0 0H9V9Z" fill="currentColor"/></svg>"##;

const ICON_DOTS: &[u8] = br##"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M12 5.5v.01M12 12v.01M12 18.5v.01\"/></svg>"##;
const ICON_ARCHIVE: &[u8] = br##"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"16\" height=\"16\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4 7.5h16v11.5q0 1.5-1.5 1.5h-13Q4 20.5 4 19Z\"/><path d=\"M3 4.5h18v3H3Zm6 6h6\"/></svg>"##;
const ICON_TRASH: &[u8] = br##"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"16\" height=\"16\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4 6.5h16M9 6.5V4h6v2.5m-8 0 .8 13q.1 1 1.2 1h6q1.1 0 1.2-1l.8-13M10 10.5v6m4-6v6\"/></svg>"##;
const ICON_CLOSE: &[u8] = include_bytes!("../assets/icons/close.svg");
const ICON_CHECK: &[u8] = br##"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"16\" height=\"16\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"m5 12.5 4.2 4.2L19 7\"/></svg>"##;
const ICON_ALERT: &[u8] = br##"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"16\" height=\"16\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M12 4.5 3.5 19.5h17ZM12 9v5m0 3v.1\"/></svg>"##;

/// The year's snapshot taken when the screen opened, plus the reader's selected day.
pub struct HistoryState {
    pub snapshot: Option<HistorySnapshot>,
    pub selected: LocalDate,
    pub error: Option<String>,
    /// Whether the header's options popover is open.
    pub menu_open: bool,
    /// The modal over Historial, if any.
    pub modal: Option<HistoryModal>,
    /// The backups the manager lists, newest first as the store returns them.
    pub backups: Vec<HistoryBackupInfo>,
    /// The inline success or error notice left by the last action.
    pub notice: Option<HistoryNotice>,
}

/// What one opening of Historial read: the local "today" and the aggregated year.
pub struct HistorySnapshot {
    pub today: LocalDate,
    pub history: History,
}

/// The modal currently over Historial.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HistoryModal {
    Manager,
    ClearConfirm,
    RestoreConfirm(HistoryBackupInfo),
    DeleteConfirm(HistoryBackupInfo),
}

/// One action in Historial's options menu. Future actions are rows above the divider.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistoryMenuAction {
    Backups,
    Clear,
}

/// One ordered entry of the options menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistoryMenuEntry {
    Item(HistoryMenuAction),
    Divider,
}

/// The options menu, ordered so future history actions sit above the divider and Clear stays last.
pub const HISTORY_MENU: [HistoryMenuEntry; 3] = [
    HistoryMenuEntry::Item(HistoryMenuAction::Backups),
    HistoryMenuEntry::Divider,
    HistoryMenuEntry::Item(HistoryMenuAction::Clear),
];

impl HistoryState {
    pub fn new() -> Self {
        Self {
            snapshot: None,
            selected: LocalDate {
                year: 1970,
                month: 1,
                day: 1,
            },
            error: None,
            menu_open: false,
            modal: None,
            backups: Vec::new(),
            notice: None,
        }
    }

    /// Takes a fresh snapshot of the current local year (S7) and selects today.
    pub fn open(&mut self, store: Option<&Store>, now_secs: i64) {
        self.menu_open = false;
        self.modal = None;
        self.backups.clear();
        self.notice = None;
        self.load_snapshot(store, now_secs, true);
    }

    /// Reloads the year snapshot after a clear, restore or delete, keeping the selected day when
    /// the year did not change.
    pub fn refresh(&mut self, store: Option<&Store>, now_secs: i64) {
        let previous_year = self.snapshot.as_ref().map(|value| value.history.year);
        let previous_selected = self.selected;
        self.load_snapshot(store, now_secs, false);
        let same_year = previous_year == self.snapshot.as_ref().map(|value| value.history.year);
        if same_year {
            self.selected = previous_selected;
        } else if let Some(snapshot) = self.snapshot.as_ref() {
            self.selected = snapshot.today;
        }
    }

    fn load_snapshot(&mut self, store: Option<&Store>, now_secs: i64, select_today: bool) {
        let zone = SystemZone;
        let today = zone.local_date(now_secs);
        let year = today.year;
        let (from_secs, to_secs) = fetch_window_secs(year);
        let (visits, reads, error) = match store {
            Some(store) => match commands::page_visits_between(store, from_secs, to_secs) {
                Ok(visits) => match commands::external_reads_between(store, from_secs, to_secs) {
                    Ok(reads) => (visits, reads, None),
                    Err(error) => {
                        eprintln!("the external readings could not be read: {error}");
                        (Vec::new(), Vec::new(), Some(error.to_string()))
                    }
                },
                Err(error) => {
                    eprintln!("the page visits could not be read: {error}");
                    (Vec::new(), Vec::new(), Some(error.to_string()))
                }
            },
            None => (
                Vec::new(),
                Vec::new(),
                Some("the store is not open".to_string()),
            ),
        };
        let history = build_history(year, today, &visits, &reads, &zone);
        self.snapshot = Some(HistorySnapshot { today, history });
        if select_today {
            self.selected = today;
        }
        self.error = error;
    }

    /// Selects one day for the week strip and day log.
    pub fn select(&mut self, date: LocalDate) {
        self.selected = date;
    }

    pub fn toggle_menu(&mut self) {
        self.menu_open = !self.menu_open;
    }

    pub fn close_menu(&mut self) {
        self.menu_open = false;
    }

    pub fn open_backups(&mut self, backups: Vec<HistoryBackupInfo>) {
        self.menu_open = false;
        self.backups = backups;
        self.modal = Some(HistoryModal::Manager);
        self.notice = None;
    }

    pub fn open_clear_confirm(&mut self) {
        self.menu_open = false;
        self.modal = Some(HistoryModal::ClearConfirm);
        self.notice = None;
    }

    pub fn open_restore_confirm(&mut self, id: &str) -> bool {
        self.menu_open = false;
        let Some(backup) = self.backups.iter().find(|backup| backup.id == id).cloned() else {
            return false;
        };
        self.modal = Some(HistoryModal::RestoreConfirm(backup));
        self.notice = None;
        true
    }

    pub fn open_delete_confirm(&mut self, id: &str) -> bool {
        self.menu_open = false;
        let Some(backup) = self.backups.iter().find(|backup| backup.id == id).cloned() else {
            return false;
        };
        self.modal = Some(HistoryModal::DeleteConfirm(backup));
        self.notice = None;
        true
    }

    /// Escape, the backdrop or Cancel: confirmations return to the manager; others close.
    pub fn cancel_modal(&mut self) {
        self.modal = match self.modal {
            Some(HistoryModal::RestoreConfirm(_)) | Some(HistoryModal::DeleteConfirm(_)) => {
                Some(HistoryModal::Manager)
            }
            _ => None,
        };
    }

    pub fn apply_clear_success(&mut self) {
        self.modal = None;
        self.menu_open = false;
        self.notice = Some(HistoryNotice::Cleared);
    }

    pub fn apply_restore_success(&mut self, skipped_documents: usize) {
        self.modal = None;
        self.menu_open = false;
        self.notice = Some(HistoryNotice::Restored { skipped_documents });
    }

    pub fn apply_delete_success(&mut self) {
        self.modal = Some(HistoryModal::Manager);
        self.menu_open = false;
        self.notice = Some(HistoryNotice::Deleted);
    }

    pub fn apply_failure(&mut self, notice: HistoryNotice) {
        self.modal = None;
        self.menu_open = false;
        self.notice = Some(notice);
    }

    pub fn set_backups(&mut self, backups: Vec<HistoryBackupInfo>) {
        self.backups = backups;
    }
}

impl Default for HistoryState {
    fn default() -> Self {
        Self::new()
    }
}

/// What Historial's controls do in the shell.
pub struct HistoryActions {
    pub select_day: ValueAction<LocalDate>,
    pub toggle_menu: WindowAction,
    pub close_menu: WindowAction,
    pub open_backups: WindowAction,
    pub ask_clear: WindowAction,
    pub ask_restore: ValueAction<String>,
    pub ask_delete: ValueAction<String>,
    pub confirm_clear: WindowAction,
    pub confirm_restore: WindowAction,
    pub confirm_delete: WindowAction,
    pub cancel_modal: WindowAction,
}

/// The shell state Historial draws from for a frame.
pub struct HistoryView<'a> {
    pub state: &'a HistoryState,
    pub entries: &'a [LibraryEntry],
    pub layout: WindowLayout,
    pub window_width: Option<f64>,
    pub t: Translate,
    pub covers: &'a CoverCache,
    pub actions: &'a HistoryActions,
    pub menu_focus: &'a FocusHandle,
}

/// The shell state and actions the history modal draws from for a frame.
pub struct HistoryModalView<'a> {
    pub state: &'a HistoryState,
    pub t: Translate,
    pub focus: &'a FocusHandle,
    pub actions: &'a HistoryActions,
}

/// Share of the content width the reading-week / day-log column takes when maximized.
const DAY_PANEL_SHARE: f32 = 0.28;
const DAY_PANEL_MIN: f32 = 380.0;
const DAY_PANEL_MAX: f32 = 560.0;
/// Space the layout keeps between the year calendar and the day column (S4 fills the rest).
const HISTORY_COLUMN_GAP: f32 = 40.0;

/// Renders Historial for the current snapshot.
pub fn render(view: HistoryView<'_>) -> AnyElement {
    let HistoryView {
        state,
        entries,
        layout,
        window_width,
        t,
        covers,
        actions,
        menu_focus,
    } = view;
    let mut root = div().relative().flex().flex_col().w_full().child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .w_full()
            .child(heading(t.get("history.heading")))
            .child(div().flex_none().w(px(32.0))),
    );

    if let Some(notice) = state.notice.as_ref() {
        root = root.child(notice_banner(notice, &t));
    }

    if let Some(error) = state.error.as_ref() {
        let message = t.with("history.error", &[("message", error)]);
        root = root.child(
            div()
                .mt(px(16.0))
                .text_size(theme::text_sm())
                .text_color(theme::danger())
                .child(SharedString::from(message)),
        );
        return root
            .child(options_menu(state, menu_focus, &t, actions))
            .into_any_element();
    }

    let Some(snapshot) = state.snapshot.as_ref() else {
        return root
            .child(options_menu(state, menu_focus, &t, actions))
            .into_any_element();
    };

    let wide = layout == WindowLayout::Auto;
    let available = calendar_available_width(layout, window_width);
    let panel_width = day_panel_width(history_content_width(layout, window_width));
    let calendar = calendar_section(
        &snapshot.history,
        state.selected,
        wide,
        available,
        &t,
        actions,
    );
    let panel = day_panel(
        &snapshot.history,
        snapshot.today,
        state.selected,
        entries,
        wide,
        covers,
        &t,
        actions,
    );

    if wide {
        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(HISTORY_COLUMN_GAP))
                .mt(px(22.0))
                .w_full()
                .min_w(px(0.0))
                .child(div().flex_1().min_w(px(0.0)).child(calendar))
                .child(
                    div()
                        .flex_none()
                        .w(px(panel_width))
                        .min_w(px(0.0))
                        .child(panel),
                ),
        );
    } else {
        root = root
            .child(div().mt(px(16.0)).child(calendar))
            .child(div().mt(px(22.0)).child(panel));
    }

    root.child(options_menu(state, menu_focus, &t, actions))
        .into_any_element()
}

fn options_menu(
    state: &HistoryState,
    focus: &FocusHandle,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let label = t.get("history.menu.aria");
    let tooltip_label = label.clone();
    let toggle = actions.toggle_menu.clone();
    let close_key = actions.close_menu.clone();
    let close_out = actions.close_menu.clone();
    let expanded = state.menu_open;
    let color = if expanded {
        theme::fg()
    } else {
        theme::fg_muted()
    };
    let mut trigger = div()
        .id("history-menu-trigger")
        .track_focus(focus)
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(theme::r_sm())
        .text_color(color)
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .role(gpui::Role::Button)
        .aria_label(SharedString::from(label.clone()))
        .aria_expanded(expanded)
        .tooltip(move |_window, cx| {
            cx.new(|_| HistoryTooltip {
                label: SharedString::from(tooltip_label.clone()),
            })
            .into()
        })
        .on_click(move |_event, window, cx| toggle(window, cx))
        .when(expanded, |button| button.bg(theme::surface_1()))
        .child(
            svg()
                .data(ICON_DOTS)
                .flex_none()
                .size(px(18.0))
                .text_color(color),
        );
    if expanded {
        trigger = trigger.on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                close_key(window, cx);
            }
        });
    }

    let mut wrapper = div()
        .id("history-menu")
        .absolute()
        .top(px(0.0))
        .right(px(0.0))
        .flex()
        .flex_col()
        .items_end()
        .child(trigger);

    if expanded {
        wrapper = wrapper.on_mouse_down_out(move |_event, window, cx| {
            cx.stop_propagation();
            close_out(window, cx);
        });
        let mut popover = div()
            .id("history-menu-popover")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w(px(236.0))
            .mt(px(8.0))
            .p(px(6.0))
            .rounded(theme::r_lg())
            .bg(theme::dialog_surface())
            .border_1()
            .border_color(theme::glass_border())
            .shadow(theme::modal_shadow())
            .occlude()
            .role(gpui::Role::Menu)
            .aria_label(SharedString::from(t.get("history.menu.aria")));
        for entry in HISTORY_MENU {
            popover = popover.child(match entry {
                HistoryMenuEntry::Divider => div()
                    .h(px(1.0))
                    .mx(px(2.0))
                    .my(px(4.0))
                    .bg(theme::line())
                    .into_any_element(),
                HistoryMenuEntry::Item(action) => menu_item(action, t, actions),
            });
        }
        wrapper = wrapper.child(popover);
    }

    wrapper.into_any_element()
}

fn menu_item(action: HistoryMenuAction, t: &Translate, actions: &HistoryActions) -> AnyElement {
    let (id, label_key, icon, danger, callback) = match action {
        HistoryMenuAction::Backups => (
            "history-menu-backups",
            "history.menu.backups",
            ICON_ARCHIVE,
            false,
            actions.open_backups.clone(),
        ),
        HistoryMenuAction::Clear => (
            "history-menu-clear",
            "history.menu.clear",
            ICON_TRASH,
            true,
            actions.ask_clear.clone(),
        ),
    };
    let label = t.get(label_key);
    let icon_color = if danger {
        theme::danger()
    } else {
        theme::fg_muted()
    };
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .h(px(36.0))
        .px(px(10.0))
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(if danger { theme::danger() } else { theme::fg() })
        .cursor_pointer()
        .role(gpui::Role::MenuItem)
        .aria_label(SharedString::from(label.clone()))
        .hover(move |style| {
            if danger {
                style.bg(theme::danger().alpha(0.12))
            } else {
                style.bg(theme::surface_2())
            }
        })
        .on_click(move |_event, window, cx| callback(window, cx))
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(16.0))
                .text_color(icon_color),
        )
        .child(SharedString::from(label))
        .into_any_element()
}

struct HistoryTooltip {
    label: SharedString,
}

impl gpui::Render for HistoryTooltip {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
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

fn notice_banner(notice: &HistoryNotice, t: &Translate) -> AnyElement {
    let parts = history_notice_text(notice, t);
    let (tone, icon, role) = match parts.tone {
        HistoryNoticeTone::Success => (theme::success(), ICON_CHECK, gpui::Role::Status),
        HistoryNoticeTone::Danger => (theme::danger(), ICON_ALERT, gpui::Role::Alert),
    };
    div()
        .id("history-notice")
        .role(role)
        .flex()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .w_full()
        .mt(px(12.0))
        .px(px(12.0))
        .py(px(11.0))
        .rounded(theme::r_md())
        .bg(tone.alpha(0.10))
        .border_1()
        .border_color(tone.alpha(0.26))
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(16.0))
                .mt(px(1.0))
                .text_color(tone),
        )
        .child(
            div()
                .text_size(theme::text_sm())
                .line_height(px(20.0))
                .text_color(theme::fg())
                .whitespace_normal()
                .child(SharedString::from(parts.text)),
        )
        .into_any_element()
}

/// Renders the history modal over the shell, or `None` when nothing is open.
pub fn history_modal(view: HistoryModalView<'_>) -> Option<AnyElement> {
    let HistoryModalView {
        state,
        t,
        focus,
        actions,
    } = view;
    let modal = state.modal.as_ref()?;
    let cancel = actions.cancel_modal.clone();
    let cancel_backdrop = cancel.clone();
    let cancel_key = cancel.clone();
    let focus = focus.clone();
    let confirm_only = !matches!(modal, HistoryModal::Manager);
    let (dialog_id, title, max_width, content): (&str, String, f32, AnyElement) = match modal {
        HistoryModal::Manager => (
            "history-backups-modal",
            t.get("history.backups.title"),
            600.0,
            manager_content(state, &t, actions),
        ),
        HistoryModal::ClearConfirm => (
            "history-clear-modal",
            clear_dialog_parts(&t).title,
            460.0,
            clear_confirm_content(&t, actions),
        ),
        HistoryModal::RestoreConfirm(backup) => {
            let date = format_history_backup_date(backup.created_at, &t);
            (
                "history-restore-modal",
                restore_dialog_parts(&date, &t).title,
                460.0,
                restore_confirm_content(&date, &t, actions),
            )
        }
        HistoryModal::DeleteConfirm(backup) => {
            let date = format_history_backup_date(backup.created_at, &t);
            (
                "history-delete-modal",
                delete_dialog_parts(&date, &t).title,
                460.0,
                delete_confirm_content(&date, &t, actions),
            )
        }
    };

    let dialog = div()
        .id(dialog_id)
        .track_focus(&focus)
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(max_width))
        .max_h(px(720.0))
        .overflow_hidden()
        .bg(theme::dialog_surface())
        .border_1()
        .border_color(theme::glass_border())
        .rounded(theme::r_lg())
        .shadow(theme::modal_shadow())
        .role(gpui::Role::Dialog)
        .aria_label(SharedString::from(title))
        .on_click(|_event, _window, cx| cx.stop_propagation())
        .on_key_down(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "escape" || (confirm_only && key == "enter") {
                cx.stop_propagation();
                cancel_key(window, cx);
            }
        })
        .child(content);

    Some(
        div()
            .id("history-modal-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(theme::modal_backdrop())
            .occlude()
            .on_click(move |_event, window, cx| {
                cx.stop_propagation();
                cancel_backdrop(window, cx);
            })
            .child(dialog)
            .into_any_element(),
    )
}

fn manager_content(state: &HistoryState, t: &Translate, actions: &HistoryActions) -> AnyElement {
    let close_aria = t.get("history.close");
    let close_head = actions.cancel_modal.clone();
    let close_foot = actions.cancel_modal.clone();
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .w_full()
        .flex_1()
        .min_h(px(0.0));

    body = body.child(
        div()
            .flex()
            .flex_row()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .line_height(px(22.0))
                            .font_weight(theme::weight_semibold())
                            .text_color(theme::fg())
                            .child(SharedString::from(t.get("history.backups.title"))),
                    )
                    .child(
                        div()
                            .mt(px(6.0))
                            .text_size(theme::text_sm())
                            .line_height(px(20.0))
                            .text_color(theme::fg_muted())
                            .whitespace_normal()
                            .child(SharedString::from(t.get("history.backups.subtitle"))),
                    ),
            )
            .child(close_icon_button(
                "history-backups-close",
                close_aria,
                close_head,
                30.0,
            )),
    );

    if let Some(notice) = state.notice.as_ref() {
        body = body.child(notice_banner(notice, t));
    }

    if state.backups.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .py(px(26.0))
                .border_t_1()
                .border_color(theme::line())
                .child(
                    div()
                        .text_size(theme::text_base())
                        .font_weight(theme::weight_medium())
                        .text_color(theme::fg())
                        .child(SharedString::from(t.get("history.backups.emptyTitle"))),
                )
                .child(
                    div()
                        .mt(px(6.0))
                        .text_size(theme::text_sm())
                        .line_height(px(20.0))
                        .text_color(theme::fg_muted())
                        .whitespace_normal()
                        .child(SharedString::from(t.get("history.backups.emptyBody"))),
                ),
        );
    } else {
        let total = state.backups.len();
        let mut list = div()
            .id("history-backup-list")
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .border_t_1()
            .border_color(theme::line());
        for (index, backup) in state.backups.iter().enumerate() {
            let restore = actions.ask_restore.clone();
            let delete = actions.ask_delete.clone();
            let restore_id = backup.id.clone();
            let delete_id = backup.id.clone();
            let restore_click: WindowAction =
                Rc::new(move |window, cx| restore(restore_id.clone(), window, cx));
            let delete_click: WindowAction =
                Rc::new(move |window, cx| delete(delete_id.clone(), window, cx));
            let last = index + 1 == total;
            let row = div()
                .id(SharedString::from(format!("history-backup-{}", backup.id)))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .w_full()
                .py(px(14.0))
                .when(!last, |row| row.border_b_1().border_color(theme::line()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(theme::text_sm())
                                .line_height(px(18.0))
                                .font_weight(theme::weight_medium())
                                .text_color(theme::fg())
                                .child(SharedString::from(format_history_backup_date(
                                    backup.created_at,
                                    t,
                                ))),
                        )
                        .child(
                            div()
                                .mt(px(4.0))
                                .text_size(theme::text_xs())
                                .line_height(px(16.0))
                                .text_color(theme::fg_muted())
                                .child(SharedString::from(format_history_backup_counts(backup, t))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .flex_none()
                        .child(secondary_button(
                            SharedString::from(format!("history-backup-restore-{}", backup.id)),
                            t.get("history.backups.restore"),
                            restore_click,
                        ))
                        .child(quiet_danger_button(
                            SharedString::from(format!("history-backup-delete-{}", backup.id)),
                            t.get("history.backups.delete"),
                            delete_click,
                        )),
                );
            list = list.child(row);
        }
        body = body.child(list);
    }

    body = body.child(
        div()
            .flex()
            .flex_row()
            .justify_end()
            .w_full()
            .child(secondary_button(
                SharedString::from("history-backups-close-footer"),
                t.get("history.close"),
                close_foot,
            )),
    );
    body.into_any_element()
}

fn clear_confirm_content(t: &Translate, actions: &HistoryActions) -> AnyElement {
    let parts = clear_dialog_parts(t);
    confirmation_content(
        "history-clear",
        parts,
        t,
        actions,
        danger_button(
            SharedString::from("history-clear-confirm"),
            t.get("history.clear.confirm"),
            actions.confirm_clear.clone(),
        ),
    )
}

fn restore_confirm_content(date: &str, t: &Translate, actions: &HistoryActions) -> AnyElement {
    let parts = restore_dialog_parts(date, t);
    confirmation_content(
        "history-restore",
        parts,
        t,
        actions,
        primary_button(
            SharedString::from("history-restore-confirm"),
            t.get("history.restore.confirm"),
            actions.confirm_restore.clone(),
        ),
    )
}

fn delete_confirm_content(date: &str, t: &Translate, actions: &HistoryActions) -> AnyElement {
    let parts = delete_dialog_parts(date, t);
    confirmation_content(
        "history-delete",
        parts,
        t,
        actions,
        danger_button(
            SharedString::from("history-delete-confirm"),
            t.get("history.delete.confirm"),
            actions.confirm_delete.clone(),
        ),
    )
}

fn confirmation_content(
    prefix: &'static str,
    parts: HistoryDialogParts,
    t: &Translate,
    actions: &HistoryActions,
    confirm_button: AnyElement,
) -> AnyElement {
    let close_aria = t.get("history.close");
    let close_action = actions.cancel_modal.clone();
    let cancel_action = actions.cancel_modal.clone();
    let mut footer = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .w_full();
    if let Some(hint) = parts.hint {
        footer = footer.child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(theme::text_xs())
                .text_color(theme::fg_subtle())
                .child(SharedString::from(hint)),
        );
    }
    footer = footer
        .child(cancel_button(
            SharedString::from(format!("{prefix}-cancel")),
            t.get("history.cancel"),
            cancel_action,
        ))
        .child(confirm_button);

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w_full()
        .child(dialog_header(
            parts.title,
            close_aria,
            close_action,
            format!("{prefix}-close"),
        ))
        .child(
            div()
                .text_size(theme::text_sm())
                .line_height(px(20.15))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(parts.body)),
        )
        .child(footer)
        .into_any_element()
}

fn dialog_header(
    title: String,
    close_label: String,
    close_action: WindowAction,
    close_id: String,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(14.0))
        .w_full()
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(16.0))
                .line_height(px(20.0))
                .font_weight(theme::weight_semibold())
                .text_color(theme::fg())
                .whitespace_normal()
                .child(SharedString::from(title)),
        )
        .child(close_icon_button(close_id, close_label, close_action, 28.0))
        .into_any_element()
}

fn close_icon_button(
    id: impl Into<SharedString>,
    label: String,
    action: WindowAction,
    size: f32,
) -> AnyElement {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()).text_color(theme::fg()))
        .aria_label(SharedString::from(label))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(
            svg()
                .data(ICON_CLOSE)
                .flex_none()
                .size(px(if size >= 30.0 { 16.0 } else { 15.0 }))
                .text_color(theme::fg_muted()),
        )
        .into_any_element()
}

fn secondary_button(id: SharedString, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px(px(12.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_sm())
        .bg(theme::surface_1())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::surface_2())
                .border_color(theme::line_strong())
        })
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn cancel_button(id: SharedString, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px(px(12.0))
        .border_1()
        .border_color(theme::line_focus())
        .rounded(theme::r_sm())
        .bg(theme::surface())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::fg())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_2()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn quiet_danger_button(id: SharedString, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px(px(12.0))
        .rounded(theme::r_sm())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::danger())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(theme::danger().alpha(0.12)))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn danger_button(id: SharedString, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px(px(12.0))
        .border_1()
        .border_color(theme::danger().alpha(0.30))
        .rounded(theme::r_sm())
        .bg(theme::danger().alpha(0.12))
        .text_size(theme::text_sm())
        .font_weight(theme::weight_medium())
        .text_color(theme::danger())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(theme::danger().alpha(0.20))
                .border_color(theme::danger().alpha(0.45))
        })
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn primary_button(id: SharedString, label: String, action: WindowAction) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px(px(12.0))
        .border_1()
        .border_color(theme::fg())
        .rounded(theme::r_sm())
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
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
        .into_any_element()
}

fn heading(label: String) -> impl IntoElement {
    div()
        .font_family(theme::FONT_DISPLAY)
        .font_weight(theme::weight_regular())
        .text_size(theme::display())
        .line_height(px(33.0))
        .text_color(theme::fg())
        .child(SharedString::from(label))
}

fn history_content_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let wide = layout == WindowLayout::Auto;
    let base = window_width
        .unwrap_or(if wide { 1440.0 } else { 634.0 })
        .max(0.0) as f32;
    let padding = screen_padding(layout) as f32;
    (base - theme::RAIL_WIDTH - 2.0 * padding).max(0.0)
}

fn day_panel_width(content: f32) -> f32 {
    (content * DAY_PANEL_SHARE).clamp(DAY_PANEL_MIN, DAY_PANEL_MAX)
}

fn calendar_available_width(layout: WindowLayout, window_width: Option<f64>) -> f32 {
    let content = history_content_width(layout, window_width);
    if layout == WindowLayout::Auto {
        (content - day_panel_width(content) - HISTORY_COLUMN_GAP).max(0.0)
    } else {
        content
    }
}

struct CalendarMetrics {
    cell: f32,
    gap: f32,
    label_w: f32,
    col_gap: f32,
    month_font: f32,
    weekday_font: f32,
    month_row_h: f32,
    row_gap: f32,
}

fn calendar_metrics(wide: bool, weeks: usize, available: f32) -> CalendarMetrics {
    // Whole logical pixels on purpose: GPUI rounds a fractional column gap down (1.5 renders as
    // 1 px, which left the 53-column grid 26 px short of its column). Keep cell + gap pitch.
    let gap = if wide { 3.0 } else { 2.0 };
    let label_w = if wide { 26.0 } else { 18.0 };
    let col_gap = 6.0;
    let count = weeks.max(1) as f32;
    let spare = (available - label_w - col_gap - (count - 1.0) * gap).max(0.0);
    // The grid grows to occupy the whole column at every width: maximized beside the day panel,
    // and the narrow layout too (S4 fills the space; only the 3 px floor stops a collapse).
    let cell = (spare / count).max(3.0);
    CalendarMetrics {
        cell,
        gap,
        label_w,
        col_gap,
        month_font: if wide { 11.0 } else { 10.0 },
        weekday_font: if wide { 10.0 } else { 9.0 },
        month_row_h: if wide { 14.0 } else { 12.0 },
        row_gap: if wide { 5.0 } else { 4.0 },
    }
}

fn heat_color(level: u8) -> gpui::Rgba {
    match level {
        1 => theme::heat_1(),
        2 => theme::heat_2(),
        3 => theme::heat_3(),
        _ => theme::heat_4(),
    }
}

fn swatch(level: u8, external: bool, size: f32) -> impl IntoElement {
    let base = div().flex_none().size(px(size)).rounded(px(2.0));
    if external {
        base.bg(theme::surface_1())
            .border_1()
            .border_color(theme::brand_mid())
    } else if level == 0 {
        base.bg(theme::surface_1())
            .border_1()
            .border_color(theme::line())
    } else {
        base.bg(heat_color(level))
    }
}

fn calendar_section(
    history: &History,
    selected: LocalDate,
    wide: bool,
    available: f32,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let metrics = calendar_metrics(wide, history.weeks.len(), available);
    let grid_width = history.weeks.len() as f32 * metrics.cell
        + (history.weeks.len().saturating_sub(1)) as f32 * metrics.gap;

    let year_text = t
        .with("history.year", &[("year", &history.year.to_string())])
        .to_uppercase();
    let legend_font = if wide { theme::text_xs() } else { px(10.0) };
    let swatch_size = if wide { 10.0 } else { 9.0 };

    let mut legend = div()
        .id("history-legend")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(if wide { 6.0 } else { 5.0 }))
        .text_size(legend_font)
        .text_color(theme::fg_muted())
        .aria_label(SharedString::from(t.get("history.legend.aria")))
        .child(SharedString::from(t.get("history.legend.less")));
    for level in 0..=4 {
        legend = legend.child(swatch(level, false, swatch_size));
    }
    legend = legend
        .child(SharedString::from(t.get("history.legend.more")))
        .child(div().flex_none().w(px(if wide { 10.0 } else { 6.0 })))
        .child(swatch(0, true, swatch_size))
        .child(SharedString::from(t.get("history.readElsewhere")));

    let head = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .mb(px(if wide { 14.0 } else { 12.0 }))
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(year_text)),
        )
        .child(legend);

    let mut months = div()
        .relative()
        .flex_none()
        .w(px(grid_width))
        .h(px(metrics.month_row_h))
        .text_size(px(metrics.month_font))
        .line_height(px(metrics.month_row_h))
        .text_color(theme::fg_muted());
    for (month, column) in month_columns(history.year) {
        let left = column as f32 * (metrics.cell + metrics.gap);
        months = months.child(
            div()
                .absolute()
                .left(px(left))
                .top(px(0.0))
                .whitespace_nowrap()
                .child(SharedString::from(month_short(month, t))),
        );
    }
    let top_row = div()
        .flex()
        .flex_row()
        .items_start()
        .child(div().flex_none().w(px(metrics.label_w)))
        .child(div().ml(px(metrics.col_gap)).flex_none().child(months));

    let mut weekdays = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(metrics.gap))
        .w(px(metrics.label_w));
    for row in 0..7 {
        let label = if row == 0 || row == 2 || row == 4 {
            weekday_short(row, t)
        } else {
            String::new()
        };
        weekdays = weekdays.child(
            div()
                .w(px(metrics.label_w))
                .h(px(metrics.cell))
                .line_height(px(metrics.cell))
                .text_right()
                .text_size(px(metrics.weekday_font))
                .text_color(theme::fg_subtle())
                .whitespace_nowrap()
                .child(SharedString::from(label)),
        );
    }

    let mut weeks_row = div()
        .id("history-calendar-days")
        .flex()
        .flex_row()
        .items_start()
        .gap(px(metrics.gap))
        .w(px(grid_width))
        .aria_label(SharedString::from(t.with(
            "history.calendar.aria",
            &[("year", &history.year.to_string())],
        )));
    for week in &history.weeks {
        // Each week column shares the row's fixed grid width instead of summing its own rounded
        // cell widths: on a 1x screen a fractional cell (e.g. 7.585 px) rounds every column up and
        // the row overflows its container.
        let mut column = div()
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(metrics.gap));
        for slot in week.days {
            column = column.child(match slot {
                Some(day) => day_cell(day, selected, &metrics, t, actions),
                None => empty_slot(&metrics),
            });
        }
        weeks_row = weeks_row.child(column);
    }

    let body = div()
        .flex()
        .flex_row()
        .items_start()
        .child(weekdays)
        .child(div().ml(px(metrics.col_gap)).flex_none().child(weeks_row));

    let mut section = div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .child(head)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(metrics.row_gap))
                .child(top_row)
                .child(body),
        );

    if !history.has_readings() {
        section = section.child(
            div()
                .mt(px(10.0))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(t.get("history.emptyYear"))),
        );
    }

    section.into_any_element()
}

/// A day after today is not drawn: only days already reached appear as cells of the year grid.
fn empty_slot(metrics: &CalendarMetrics) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(px(metrics.cell))
        .rounded(px(2.0))
        .into_any_element()
}

fn day_cell(
    day: DayCell,
    selected: LocalDate,
    metrics: &CalendarMetrics,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    if day.future {
        return empty_slot(metrics);
    }

    let tip = format_day_tooltip(&day, t);
    let aria = tip.clone();
    let id = format!(
        "history-day-{}-{}-{}",
        day.date.year, day.date.month, day.date.day
    );
    let mut cell = div()
        .id(SharedString::from(id))
        .flex_none()
        .w_full()
        .h(px(metrics.cell))
        .rounded(px(2.0))
        .cursor_pointer();

    if day.external_only {
        cell = cell
            .bg(theme::surface_1())
            .border_1()
            .border_color(theme::brand_mid());
    } else if day.level == 0 {
        cell = cell
            .bg(theme::surface_1())
            .border_1()
            .border_color(theme::line());
    } else {
        cell = cell.bg(heat_color(day.level));
    }
    if day.date == selected {
        cell = cell.border_2().border_color(theme::fg());
    }

    let select = actions.select_day.clone();
    let date = day.date;
    cell.aria_label(SharedString::from(aria))
        .aria_selected(day.date == selected)
        .tooltip(move |_window, cx| {
            cx.new(|_| DayTooltip {
                label: SharedString::from(tip.clone()),
            })
            .into()
        })
        .on_click(move |_event, window, cx| select(date, window, cx))
        .into_any_element()
}

struct DayTooltip {
    label: SharedString,
}

impl gpui::Render for DayTooltip {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(theme::r_sm())
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::canvas())
            .text_size(theme::text_xs())
            .line_height(px(14.3))
            .text_color(theme::fg())
            .whitespace_nowrap()
            .child(self.label.clone())
    }
}

fn week_strip(
    selected: LocalDate,
    today: LocalDate,
    history_year: i32,
    wide: bool,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let week = week_dates(selected);
    let mut strip = div()
        .id("history-week-strip")
        .flex()
        .flex_row()
        .gap(px(4.0))
        .w_full()
        .mb(px(if wide { 16.0 } else { 14.0 }))
        .aria_label(SharedString::from(format_week_aria(selected, t)));

    for (index, date) in week.into_iter().enumerate() {
        let is_selected = date == selected;
        let clickable = date <= today && date.year == history_year;
        let label = format_weekday_date(date, t);
        let mut button = div()
            .id(SharedString::from(format!(
                "history-week-{}-{}-{}",
                date.year, date.month, date.day
            )))
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .items_center()
            .gap(px(2.0))
            .pt(px(if wide { 8.0 } else { 7.0 }))
            .pb(px(if wide { 7.0 } else { 6.0 }))
            .rounded(theme::r_sm())
            .border_1()
            .border_color(if is_selected {
                theme::line_strong()
            } else {
                theme::line_strong().alpha(0.0)
            })
            .bg(if is_selected {
                theme::brand_mid_soft()
            } else {
                theme::brand_mid_soft().alpha(0.0)
            })
            .aria_label(SharedString::from(label))
            .aria_selected(is_selected);

        if clickable && !is_selected {
            button = button
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()));
        }
        if clickable {
            let select = actions.select_day.clone();
            button = button.on_click(move |_event, window, cx| select(date, window, cx));
        }

        let numeral_color = theme::fg();
        strip = strip.child(
            button
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme::fg_muted())
                        .child(SharedString::from(weekday_short(index, t).to_uppercase())),
                )
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .text_color(numeral_color)
                        .child(SharedString::from(date.day.to_string())),
                ),
        );
    }

    strip.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn day_panel(
    history: &History,
    today: LocalDate,
    selected: LocalDate,
    entries: &[LibraryEntry],
    wide: bool,
    covers: &CoverCache,
    t: &Translate,
    actions: &HistoryActions,
) -> AnyElement {
    let log = history.day_log(selected);
    let mut panel = div().flex().flex_col().w_full().min_w(px(0.0));
    panel = if wide {
        panel
            .border_l_1()
            .border_color(theme::line())
            .pl(px(30.0))
            .pt(px(2.0))
    } else {
        panel.pt(px(18.0)).border_t_1().border_color(theme::line())
    };

    let section_head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .mb(px(12.0))
        .child(
            div()
                .text_size(theme::text_xs())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(
                    format_week_heading(selected, t).to_uppercase(),
                )),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme::line()));

    panel = panel.child(section_head).child(week_strip(
        selected,
        today,
        history.year,
        wide,
        t,
        actions,
    ));

    let log_head = div()
        .flex()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(px(12.0))
        .w_full()
        .pb(px(8.0))
        .border_b_1()
        .border_color(theme::line())
        .child(
            div()
                .text_size(theme::text_sm())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg())
                .child(SharedString::from(format_weekday_date(selected, t))),
        )
        .child(
            div()
                .text_size(theme::text_xs())
                .text_color(theme::fg_muted())
                .child(SharedString::from(format_day_stat(&log, t))),
        );
    panel = panel.child(log_head);

    if log.entries.is_empty() {
        panel = panel.child(
            div()
                .mt(px(10.0))
                .text_size(theme::text_sm())
                .text_color(theme::fg_muted())
                .child(SharedString::from(format_empty_day_line(selected, t))),
        );
    } else {
        let mut list = div().flex().flex_col().w_full();
        for (index, entry) in log.entries.iter().enumerate() {
            let Some(document) = entries
                .iter()
                .find(|candidate| candidate.id == entry.doc_id)
            else {
                continue;
            };
            list = list.child(day_entry_row(
                document, index, entry, selected, wide, covers, t,
            ));
        }
        panel = panel.child(list);
    }

    panel.into_any_element()
}

fn day_entry_row(
    document: &LibraryEntry,
    index: usize,
    entry: &DayEntry,
    date: LocalDate,
    wide: bool,
    covers: &CoverCache,
    t: &Translate,
) -> AnyElement {
    let title = display_title(document).to_string();
    let meta = match entry.kind {
        DayEntryKind::Native { pages } => div()
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .child(SharedString::from(format_entry_meta(date, pages, t))),
        DayEntryKind::External => div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .child(
                div()
                    .flex_none()
                    .size(px(9.0))
                    .rounded(px(2.0))
                    .border_1()
                    .border_color(theme::brand_mid()),
            )
            .child(SharedString::from(t.get("history.readElsewhere"))),
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .py(px(if wide { 12.0 } else { 11.0 }))
        .border_b_1()
        .border_color(theme::line())
        .child(entry_thumb(
            document,
            index,
            entry.is_external(),
            wide,
            covers,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .line_height(px(16.9))
                        .text_color(theme::fg())
                        .child(SharedString::from(title)),
                )
                .child(meta),
        )
        .into_any_element()
}

fn entry_thumb(
    document: &LibraryEntry,
    index: usize,
    external: bool,
    wide: bool,
    covers: &CoverCache,
) -> AnyElement {
    let width = if wide { 30.0 } else { 28.0 };
    let height = if wide { 44.0 } else { 40.0 };
    let cut = if wide { 9.0 } else { 8.0 };
    let cover_path = covers.path(document);
    let has_cover = cover_path.is_some();
    let tone = if external { 2 } else { index % 3 };
    let (fallback_bg, fallback_fg) = match tone {
        0 => (theme::surface_2(), theme::fg()),
        1 => (theme::surface_1(), theme::fg_muted()),
        _ => (theme::surface(), theme::fg_subtle()),
    };

    let inner: AnyElement = match cover_path {
        Some(path) => img(path)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => {
            let title = display_title(document);
            let letter = title
                .chars()
                .find(|character| !character.is_whitespace())
                .map(|character| character.to_uppercase().to_string())
                .unwrap_or_default();
            div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .font_family(theme::FONT_DISPLAY)
                .text_size(px(if wide { 17.0 } else { 16.0 }))
                .line_height(px(if wide { 19.0 } else { 18.0 }))
                .text_color(fallback_fg)
                .child(SharedString::from(letter))
                .into_any_element()
        }
    };

    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .bg(if has_cover {
            theme::surface_1()
        } else {
            fallback_bg
        })
        .child(inner)
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .border_1()
                .border_color(theme::line()),
        )
        .child(
            div().absolute().top(px(0.0)).right(px(0.0)).child(
                svg()
                    .data(THUMB_CUT)
                    .size(px(cut))
                    .text_color(theme::canvas()),
            ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_store_selects_today_and_moving_selection_keeps_the_snapshot() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = HistoryState::new();
        state.open(Some(&store), 1_782_000_000);
        assert!(state.error.is_none());
        let snapshot = state.snapshot.as_ref().expect("snapshot taken");
        assert_eq!(snapshot.history.year, 2026);
        assert_eq!(state.selected, snapshot.today);
        assert!(!snapshot.history.has_readings());

        let other = LocalDate {
            year: 2026,
            month: 1,
            day: 15,
        };
        state.select(other);
        assert_eq!(state.selected, other);
        assert_eq!(
            state.snapshot.as_ref().map(|value| value.history.year),
            Some(2026)
        );
    }

    #[test]
    fn maximized_calendar_fills_its_column_beside_the_wider_day_panel() {
        let available = calendar_available_width(WindowLayout::Auto, Some(1832.0));
        let metrics = calendar_metrics(true, 53, available);
        let used = metrics.label_w + metrics.col_gap + 53.0 * metrics.cell + 52.0 * metrics.gap;
        assert!(
            (available - used).abs() < 0.01,
            "used {used} vs {available}"
        );
        assert!(
            metrics.cell > 13.0,
            "cells grow on a wide window: {}",
            metrics.cell
        );
        let content = history_content_width(WindowLayout::Auto, Some(1832.0));
        let panel = day_panel_width(content);
        assert!(
            panel > 380.0 && panel <= DAY_PANEL_MAX,
            "the day panel takes a share of a wide window: {panel}"
        );
        assert_eq!(day_panel_width(100.0), 380.0);
        assert_eq!(day_panel_width(100_000.0), 560.0);

        let small = calendar_available_width(WindowLayout::Auto, Some(1280.0));
        let small_metrics = calendar_metrics(true, 54, small);
        let small_used = small_metrics.label_w
            + small_metrics.col_gap
            + 54.0 * small_metrics.cell
            + 53.0 * small_metrics.gap;
        assert!(small_used <= small + 0.01);
    }

    #[test]
    fn windowed_calendar_fills_every_available_width() {
        for width in [634.0, 900.0] {
            let available = calendar_available_width(WindowLayout::Columns3, Some(width));
            let metrics = calendar_metrics(false, 53, available);
            let used = metrics.label_w + metrics.col_gap + 53.0 * metrics.cell + 52.0 * metrics.gap;
            assert!(
                (available - used).abs() < 0.01,
                "width {width}: used {used} vs {available}"
            );
            assert!(metrics.gap >= 2.0, "width {width}: {}", metrics.gap);
            assert!(
                metrics.cell >= 7.5,
                "width {width}: cells stay near the board size: {}",
                metrics.cell
            );
        }
    }

    #[test]
    fn opening_without_a_store_reports_the_failure_instead_of_claiming_an_empty_year() {
        let mut state = HistoryState::new();
        state.open(None, 1_782_000_000);
        assert!(state.error.is_some());
        assert!(state.snapshot.is_some());
    }

    fn backup(id: &str, created_at: i64) -> HistoryBackupInfo {
        HistoryBackupInfo {
            id: id.to_string(),
            created_at,
            document_count: 2,
            session_count: 3,
            visit_count: 4,
            external_reading_count: 1,
        }
    }

    #[test]
    fn the_options_menu_is_extensible_above_the_divider_and_closes_on_choice() {
        let items: Vec<HistoryMenuAction> = HISTORY_MENU
            .iter()
            .filter_map(|entry| match entry {
                HistoryMenuEntry::Item(action) => Some(*action),
                HistoryMenuEntry::Divider => None,
            })
            .collect();
        assert_eq!(
            items,
            vec![HistoryMenuAction::Backups, HistoryMenuAction::Clear]
        );
        let divider = HISTORY_MENU
            .iter()
            .position(|entry| matches!(entry, HistoryMenuEntry::Divider))
            .expect("a divider separates future rows from Clear");
        assert_eq!(
            HISTORY_MENU[divider - 1],
            HistoryMenuEntry::Item(HistoryMenuAction::Backups)
        );
        assert_eq!(
            HISTORY_MENU[divider + 1],
            HistoryMenuEntry::Item(HistoryMenuAction::Clear)
        );

        let mut state = HistoryState::new();
        state.toggle_menu();
        assert!(state.menu_open);
        state.open_backups(vec![backup("new", 200), backup("old", 100)]);
        assert!(!state.menu_open);
        assert_eq!(state.modal, Some(HistoryModal::Manager));
        assert_eq!(state.backups.len(), 2);
        assert_eq!(state.notice, None);

        state.open_clear_confirm();
        assert!(!state.menu_open);
        assert_eq!(state.modal, Some(HistoryModal::ClearConfirm));
        state.cancel_modal();
        assert_eq!(state.modal, None);
    }

    #[test]
    fn confirmations_cancel_back_to_the_manager_and_success_updates_notices() {
        let mut state = HistoryState::new();
        state.open_backups(vec![backup("new", 200), backup("old", 100)]);
        assert!(!state.open_restore_confirm("missing"));
        assert!(state.open_restore_confirm("old"));
        assert_eq!(
            state.modal,
            Some(HistoryModal::RestoreConfirm(backup("old", 100)))
        );
        state.cancel_modal();
        assert_eq!(state.modal, Some(HistoryModal::Manager));

        assert!(state.open_delete_confirm("new"));
        assert_eq!(
            state.modal,
            Some(HistoryModal::DeleteConfirm(backup("new", 200)))
        );
        state.cancel_modal();
        assert_eq!(state.modal, Some(HistoryModal::Manager));

        state.apply_restore_success(2);
        assert_eq!(state.modal, None);
        assert_eq!(
            state.notice,
            Some(HistoryNotice::Restored {
                skipped_documents: 2
            })
        );

        state.open_backups(vec![backup("new", 200)]);
        state.apply_delete_success();
        assert_eq!(state.modal, Some(HistoryModal::Manager));
        assert_eq!(state.notice, Some(HistoryNotice::Deleted));

        state.apply_clear_success();
        assert_eq!(state.modal, None);
        assert_eq!(state.notice, Some(HistoryNotice::Cleared));

        state.apply_failure(HistoryNotice::RestoreFailed);
        assert_eq!(state.modal, None);
        assert_eq!(state.notice, Some(HistoryNotice::RestoreFailed));
        assert!(!matches!(
            state.notice,
            Some(HistoryNotice::Restored { .. } | HistoryNotice::Cleared)
        ));
    }

    #[test]
    fn refreshing_after_an_action_keeps_the_selected_day_in_the_same_year() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = HistoryState::new();
        state.open(Some(&store), 1_782_000_000);
        let chosen = LocalDate {
            year: 2026,
            month: 2,
            day: 3,
        };
        state.select(chosen);
        state.refresh(Some(&store), 1_782_000_100);
        assert_eq!(state.selected, chosen);
    }
}
