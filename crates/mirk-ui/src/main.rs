//! The mirk desktop application: one GPUI window over the same Rust core the Tauri shell used.
//!
//! The composition root owns the window, the stored layout and the shell's own state. Everything a
//! screen decides lives in modules with no window in them, so the decisions can be tested without a
//! display — the rule the Svelte interface already followed, kept.

mod actions;
mod book_card;
mod book_grid;
#[cfg(test)]
mod capture;
mod category_screen;
mod covers;
mod dialogs;
mod document_editor;
mod folder_scan;
mod history_screen;
mod home_screen;
mod library_screen;
mod modal;
mod navbar;
mod onboarding;
mod packaging;
mod platform;
mod popover;
mod reader;
mod reconcile;
mod services;
mod settings_app_screen;
mod settings_library_screen;
mod settings_screen;
mod state;
mod text_input;
mod theme;
mod tray;
mod updater;
mod whats_new;
mod window_bar;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::*, px, size, AnyElement, App, Bounds, Context, Div, FocusHandle, QuitMode,
    ScrollHandle, Task, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowDecorations,
    WindowOptions,
};
use gpui_platform::application;
use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{
    current_unix_seconds, library_authors, FailureReason, LibraryEntry, SortKey,
    LIBRARY_REFRESH_MS, SORT_KEYS,
};
use mirk_store::Store;
use mirk_ui_model::history::LocalDate;
use mirk_ui_model::screens::{HistoryNotice, Screen, View};
use mirk_ui_model::update::{checked, installing, UpdateState};
use mirk_ui_model::window::{screen_padding, ReaderFit, WindowLayout, DEFAULT_WINDOW_LAYOUT};

use crate::actions::{NavigateAction, StrAction};
use crate::book_card::CardAction;
use crate::covers::{CoverCache, CoverRequest};
use crate::document_editor::{Editor, EditorActions};
use crate::history_screen::HistoryModal;
use crate::library_screen::{LibraryActions, LibraryState, SelectKind, WindowAction};
use crate::popover::PopoverKey;
use crate::reconcile::ReconcileDebounce;
use crate::state::AppState;
use crate::text_input::{
    FieldImeOp, FieldKey, FieldKeyAction, FieldLink, FieldPointer, FieldPointerAction,
    FieldSnapshot,
};
/// The application identifier the desktop entry and the Wayland/X11 window share (T20, S2).
///
/// `mirk.desktop` installs itself under this basename with `StartupWMClass=mirk`, so the dock and
/// alt-tab group the window with the installed entry and draw its icon and "Mirk" name.
pub(crate) const APP_ID: &str = "mirk";

/// The application identifier a debug build presents to the desktop instead.
///
/// A development run is not the installed package: it must not resolve `mirk.desktop` or the
/// installed `mirk` icons. `scripts/install-dev-desktop.sh` registers `mirk-dev.desktop` for this
/// id, so both applications stay separate in the dock and neither shadows the other.
pub(crate) const DEV_APP_ID: &str = "mirk-dev";

/// The app id for a build: release packages use `mirk`, development builds use `mirk-dev`.
pub(crate) fn app_id(debug_build: bool) -> &'static str {
    if debug_build {
        DEV_APP_ID
    } else {
        APP_ID
    }
}

/// The product name the desktop entry and the window title carry (T20, S2).
const APP_NAME: &str = "Mirk";

/// How often the window's real shape is compared with the stored layout (S2, T12).
///
/// One second, as the Tauri shell's own loop ran, and two consecutive disagreeing ticks are needed
/// before anything is done — see [`ReconcileDebounce`] for why both numbers are what they are.
const RECONCILE_INTERVAL: Duration = Duration::from_secs(1);

/// The screen the tray's settings entry asks for, as `mirk-ui-model`'s own vocabulary spells it (R12).
const TRAY_SETTINGS_SCREEN: &str = "settings";

/// The one window's root view.
pub struct Shell {
    /// The shell's own state, loaded from the store and refreshed on the interval.
    state: AppState,
    /// The latest offered update waiting for the install control (T12B); cleared by a new check.
    pending_update: Option<updater::OfferedUpdate>,
    /// The opened store, or `None` when opening it failed (the failure lives in the state as a screen).
    store: Option<Store>,
    /// The data directory beside the database, when it can be resolved; the covers live inside it.
    data_directory: Option<PathBuf>,
    /// The covers directory and the requests the last frame recorded, shared by every screen (T12).
    covers: CoverCache,
    /// Biblioteca's own controls: the query, the author, the order and the loaded batches.
    library: LibraryState,
    /// Historial's snapshot and selected day, refreshed when the screen opens.
    history: history_screen::HistoryState,
    /// Historial's options-menu focus handle, so Escape reaches the open popover.
    history_menu_focus: FocusHandle,
    /// Historial's modal focus handle, focused whenever a dialog opens.
    history_modal_focus: FocusHandle,
    /// The "What's new" modal's focus handle, focused when the modal first appears.
    whats_new_focus: FocusHandle,
    /// Whether the "What's new" modal already claimed focus for this appearance.
    whats_new_focus_claimed: bool,
    /// Ajustes → Biblioteca's own controls, the scan's outcome and the confirmations it opens.
    settings_library: settings_library_screen::SettingsLibraryState,
    /// The open document editor, one dialog for the whole window (BookGrid's own editor).
    editor: Option<Editor>,
    /// The shell's one scrolling container, so changing filters or layout can return to the top (L73).
    screen_scroller: ScrollHandle,
    /// The open document's reader, or `None` while no document has the window (T10C).
    reader: Option<reader::Reader>,
    /// Whether the window is visible and focused, as the reading session counts it.
    window_visible_active: bool,
    /// The quiet-period timer task for the open reader's page recorder.
    reader_timer: Option<Task<()>>,
    /// The deadline `reader_timer` is waiting for.
    reader_timer_deadline: Option<Instant>,
    /// The fifteen-second refresh loop, kept alive with the window.
    _refresh_task: Task<()>,
    /// The layout reconcile loop, kept alive with the window.
    _reconcile_task: Task<()>,
    /// The first-run onboarding flow while it owns the window, or `None` once done or skipped.
    onboarding: Option<onboarding::Onboarding>,
    /// The reusable background folder scan service (T7).
    folder_scan: folder_scan::FolderScan,
}

/// One choice an open Biblioteca selector can land on with Enter (T15).
#[derive(Clone, PartialEq, Eq, Debug)]
enum SelectChoice {
    /// One author's name, or "all".
    Author(String),
    /// One order the listing can take.
    Sort(SortKey),
}

/// What the update worker sends back to the window while it runs (T12B).
enum InstallEvent {
    /// The downloaded share of the announced total, or `None` when the total is unknown.
    Progress(Option<u32>),
    /// The new copy is installed and has been started; the window can quit into it.
    Restarting,
    /// The download, verification or install failed; the state carries the catalogue code.
    Failed(updater::UpdateFailure),
}

impl Shell {
    /// Opens the production store, loads the shell's facts and starts the refresh loop.
    ///
    /// A failed open is a screen-level error, never a panic: the reason and its catalogue code land in
    /// the state and the screen draws the sentence.
    fn new(window: &mut Window, cx: &mut Context<Self>, apply_layout: bool) -> Self {
        let mut state = AppState::new();
        let store = match open_store() {
            Ok(store) => {
                state.load(&store);
                Some(store)
            }
            Err(failure) => {
                state.set_store_error(failure);
                None
            }
        };

        // A tray request made while the window did not exist names the screen the new window opens
        // on (T20).
        if let Some(screen) = platform::take_pending_screen(cx) {
            if !state.open_screen_request(screen) {
                eprintln!("the tray asked for a screen this build does not know: {screen}");
            }
        }

        // The tray icon and the two background loops outlive this window (T20): hiding removes the
        // toplevel, so they are application state and not fields of the root view.
        platform::ensure(cx, Some(state.locale.as_str()), true);

        // A production window takes the stored layout at open, including after a hide/show round trip;
        // the headless capture opens at the size it was handed and leaves the platform's zoom alone.
        if apply_layout {
            apply_window_layout(window, state.window_layout);
        }
        state.window_width = Some(window.viewport_size().width.to_f64());
        state.window_maximized = Some(window.is_maximized());
        let window_visible_active = window.is_visible() && window.is_window_active();

        // A native window-manager close (Alt+F4, or the compositor's own titlebar button on GNOME)
        // hides the application to the tray, the same thing the bar's X does; only the tray menu's
        // Quit ends the application (T25, S2). Returning `false` stops GPUI from closing on its own,
        // because the hide path removes the window itself.
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.hide_window(window, cx))
                .ok();
            false
        });

        // S7 / T12B: the discreet check runs once when the window opens, from the shell, before any
        // screen exists — the Ajustes index carries its waiting mark.
        state.update = UpdateState::Checking;
        let update_executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let outcome = update_executor
                .spawn(async move { updater::check_current() })
                .await;
            this.update(cx, |shell, cx| {
                shell.update_check_settled(outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();

        let refresh = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(LIBRARY_REFRESH_MS))
                .await;
            let alive = this
                .update(cx, |shell, cx| {
                    if let Some(store) = shell.store.as_ref() {
                        shell.state.refresh_periodic(store);
                    }
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
        });

        cx.observe_window_bounds(window, |this, window, cx| {
            let was_maximized = this.state.window_maximized == Some(true);
            let previous_layout = this.state.window_layout;
            if let Some(chosen) = layout_after_window_gesture(
                was_maximized,
                window.is_maximized(),
                this.state.window_layout,
            ) {
                let persisted = match this.store.as_ref() {
                    Some(store) => this.state.save_window_layout(store, chosen),
                    None => {
                        this.state.window_layout = chosen;
                        true
                    }
                };
                if persisted {
                    apply_window_layout(window, chosen);
                }
            }
            if this.state.window_layout != previous_layout {
                this.library.controls.reset_batches();
                this.screen_scroller.set_offset(point(px(0.0), px(0.0)));
            }
            this.state.window_width = Some(window.viewport_size().width.to_f64());
            this.state.window_maximized = Some(window.is_maximized());
            // Where the window really is now, for the tray's Show to reopen there (T24).
            platform::save_bounds(cx, window.bounds());
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _cx| {
            this.reader_activity_changed(window);
        })
        .detach();
        cx.observe_window_visibility(window, |this, _visibility, window, cx| {
            this.reader_activity_changed(window);
            // The menu's visibility entry follows the window, the way the Tauri shell re-worded its
            // tray from the same observer (R14).
            this.refresh_tray(window, cx, None);
        })
        .detach();

        let data_directory = mirk_store::database_path()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let covers = CoverCache::new(data_directory.as_deref().map(commands::covers_directory));

        // S10: only a usable store whose gate says Show owns the window with onboarding.
        let onboarding = if store.is_some() && state.store_error.is_none() && !state.onboarding_done
        {
            Some(onboarding::Onboarding::new())
        } else {
            None
        };
        let mut history = history_screen::HistoryState::new();
        if state.view == View::Screen(Screen::History) {
            history.open(store.as_ref(), current_unix_seconds());
        }
        let history_menu_focus = cx.focus_handle();
        let history_modal_focus = cx.focus_handle();
        let whats_new_focus = cx.focus_handle();

        // T11's named gap: closing the application with a document open never passed through
        // `close_reader`, so the last quiet period, the chosen zoom and the reading session were lost
        // with the process. GPUI runs the app-quit hooks before tearing the window down. The platform
        // services stop through the application-level hook `platform::ensure` registered first.
        cx.on_app_quit(move |shell, _cx| {
            shell.flush_reader_on_teardown();
            async {}
        })
        .detach();

        // S2: the window manager's own gestures can change the window's real shape without telling
        // anyone, so the stored layout is compared with it while the application runs.
        let reconcile_task = cx.spawn_in(window, async move |this, cx| {
            let mut debounce = ReconcileDebounce::new();
            loop {
                cx.background_executor().timer(RECONCILE_INTERVAL).await;
                let alive = cx
                    .update(|window, cx| {
                        this.update(cx, |shell, cx| {
                            shell.reconcile_tick(&mut debounce, window, cx)
                        })
                        .is_ok()
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        });

        // T15: each screen's text fields reach the shell's own state through these links, so the
        // platform's text-input adapter (IME) edits the one copy of the text the screen owns.
        let weak = cx.weak_entity();
        let library_link = field_link(
            &weak,
            |shell| FieldSnapshot {
                text: shell.library.controls.query.clone(),
                edit: shell.library.search_edit.clone(),
            },
            |shell, op| {
                let library_screen::LibraryState {
                    controls,
                    search_edit,
                    ..
                } = &mut shell.library;
                let before = controls.query.clone();
                search_edit.apply_ime(&mut controls.query, op);
                if controls.query != before {
                    controls.reset_batches();
                }
            },
        );
        Self {
            state,
            pending_update: None,
            store,
            data_directory,
            covers,
            library: LibraryState::new(cx, library_link),
            history,
            history_menu_focus,
            history_modal_focus,
            whats_new_focus,
            whats_new_focus_claimed: false,
            settings_library: settings_library_screen::SettingsLibraryState::new(cx),
            editor: None,
            screen_scroller: ScrollHandle::new(),
            reader: None,
            window_visible_active,
            reader_timer: None,
            reader_timer_deadline: None,
            _refresh_task: refresh,
            _reconcile_task: reconcile_task,
            onboarding,
            folder_scan: folder_scan::FolderScan::new(),
        }
    }

    /// Records whether the reader's window is visible and focused, which is the session's active rule.
    fn reader_activity_changed(&mut self, window: &mut Window) {
        self.window_visible_active = window.is_visible() && window.is_window_active();
        if let Some(reader) = self.reader.as_mut() {
            reader.bookkeeping.set_active(self.window_visible_active);
        }
    }

    /// Feeds one reader interaction to the session clock.
    fn reader_interact(&mut self) {
        if let Some(reader) = self.reader.as_mut() {
            reader.bookkeeping.interact();
        }
    }

    /// Applies the writes the reader's bookkeeping queued through the shared commands and refreshes the
    /// library rows so the card's progress reflects them the next time a screen reads them.
    fn apply_bookkeeping_writes(&mut self, writes: Vec<reader::BookkeepingWrite>) {
        if writes.is_empty() {
            return;
        }
        if let Some(store) = self.store.as_ref() {
            for write in writes {
                reader::apply_bookkeeping_write(store, write);
            }
            self.state.refresh_library(store);
        }
    }

    /// Drains the open reader's pending writes, if any.
    fn drain_reader_writes(&mut self) {
        let writes = match self.reader.as_mut() {
            Some(reader) => reader.bookkeeping.take_writes(),
            None => Vec::new(),
        };
        self.apply_bookkeeping_writes(writes);
    }

    /// Flushes the open reader's bookkeeping when the application is going away (T11's named gap).
    ///
    /// Closing the window with a document open never passed through `close_reader`, so the last quiet
    /// period, the chosen zoom and the reading session were lost with the process. This runs from
    /// GPUI's quit hook, before the window is torn down, and writes through the same commands every
    /// other bookkeeping write uses.
    fn flush_reader_on_teardown(&mut self) {
        self.reader_timer = None;
        self.reader_timer_deadline = None;
        let mut writes = Vec::new();
        if let Some(reader) = self.reader.as_mut() {
            reader.retire();
            writes = reader.bookkeeping.take_writes();
        }
        self.reader = None;
        self.apply_bookkeeping_writes(writes);
    }

    /// One tick of the layout reconciliation (S2, T12).
    ///
    /// Compares the window's real shape — the maximise flag and the width in the layout's own units —
    /// with the stored layout through `mirk_app::layout::reconcile`, and applies the correction on its
    /// second consecutive disagreement. A store that cannot be read is reported and the tick dropped,
    /// never fatal: an application that stopped reconciling over one busy read would go on drawing
    /// full screen over a windowed window for the rest of the session.
    fn reconcile_tick(
        &mut self,
        debounce: &mut ReconcileDebounce,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.store.as_ref() else {
            debounce.reset();
            return;
        };
        let (stored, preset) = match reconcile::stored_facts(store) {
            Ok(facts) => facts,
            Err(error) => {
                eprintln!("the stored window layout could not be read: {error}");
                debounce.reset();
                return;
            }
        };
        let reconciled = debounce.tick(mirk_app::layout::reconcile(
            stored,
            window.is_maximized(),
            preset,
            window.viewport_size().width.to_f64(),
        ));
        let Some(reconciled) = reconciled else {
            return;
        };
        let chosen = state::layout_from_app(reconciled);
        let previous_layout = self.state.window_layout;
        // The store goes first, so the interface reads the layout the window is about to take even if
        // applying it fails; a failure leaves the two disagreeing and the next tick tries again.
        let saved = match self.store.as_ref() {
            Some(store) => self.state.save_window_layout(store, chosen),
            None => false,
        };
        if !saved {
            return;
        }
        apply_window_layout(window, chosen);
        if self.state.window_layout != previous_layout {
            self.library.controls.reset_batches();
            self.screen_scroller.set_offset(point(px(0.0), px(0.0)));
        }
        self.state.window_width = Some(window.viewport_size().width.to_f64());
        self.state.window_maximized = Some(window.is_maximized());
        cx.notify();
    }

    /// Re-words the tray for the stored language and the window's real visibility (R12–R15).
    ///
    /// `visible_after` is `Some` only when the caller itself just changed the window, because the
    /// platform's answer lags that change; every other caller reads the window. Nothing is stored
    /// between refreshes, so the two can never disagree.
    fn refresh_tray(&self, window: &Window, cx: &mut App, visible_after: Option<bool>) {
        let visible = visible_after.unwrap_or_else(|| window.is_visible());
        platform::set_menu(cx, Some(self.state.locale.as_str()), visible);
    }

    /// Applies one layout choice: stores it, sizes the window from it and reports the window's new
    /// state. The bar's maximize/restore control and its double click both call this (S6).
    fn choose_window_layout(
        &mut self,
        layout: WindowLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_layout = self.state.window_layout;
        let persisted = match self.store.as_ref() {
            Some(store) => self.state.save_window_layout(store, layout),
            None => {
                self.state.window_layout = layout;
                true
            }
        };
        if !persisted {
            return;
        }
        apply_window_layout(window, layout);
        if self.state.window_layout != previous_layout {
            self.library.controls.reset_batches();
            self.screen_scroller.set_offset(point(px(0.0), px(0.0)));
        }
        self.state.window_width = Some(window.viewport_size().width.to_f64());
        self.state.window_maximized = Some(window.is_maximized());
        cx.notify();
    }

    /// Toggles the window between full screen and the reader's remembered preset — the bar's maximise
    /// control and its double click. Both follow the window's real state, never the stored preference
    /// alone (S20).
    fn toggle_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = state::maximize_control_layout(self.state.full_screen());
        self.choose_window_layout(next, window, cx);
    }

    /// Hides the application: flushes the open reader and removes the window from the compositor.
    ///
    /// This is what the bar's X, a native window-manager close and the tray's Hide all do (T20, T25).
    /// GPUI 0.3 has no hide API, but removing the window destroys its Wayland/X11 toplevel, so it
    /// leaves alt-tab and the dock entirely. The tray and the watcher loops live in the application
    /// global, so they keep running; the tray's Show opens a fresh window over the same store.
    fn hide_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_reader_on_teardown();
        // The removed toplevel takes its placement with it, so the bounds are kept in the platform
        // global the tray Show reads back (T24).
        platform::save_bounds(cx, window.bounds());
        platform::set_menu(cx, Some(self.state.locale.as_str()), false);
        window.remove_window();
    }

    /// Starts a signed update check from the Ajustes control (T12B).
    ///
    /// A check or an install already running is left alone: the screen hides the control in those
    /// states, and a second press must never start a competing request.
    fn start_update_check(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.state.update,
            UpdateState::Checking | UpdateState::Installing { .. }
        ) {
            return;
        }
        self.state.update = UpdateState::Checking;
        self.pending_update = None;
        cx.notify();
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_this, cx| {
            let outcome = executor
                .spawn(async move { updater::check_current() })
                .await;
            weak.update(cx, |shell, cx| {
                shell.update_check_settled(outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Applies a finished check: an offer kept for install, no offer, or the catalogue's failure code.
    fn update_check_settled(
        &mut self,
        outcome: Result<Option<updater::OfferedUpdate>, updater::UpdateFailure>,
    ) {
        match outcome {
            Ok(Some(offered)) => {
                let offer = offered.offer.clone();
                self.pending_update = Some(offered);
                self.state.update = checked(Some(offer));
            }
            Ok(None) => {
                self.pending_update = None;
                self.state.update = checked(None);
            }
            Err(failure) => {
                eprintln!("the update check failed: {failure}");
                self.pending_update = None;
                self.state.update = updater::failure_state(failure);
            }
        }
    }

    /// Starts the verified download/install/relaunch for the offered update (T12B).
    ///
    /// The blocking HTTP download, signature check, file replacement and process spawn run on a plain
    /// worker thread; progress and the final outcome travel back through a channel drained on a short
    /// foreground timer, the same shape the tray uses, because this workspace has no async runtime to
    /// bridge a foreign thread.
    fn start_update_install(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.state.update,
            UpdateState::Checking | UpdateState::Installing { .. }
        ) {
            return;
        }
        let Some(offered) = self.pending_update.take() else {
            self.state.update = mirk_ui_model::update::failed(Some("no update was offered"));
            cx.notify();
            return;
        };
        let offer = offered.offer.clone();
        self.state.update = installing(offer.clone(), None);
        cx.notify();

        let (sender, receiver) = mpsc::channel::<InstallEvent>();
        let spawned = std::thread::Builder::new()
            .name("mirk-update-install".to_string())
            .spawn(move || {
                let mut progress = |percent: Option<u32>| {
                    let _ = sender.send(InstallEvent::Progress(percent));
                };
                let finished = match updater::install_current(&offered, &mut progress) {
                    Ok(executable) => match updater::relaunch(&executable) {
                        Ok(()) => InstallEvent::Restarting,
                        Err(failure) => InstallEvent::Failed(failure),
                    },
                    Err(failure) => InstallEvent::Failed(failure),
                };
                let _ = sender.send(finished);
            });
        if let Err(error) = spawned {
            self.state.update = updater::failure_state(updater::UpdateFailure::new(
                "update-write",
                format!("the update worker could not start: {error}"),
            ));
            cx.notify();
            return;
        }

        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| loop {
            let mut finished = false;
            loop {
                match receiver.try_recv() {
                    Ok(InstallEvent::Progress(percent)) => {
                        weak.update(cx, |shell, cx| {
                            shell.state.update = installing(offer.clone(), percent);
                            cx.notify();
                        })
                        .ok();
                    }
                    Ok(InstallEvent::Restarting) => {
                        weak.update(cx, |shell, cx| {
                            shell.state.update = installing(offer.clone(), Some(100));
                            cx.quit();
                        })
                        .ok();
                        finished = true;
                        break;
                    }
                    Ok(InstallEvent::Failed(failure)) => {
                        weak.update(cx, |shell, cx| {
                            eprintln!("the update could not be installed: {failure}");
                            shell.state.update = updater::failure_state(failure);
                            cx.notify();
                        })
                        .ok();
                        finished = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        weak.update(cx, |shell, cx| {
                            shell.state.update =
                                updater::failure_state(updater::UpdateFailure::new(
                                    "update-write",
                                    "the update worker stopped without an answer",
                                ));
                            cx.notify();
                        })
                        .ok();
                        finished = true;
                        break;
                    }
                }
            }
            if finished {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        })
        .detach();
    }

    /// Starts the background materialization of every cover this frame needed and did not find (T12).
    ///
    /// The render runs off the UI thread — pdfium is single-threaded behind this binding and a cover
    /// must never occupy the thread that paints — through `commands::document_cover`, the same command
    /// the web shell invoked. Its answer is the file it wrote into the covers directory, so the
    /// repaint after it settles finds the cover where the placeholder stood.
    fn request_missing_covers(&mut self, cx: &mut Context<Self>) {
        let misses = self.covers.take_misses();
        if misses.is_empty() {
            return;
        }
        let Some(data_directory) = self.data_directory.clone() else {
            return;
        };
        let executor = cx.background_executor().clone();
        for CoverRequest { id, name } in misses {
            let directory = data_directory.clone();
            let executor = executor.clone();
            cx.spawn(async move |this, cx| {
                let settled = executor
                    .spawn(async move {
                        // Each worker opens its own connection: the store is never shared across threads.
                        match open_store() {
                            Ok(store) => commands::document_cover(&store, id, &directory)
                                .map_err(|error| error.to_string()),
                            Err(failure) => Err(failure.reason),
                        }
                    })
                    .await;
                if let Err(error) = settled {
                    eprintln!(
                        "the cover `{name}` of document {id} could not be materialized: {error}"
                    );
                }
                this.update(cx, |_shell, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    /// Applies what the native image chooser left behind (R32).
    ///
    /// An installed image refreshes the library rows so the editor's preview and every card draw the
    /// new cover; a cancel changes nothing, and a failure keeps its sentence on the editor.
    fn editor_cover_image_settled(&mut self, settled: Result<bool, String>) {
        let installed = matches!(settled, Ok(true));
        if let Some(editor) = self.editor.as_mut() {
            editor.state.finish_cover_image(settled);
        }
        if installed {
            if let Some(store) = self.store.as_ref() {
                self.state.refresh_library(store);
            }
            if let Err(message) = write_editor_file_if_opted_in(self) {
                if let Some(editor) = self.editor.as_mut() {
                    editor.state.cover_error = Some(message);
                }
            }
        }
    }

    /// Schedules the one quiet-period wake-up the page recorder asked for, cancelling any replaced one.
    fn sync_reader_timer(&mut self, cx: &mut Context<Self>) {
        let deadline = self
            .reader
            .as_ref()
            .and_then(|reader| reader.bookkeeping.next_deadline());
        if deadline == self.reader_timer_deadline {
            return;
        }
        self.reader_timer = None;
        self.reader_timer_deadline = deadline;
        let Some(deadline) = deadline else {
            return;
        };
        let weak = cx.entity().downgrade();
        let delay = deadline.saturating_duration_since(Instant::now());
        let task = cx.spawn(async move |_this, cx| {
            cx.background_executor().timer(delay).await;
            weak.update(cx, |shell, cx| {
                shell.reader_quiet_period_elapsed(cx);
            })
            .ok();
        });
        self.reader_timer = Some(task);
    }

    /// The quiet period elapsed: write the pending page and schedule whatever the recorder asks next.
    fn reader_quiet_period_elapsed(&mut self, cx: &mut Context<Self>) {
        self.reader_timer = None;
        self.reader_timer_deadline = None;
        if let Some(reader) = self.reader.as_mut() {
            reader.bookkeeping.timeout_elapsed();
        }
        self.drain_reader_writes();
        self.sync_reader_timer(cx);
        cx.notify();
    }

    fn t(&self) -> Translate {
        self.state.locale.translate()
    }

    /// Dismisses the "What's new" modal, recording the shown version and clearing it in memory.
    fn dismiss_whats_new(&mut self) {
        let Some(current) = self
            .state
            .pending_whats_new
            .as_ref()
            .map(|pending| pending.current.clone())
        else {
            return;
        };
        self.state.dismiss_whats_new(self.store.as_ref(), &current);
        self.whats_new_focus_claimed = false;
    }

    /// Reopens the "What's new" modal from Ajustes with every release up to this build.
    fn show_whats_new(&mut self) {
        self.state.show_whats_new(env!("CARGO_PKG_VERSION"));
        self.whats_new_focus_claimed = false;
    }

    /// Reloads Historial's snapshot and backup list after a successful clear, restore or delete.
    fn refresh_history_after_change(&mut self) -> Result<(), String> {
        let now = current_unix_seconds();
        self.history.refresh(self.store.as_ref(), now);
        let backups = match self.store.as_ref() {
            Some(store) => store
                .list_history_backups()
                .map_err(|error| error.to_string())?,
            None => return Err(self.t().get("history.error.store")),
        };
        self.history.set_backups(backups);
        Ok(())
    }

    fn confirm_history_clear(&mut self, cx: &mut Context<Self>) {
        let t = self.t();
        let outcome = match self.store.as_ref() {
            Some(store) => store.clear_history().map_err(|error| error.to_string()),
            None => Err(t.get("history.error.store")),
        };
        match outcome {
            Ok(_) => {
                self.history.apply_clear_success();
                if let Err(message) = self.refresh_history_after_change() {
                    eprintln!("the history backups could not be listed after clearing: {message}");
                    self.history
                        .apply_failure(HistoryNotice::BackupsUnavailable(message));
                }
            }
            Err(message) => {
                eprintln!("the history could not be cleared: {message}");
                let notice = if self.store.is_none() {
                    HistoryNotice::StoreUnavailable
                } else {
                    HistoryNotice::ClearFailed
                };
                self.history.apply_failure(notice);
            }
        }
        cx.notify();
    }

    fn confirm_history_restore(&mut self, cx: &mut Context<Self>) {
        let Some(HistoryModal::RestoreConfirm(backup)) = self.history.modal.clone() else {
            return;
        };
        let t = self.t();
        let outcome = match self.store.as_ref() {
            Some(store) => store
                .restore_history_backup(&backup.id)
                .map_err(|error| error.to_string()),
            None => Err(t.get("history.error.store")),
        };
        match outcome {
            Ok(report) => {
                self.history.apply_restore_success(report.skipped_documents);
                if let Err(message) = self.refresh_history_after_change() {
                    eprintln!("the history backups could not be listed after restoring: {message}");
                    self.history
                        .apply_failure(HistoryNotice::BackupsUnavailable(message));
                }
            }
            Err(message) => {
                eprintln!("the history backup could not be restored: {message}");
                let notice = if self.store.is_none() {
                    HistoryNotice::StoreUnavailable
                } else {
                    HistoryNotice::RestoreFailed
                };
                self.history.apply_failure(notice);
            }
        }
        cx.notify();
    }

    fn confirm_history_delete(&mut self, cx: &mut Context<Self>) {
        let Some(HistoryModal::DeleteConfirm(backup)) = self.history.modal.clone() else {
            return;
        };
        let t = self.t();
        let outcome = match self.store.as_ref() {
            Some(store) => store
                .delete_history_backup(&backup.id)
                .map_err(|error| error.to_string()),
            None => Err(t.get("history.error.store")),
        };
        match outcome {
            Ok(()) => {
                self.history.apply_delete_success();
                if let Err(message) = self.refresh_history_after_change() {
                    eprintln!("the history backups could not be listed after deleting: {message}");
                    self.history
                        .apply_failure(HistoryNotice::BackupsUnavailable(message));
                }
            }
            Err(message) => {
                eprintln!("the history backup could not be deleted: {message}");
                let notice = if self.store.is_none() {
                    HistoryNotice::StoreUnavailable
                } else {
                    HistoryNotice::DeleteFailed
                };
                self.history.apply_failure(notice);
            }
        }
        cx.notify();
    }

    /// Applies the native folder picker's answer to the onboarding flow (T7).
    ///
    /// A cancel keeps the current path and step; a real choice sets the path and moves to step 2
    /// (or replaces the path on step 2).
    fn onboarding_folder_picked(&mut self, picked: Result<Option<String>, String>) {
        if let Err(error) = &picked {
            eprintln!("the folder chooser could not be opened: {error}");
        }
        let Ok(Some(path)) = picked else {
            return;
        };
        if let Some(flow) = self.onboarding.as_mut() {
            flow.state.choose_folder(&path);
        }
    }

    /// Starts the onboarding scan on a worker thread and forwards its completion back to the UI.
    fn start_onboarding_scan(&mut self, cx: &mut Context<Self>) {
        if self.folder_scan.is_running() {
            return;
        }
        let Some(flow) = self.onboarding.as_mut() else {
            return;
        };
        if !flow.state.start_scan() {
            return;
        }
        let Some(path) = flow.state.path().map(str::to_string) else {
            flow.state.cancel_scan();
            return;
        };
        let preexisting: Vec<i64> = self
            .store
            .as_ref()
            .and_then(|store| store.folders().ok())
            .map(|folders| folders.into_iter().map(|folder| folder.id).collect())
            .unwrap_or_default();
        let scan_started = Instant::now();
        match self.folder_scan.start(path.clone()) {
            Ok(pending) => {
                let generation = pending.generation;
                let receiver = pending.receiver;
                let weak = cx.entity().downgrade();
                cx.spawn(async move |_this, cx| {
                    let completion = loop {
                        match receiver.try_recv() {
                            Ok(completion) => break completion,
                            Err(mpsc::TryRecvError::Empty) => {
                                cx.background_executor()
                                    .timer(Duration::from_millis(50))
                                    .await;
                            }
                            Err(mpsc::TryRecvError::Disconnected) => {
                                break folder_scan::ScanCompletion::Failed {
                                    path: path.clone(),
                                    reason: "the scan worker stopped without an answer".to_string(),
                                    reason_code: "unknown".to_string(),
                                };
                            }
                        }
                    };
                    // A tiny folder finishes at once; keep the scanning step visible long enough
                    // for the reader to see what is happening before the result replaces it.
                    let hold = folder_scan::onboarding_scan_hold(scan_started.elapsed());
                    if !hold.is_zero() {
                        cx.background_executor().timer(hold).await;
                    }
                    let event = folder_scan::ScanEvent {
                        generation,
                        completion,
                    };
                    weak.update(cx, |shell, cx| {
                        shell.onboarding_scan_settled(event, preexisting);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Err(error) => {
                eprintln!("the onboarding scan could not start: {error}");
                if let Some(flow) = self.onboarding.as_mut() {
                    flow.state.scan_failed("unknown");
                }
                cx.notify();
            }
        }
    }

    /// Cancels the running onboarding scan, returning to step 2 with the same path immediately.
    fn cancel_onboarding_scan(&mut self, cx: &mut Context<Self>) {
        self.folder_scan.cancel();
        if let Some(flow) = self.onboarding.as_mut() {
            flow.state.cancel_scan();
        }
        cx.notify();
    }

    /// Settles a background scan on the UI thread, ignoring a late cancelled generation.
    fn onboarding_scan_settled(&mut self, event: folder_scan::ScanEvent, preexisting: Vec<i64>) {
        let accepted = self.folder_scan.accept(event.generation);
        if !accepted || self.onboarding.is_none() {
            // A cancelled scan that persisted a new folder is rolled back; a pre-existing folder is
            // never touched.
            if let folder_scan::ScanCompletion::Finished {
                root,
                discovered,
                path,
                ..
            } = &event.completion
            {
                if *discovered > 0 {
                    self.rollback_cancelled_scan(root, &preexisting, path);
                }
            }
            return;
        }
        match event.completion {
            folder_scan::ScanCompletion::Cancelled { .. } => {
                if let Some(flow) = self.onboarding.as_mut() {
                    flow.state.cancel_scan();
                }
            }
            folder_scan::ScanCompletion::Failed {
                reason,
                reason_code,
                ..
            } => {
                eprintln!("the folder could not be scanned: {reason}");
                if let Some(flow) = self.onboarding.as_mut() {
                    flow.state.scan_failed(&reason_code);
                }
            }
            folder_scan::ScanCompletion::Finished { discovered, .. } => {
                if let Some(flow) = self.onboarding.as_mut() {
                    flow.state.scan_finished(discovered);
                }
                if discovered > 0 {
                    if let Some(store) = self.store.as_ref() {
                        self.state.load_library(store);
                        self.state.load_folders(store);
                    }
                }
            }
        }
    }

    /// Removes the watched folder a cancelled scan created, leaving any pre-existing folder alone.
    fn rollback_cancelled_scan(&mut self, root: &str, preexisting: &[i64], path: &str) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let folders = match store.folders() {
            Ok(folders) => folders,
            Err(error) => {
                eprintln!("the cancelled scan's folders could not be read: {error}");
                return;
            }
        };
        let Some(id) = folder_scan::newly_recorded_folder(&folders, preexisting, root) else {
            return;
        };
        match commands::remove_folder(store, id) {
            Ok(_) => {
                eprintln!("the cancelled scan of {path} was rolled back");
                self.state.load_library(store);
                self.state.load_folders(store);
            }
            Err(error) => {
                eprintln!("the cancelled scan's folder could not be rolled back: {error}")
            }
        }
    }

    /// Applies the native folder picker's answer to the merged Ajustes Biblioteca section (S9).
    fn settings_folder_picked(
        &mut self,
        picked: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = &picked {
            eprintln!("the folder chooser could not be opened: {error}");
        }
        let Ok(Some(path)) = picked else {
            return;
        };
        self.choose_settings_folder(path, cx);
    }

    /// Refuses a folder already covered inline; otherwise scans it on the shared background service.
    fn choose_settings_folder(&mut self, path: String, cx: &mut Context<Self>) {
        if self.settings_library.scanning.is_some() {
            return;
        }
        let folders = self.state.folders.clone().unwrap_or_default();
        let t = self.t();
        if let Some(message) = settings_library_screen::refusal_message(&folders, &path, &t) {
            self.settings_library.notice =
                Some(settings_library_screen::LibraryNotice::Refused(message));
            self.settings_library.scan_error = None;
            cx.notify();
            return;
        }
        self.start_settings_scan(path, cx);
    }

    /// Starts the merged Ajustes scan on the shared `folder_scan` worker and forwards its answer.
    fn start_settings_scan(&mut self, path: String, cx: &mut Context<Self>) {
        if self.folder_scan.is_running() {
            return;
        }
        let preexisting: Vec<i64> = self
            .store
            .as_ref()
            .and_then(|store| store.folders().ok())
            .map(|folders| folders.into_iter().map(|folder| folder.id).collect())
            .unwrap_or_default();
        match self.folder_scan.start(path.clone()) {
            Ok(pending) => {
                self.settings_library.scanning = Some(path.clone());
                self.settings_library.scan_error = None;
                self.settings_library.notice = None;
                cx.notify();
                let generation = pending.generation;
                let receiver = pending.receiver;
                let weak = cx.entity().downgrade();
                cx.spawn(async move |_this, cx| {
                    let completion = loop {
                        match receiver.try_recv() {
                            Ok(completion) => break completion,
                            Err(mpsc::TryRecvError::Empty) => {
                                cx.background_executor()
                                    .timer(Duration::from_millis(50))
                                    .await;
                            }
                            Err(mpsc::TryRecvError::Disconnected) => {
                                break folder_scan::ScanCompletion::Failed {
                                    path: path.clone(),
                                    reason: "the scan worker stopped without an answer".to_string(),
                                    reason_code: "unknown".to_string(),
                                };
                            }
                        }
                    };
                    let event = folder_scan::ScanEvent {
                        generation,
                        completion,
                    };
                    weak.update(cx, |shell, cx| {
                        shell.settings_scan_settled(event, preexisting, cx);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Err(error) => {
                eprintln!("the folder scan could not start: {error}");
                self.settings_library.scanning = None;
                self.settings_library.scan_error = Some(settings_library_screen::ScanErrorRow {
                    path,
                    reason_code: "unknown".to_string(),
                });
                cx.notify();
            }
        }
    }

    /// Stops the running merged Ajustes scan; a late completion rolls a newly recorded folder back.
    fn stop_settings_scan(&mut self, cx: &mut Context<Self>) {
        self.folder_scan.cancel();
        self.settings_library.scanning = None;
        self.settings_library.notice = None;
        cx.notify();
    }

    /// Retries the last failed settings scan attempt.
    fn retry_settings_scan(&mut self, cx: &mut Context<Self>) {
        let Some(error) = self.settings_library.scan_error.take() else {
            return;
        };
        self.start_settings_scan(error.path, cx);
    }

    /// Shows a settings notice and schedules the automatic dismissal of a successful scan notice.
    ///
    /// The timer only clears the exact notice it was scheduled for: a refusal, an error or a newer
    /// scan notice that replaced it survives untouched.
    fn show_settings_notice(
        &mut self,
        notice: settings_library_screen::LibraryNotice,
        cx: &mut Context<Self>,
    ) {
        self.settings_library.notice = Some(notice.clone());
        if !settings_library_screen::notice_auto_dismisses(&notice) {
            return;
        }
        let weak = cx.entity().downgrade();
        let delay = settings_library_screen::ADDED_NOTICE_DURATION;
        cx.spawn(async move |_this, cx| {
            cx.background_executor().timer(delay).await;
            weak.update(cx, |shell, cx| {
                if settings_library_screen::dismiss_added_notice(
                    &mut shell.settings_library.notice,
                    &notice,
                ) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Settles a background scan started in Ajustes, ignoring a late cancelled generation.
    fn settings_scan_settled(
        &mut self,
        event: folder_scan::ScanEvent,
        preexisting: Vec<i64>,
        cx: &mut Context<Self>,
    ) {
        let accepted = self.folder_scan.accept(event.generation);
        if !accepted {
            if let folder_scan::ScanCompletion::Finished {
                root,
                discovered,
                path,
                ..
            } = &event.completion
            {
                if *discovered > 0 {
                    self.rollback_cancelled_scan(root, &preexisting, path);
                }
            }
            return;
        }
        self.settings_library.scanning = None;
        match event.completion {
            folder_scan::ScanCompletion::Cancelled { .. } => {}
            folder_scan::ScanCompletion::Failed {
                path,
                reason,
                reason_code,
            } => {
                eprintln!("the folder could not be scanned: {reason}");
                self.settings_library.scan_error =
                    Some(settings_library_screen::ScanErrorRow { path, reason_code });
            }
            folder_scan::ScanCompletion::Finished {
                path, discovered, ..
            } => {
                if discovered > 0 {
                    if let Some(store) = self.store.as_ref() {
                        self.state.load_library(store);
                        self.state.load_folders(store);
                    }
                }
                self.show_settings_notice(
                    settings_library_screen::scan_finished_notice(&path, discovered),
                    cx,
                );
                self.settings_library.scan_error = None;
            }
        }
    }

    /// Marks onboarding done and lands Biblioteca (empty after skip, populated after completion).
    fn leave_onboarding_for_library(&mut self, cx: &mut Context<Self>) {
        let saved = self.state.finish_onboarding(self.store.as_ref());
        if !saved {
            eprintln!("onboarding could not be persisted; leaving it for this session anyway");
        }
        self.onboarding = None;
        self.folder_scan.cancel();
        self.select_screen(Screen::Library);
        if let Some(store) = self.store.as_ref() {
            self.state.load_library(store);
            self.state.load_folders(store);
        }
        cx.notify();
    }

    /// Routes to one of the navbar's screens.
    ///
    /// Landing on Biblioteca from another view starts its controls afresh, as the Svelte screen did
    /// when its component remounted; choosing the screen it is already on changes nothing, as a hash
    /// that did not change navigated nowhere.
    fn select_screen(&mut self, screen: Screen) {
        let view = View::Screen(screen);
        let changed = self.state.view != view;
        self.state.select_screen(screen);
        if changed && view == View::Screen(Screen::Library) {
            self.library.reset();
        }
        if changed && view == View::Screen(Screen::History) {
            self.history
                .open(self.store.as_ref(), current_unix_seconds());
        }
    }

    /// Applies one keystroke to Biblioteca's open selector: the arrows walk its options, Enter
    /// chooses the highlighted one and Escape closes it choosing nothing (T15).
    fn library_select_key(&mut self, key: PopoverKey, cx: &mut Context<Self>) {
        let Some(kind) = self.library.open_select else {
            return;
        };
        let choices: Vec<SelectChoice> = match kind {
            SelectKind::Author => {
                library_screen::author_values(&self.state.entries, self.state.locale.as_str())
                    .into_iter()
                    .map(SelectChoice::Author)
                    .collect()
            }
            SelectKind::Sort => SORT_KEYS.iter().copied().map(SelectChoice::Sort).collect(),
        };
        match key {
            PopoverKey::Up | PopoverKey::Down => {
                let highlight = popover::step(self.library.select_highlight, choices.len(), key);
                self.library.select_highlight = highlight;
                if let Some(index) = highlight {
                    self.library.select_scroll.scroll_to_item(index);
                }
            }
            PopoverKey::Enter => {
                if let Some(choice) = self
                    .library
                    .select_highlight
                    .and_then(|index| choices.get(index).cloned())
                {
                    match choice {
                        SelectChoice::Author(author) => {
                            self.library.controls.set_author_choice(author);
                            self.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                        }
                        SelectChoice::Sort(sort) => {
                            self.library.controls.set_sort(sort);
                            self.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                        }
                    }
                }
                self.library.open_select = None;
                self.library.select_highlight = None;
            }
            PopoverKey::Escape => {
                self.library.open_select = None;
                self.library.select_highlight = None;
            }
            PopoverKey::None => {}
        }
        cx.notify();
    }

    /// The screen area over the current route, wiring its actions to this shell.
    fn screen_area(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        let weak = cx.entity().downgrade();
        let window_width = effective_screen_width(
            self.state.window_width,
            self.state.full_screen() == Some(true),
        );

        let on_open_document: CardAction = Rc::new({
            let weak = weak.clone();
            move |entry: &LibraryEntry, window: &mut Window, cx: &mut App| {
                let entry = entry.clone();
                weak.update(cx, |shell, cx| {
                    shell.open_reader(entry, window, cx);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_open_folder: CardAction = Rc::new(
            move |entry: &LibraryEntry, _window: &mut Window, _cx: &mut App| {
                let launcher = mirk_platform::backends().launcher;
                if let Err(error) =
                    commands::open_containing_folder(launcher.as_ref(), Path::new(&entry.path))
                {
                    eprintln!("the containing folder could not be opened: {error}");
                }
            },
        );
        // The card's pencil opens the one document editor for the whole window (R31/R32).
        let on_edit_document: CardAction = Rc::new({
            let weak = weak.clone();
            move |entry: &LibraryEntry, window: &mut Window, cx: &mut App| {
                let entry = entry.clone();
                let weak = weak.clone();
                weak.update(cx, |shell, cx| {
                    let links = editor_links(&weak);
                    let file_modified = shell
                        .store
                        .as_ref()
                        .map(|store| store.file_original(entry.id).ok().flatten().is_some())
                        .unwrap_or(false);
                    let editor =
                        Editor::open(&shell.state.entries, &entry, file_modified, cx, links);
                    window.focus(&editor.modal_focus, cx);
                    shell.library.open_select = None;
                    shell.editor = Some(editor);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_navigate: NavigateAction = Rc::new({
            let weak = weak.clone();
            move |screen, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.select_screen(screen);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_back: category_screen::BackAction = Rc::new({
            let weak = weak.clone();
            move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.select_screen(Screen::Home);
                    cx.notify();
                })
                .ok();
            }
        });

        let content: AnyElement = if let Some(failure) = self.state.store_error.as_ref() {
            let message = t.error_sentence(failure.reason_code.as_deref());
            let line = t.with("library.error", &[("message", &message)]);
            placeholder_box()
                .border_color(theme::danger())
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .text_color(theme::danger())
                        .child(line),
                )
                .into_any_element()
        } else {
            match self.state.view {
                View::Screen(Screen::Home) => {
                    let now = current_unix_seconds();
                    let sections = self.state.home_sections(now);
                    home_screen::render(home_screen::HomeView {
                        entries: &self.state.entries,
                        sections: &sections,
                        in_flight: self.state.library_loading,
                        error: self.state.library_error.as_ref(),
                        layout: self.state.window_layout,
                        window_width,
                        now,
                        t,
                        covers: &self.covers,
                        on_open_document: &on_open_document,
                        on_open_folder: &on_open_folder,
                        on_edit_document: &on_edit_document,
                        on_navigate: &on_navigate,
                    })
                }
                View::Category(category) => {
                    let now = current_unix_seconds();
                    let items = self.state.category_items(category, now);
                    category_screen::render(category_screen::CategoryView {
                        category,
                        items: &items,
                        in_flight: self.state.library_loading,
                        error: self.state.library_error.as_ref(),
                        layout: self.state.window_layout,
                        window_width,
                        t,
                        covers: &self.covers,
                        on_open_document: &on_open_document,
                        on_open_folder: &on_open_folder,
                        on_edit_document: &on_edit_document,
                        on_back: &on_back,
                    })
                }
                View::Screen(Screen::Library) => {
                    let actions = LibraryActions {
                        open_document: on_open_document.clone(),
                        open_folder: on_open_folder.clone(),
                        edit_document: on_edit_document.clone(),
                        search_focus: window_action(&weak, |shell, window, cx| {
                            let handle = shell.library.search_focus.clone();
                            window.focus(&handle, cx);
                            shell.library.open_select = None;
                            shell.library.select_highlight = None;
                        }),
                        search_key: field_key_action(&weak, |shell, key, _window, cx| {
                            let changed = {
                                let LibraryState {
                                    controls,
                                    search_edit,
                                    ..
                                } = &mut shell.library;
                                let mut query = controls.query.clone();
                                if !text_input::handle_clipboard_key(
                                    &mut query,
                                    search_edit,
                                    &key,
                                    cx,
                                ) {
                                    text_input::apply_field_key(&mut query, search_edit, &key);
                                }
                                let changed = query != controls.query;
                                if changed {
                                    controls.set_query(query);
                                }
                                changed
                            };
                            if changed {
                                shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                            }
                        }),
                        search_pointer: field_pointer_action(
                            &weak,
                            |shell, pointer, _window, _cx| {
                                let LibraryState {
                                    controls,
                                    search_edit,
                                    ..
                                } = &mut shell.library;
                                search_edit.pointer(&controls.query, &pointer);
                            },
                        ),
                        select_key: {
                            let weak = weak.clone();
                            Rc::new(move |key: PopoverKey, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library_select_key(key, cx);
                                })
                                .ok();
                            })
                        },
                        toggle_select: {
                            let weak = weak.clone();
                            Rc::new(move |kind: SelectKind, window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.select_highlight = None;
                                    let opening = shell.library.open_select != Some(kind);
                                    shell.library.open_select =
                                        if opening { Some(kind) } else { None };
                                    if opening {
                                        let handle = shell.library.select_focus.clone();
                                        window.focus(&handle, cx);
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        choose_author: {
                            let weak = weak.clone();
                            Rc::new(move |author: &str, _window: &mut Window, cx: &mut App| {
                                let author = author.to_string();
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.set_author_choice(author);
                                    shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                                    shell.library.open_select = None;
                                    shell.library.select_highlight = None;
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        choose_sort: {
                            let weak = weak.clone();
                            Rc::new(move |sort: SortKey, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.set_sort(sort);
                                    shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                                    shell.library.open_select = None;
                                    shell.library.select_highlight = None;
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                    };
                    library_screen::render(library_screen::LibraryScreenView {
                        state: &self.library,
                        entries: &self.state.entries,
                        in_flight: self.state.library_loading,
                        error: self.state.library_error.as_ref(),
                        layout: self.state.window_layout,
                        window_width,
                        locale: self.state.locale.as_str(),
                        t,
                        covers: &self.covers,
                        actions: &actions,
                        on_navigate: &on_navigate,
                        window: &mut *window,
                    })
                }
                View::Screen(Screen::History) => {
                    let actions = history_actions(&weak);
                    history_screen::render(history_screen::HistoryView {
                        state: &self.history,
                        entries: &self.state.entries,
                        layout: self.state.window_layout,
                        window_width,
                        t,
                        covers: &self.covers,
                        actions: &actions,
                        menu_focus: &self.history_menu_focus,
                    })
                }
                View::Screen(Screen::Settings) => {
                    let library_actions = settings_library_actions(&weak);
                    let app_actions = settings_app_actions(&weak);
                    settings_screen::render(settings_screen::SettingsScreenView {
                        library: &self.settings_library,
                        folders: self.state.folders.as_deref(),
                        folders_error: self.state.folders_error.as_deref(),
                        folder_health: &self.state.folder_health,
                        entries: &self.state.entries,
                        locale: self.state.locale,
                        version: Some(env!("CARGO_PKG_VERSION")),
                        update: &self.state.update,
                        layout: self.state.window_layout,
                        t,
                        library_actions: &library_actions,
                        app_actions: &app_actions,
                    })
                }
            }
        };

        // The screen's own side and bottom padding follows the V2 board (24 px windowed, 48 px
        // maximized) and the 44 px top row already sits above this scroller. Ajustes brings its own
        // inner top padding; the other screens use a smaller distance of their own so every title
        // sits comfortably below the top bar without matching Ajustes.
        let padding = px(screen_padding(self.state.window_layout) as f32);
        let top_padding = if self.state.view == View::Screen(Screen::Settings) {
            8.0
        } else if self.state.window_layout == WindowLayout::Auto {
            24.0
        } else {
            12.0
        };
        let scroll_weak = weak.clone();
        div()
            .id("screen-scroller")
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen_scroller)
            .on_scroll(move |_event, window, cx| {
                let viewport_height = window.viewport_size().height.to_f64() as f32;
                scroll_weak
                    .update(cx, |shell, cx| {
                        if !matches!(shell.state.view, View::Screen(Screen::Library)) {
                            return;
                        }
                        let offset_y = shell.screen_scroller.offset().y.to_f64() as f32;
                        let max_offset_y = shell.screen_scroller.max_offset().y.to_f64() as f32;
                        if !library_scroll_should_load(offset_y, max_offset_y, viewport_height) {
                            return;
                        }
                        let loaded = shell.library.controls.load_next_batch(
                            &shell.state.entries,
                            shell.state.locale.as_str(),
                            shell.state.window_layout,
                        );
                        if loaded {
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .pt(px(top_padding))
            .pb(padding)
            .pl(padding)
            .pr(padding)
            .child(content)
    }

    /// Opens one document in the reader: reads the stored page and zoom, takes the focus for the page
    /// surface and starts reading the document's geometry on a worker thread.
    fn open_reader(&mut self, entry: LibraryEntry, window: &mut Window, cx: &mut Context<Self>) {
        // A second open before the window repainted replaces the first reader without leaking its
        // session or leaving the window fullscreen.
        let mut previous_writes = Vec::new();
        if let Some(mut previous) = self.reader.take() {
            if previous.concentrating {
                previous.leave_concentration();
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            }
            previous.retire();
            previous_writes = previous.bookkeeping.take_writes();
        }
        self.reader_timer = None;
        self.reader_timer_deadline = None;
        self.apply_bookkeeping_writes(previous_writes);
        self.window_visible_active = window.is_visible() && window.is_window_active();
        self.state.open_document(entry.clone());
        let focus = cx.focus_handle();
        let jump_focus = cx.focus_handle();
        let weak = cx.entity().downgrade();
        let jump_link = field_link(
            &weak,
            |shell| {
                shell
                    .reader
                    .as_ref()
                    .map(|reader| FieldSnapshot {
                        text: reader.typed.clone(),
                        edit: reader.typed_edit.clone(),
                    })
                    .unwrap_or_default()
            },
            |shell, op| {
                if let Some(reader) = shell.reader.as_mut() {
                    reader.typed_edit.apply_ime(&mut reader.typed, op);
                }
            },
        );
        let root_focus = focus.clone();
        let jump_blur = cx.on_blur(&jump_focus, window, move |shell, window, cx| {
            if let Some(reader) = shell.reader.as_mut() {
                reader.close_jump_field();
            }
            window.focus(&root_focus, cx);
            cx.notify();
        });
        // The bar's cover comes from the same cache every card reads, so a cover that is not on disk
        // yet is asked for once and appears when it is written.
        let cover_path = self.covers.path(&entry);
        let mut reader = reader::Reader::open(
            &entry,
            self.store.as_ref(),
            window.scale_factor() as f64,
            focus.clone(),
            jump_focus,
            jump_blur,
            cx,
            jump_link,
        );
        reader.cover_path = cover_path;
        let generation = reader.generation;
        let path = reader.path.clone();
        self.reader = Some(reader);
        window.focus(&focus, cx);

        // The document's geometry is read off the UI thread, binding pdfium for that one load and
        // dropping it before the answer comes back.
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_this, cx| {
            let outcome = executor
                .spawn(async move { reader::geometry_on_worker(&path) })
                .await;
            weak.update(cx, |shell, cx| {
                shell.reader_geometry_settled(generation, outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Records the geometry a worker read for the open document; a replaced document ignores it.
    fn reader_geometry_settled(
        &mut self,
        generation: u32,
        outcome: Result<mirk_scan::DocumentGeometry, reader::WorkerFailure>,
    ) {
        let active = self.window_visible_active;
        if let Some(reader) = self.reader.as_mut() {
            if reader.generation == generation {
                reader.adopt_geometry(outcome);
                reader.bookkeeping.set_active(active);
            }
        }
    }

    /// Brings the open reader in step with the window before a frame is drawn.
    fn sync_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.state.window_layout;
        let viewport = window.viewport_size();
        let (requests, required_requests) = match self.reader.as_mut() {
            Some(reader) => {
                let requests = reader.sync(viewport, layout);
                let required = reader.bookkeeping.take_required_requests();
                (requests, required)
            }
            None => return,
        };
        self.spawn_reader_requests(requests, cx);
        self.spawn_reader_required_requests(required_requests, cx);
        self.sync_reader_timer(cx);
    }

    /// Starts the page renders the model asked for on the background executor, one worker per page.
    ///
    /// Each worker binds pdfium, draws its one page at the width the model's canvas asked for, and
    /// drops the library before the pixels travel back to the window.
    fn spawn_reader_requests(
        &mut self,
        requests: Vec<reader::RenderRequest>,
        cx: &mut Context<Self>,
    ) {
        if requests.is_empty() {
            return;
        }
        let Some(path) = self.reader.as_ref().map(|reader| reader.path.clone()) else {
            return;
        };
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        for request in requests {
            let path = path.clone();
            let executor = executor.clone();
            let weak = weak.clone();
            cx.spawn(async move |_this, cx| {
                let outcome = executor
                    .spawn(async move {
                        reader::render_page_on_worker(&path, request.page, request.width)
                    })
                    .await;
                weak.update(cx, |shell, cx| {
                    shell.reader_render_finished(
                        request.generation,
                        request.render_id,
                        request.canvas,
                        outcome,
                        cx,
                    );
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Starts the required-reading-time reads the bookkeeping asked for on background workers, one
    /// worker per current page, lazily instead of opening every page upfront.
    fn spawn_reader_required_requests(&mut self, pages: Vec<u32>, cx: &mut Context<Self>) {
        if pages.is_empty() {
            return;
        }
        let Some((path, generation)) = self
            .reader
            .as_ref()
            .map(|reader| (reader.path.clone(), reader.generation))
        else {
            return;
        };
        let weak = cx.entity().downgrade();
        let executor = cx.background_executor().clone();
        for page in pages {
            let path = path.clone();
            let executor = executor.clone();
            let weak = weak.clone();
            cx.spawn(async move |_this, cx| {
                let required_ms = executor
                    .spawn(async move { reader::reading_time_on_worker(&path, page) })
                    .await;
                weak.update(cx, |shell, cx| {
                    shell.reader_required_time_settled(generation, page, required_ms);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Records a worker's required reading time for the current page, ignoring a replaced document.
    fn reader_required_time_settled(&mut self, generation: u32, page: u32, required_ms: u32) {
        if let Some(reader) = self.reader.as_mut() {
            if reader.generation == generation {
                reader
                    .bookkeeping
                    .set_required_ms(page, i64::from(required_ms));
            }
        }
    }

    /// Reports a finished page render to the model and starts whatever draws the model now wants.
    fn reader_render_finished(
        &mut self,
        generation: u32,
        render_id: u64,
        canvas: mirk_ui_model::reader_pages::CanvasId,
        outcome: Result<reader::PagePixels, String>,
        cx: &mut Context<Self>,
    ) {
        let requests = match self.reader.as_mut() {
            Some(reader) if reader.generation == generation => {
                reader.render_settled(render_id, canvas, outcome)
            }
            _ => return,
        };
        self.spawn_reader_requests(requests, cx);
    }

    /// Answers one reader key: F11 toggles concentration, Escape leaves concentration first and then
    /// the reader; the other keys page or scroll the pages.
    fn reader_key(&mut self, key: reader::ReaderKey, window: &mut Window, cx: &mut Context<Self>) {
        if key == reader::ReaderKey::ToggleConcentration {
            self.toggle_concentration(window);
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        if key == reader::ReaderKey::Escape {
            if reader.concentrating {
                reader.leave_concentration();
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
                return;
            }
            self.close_reader(window, cx);
            return;
        }
        reader.key(key);
    }

    /// One wheel gesture over the pages, in pixels; only the page fit turns pages.
    fn reader_wheel(&mut self, delta: f32) {
        if let Some(reader) = self.reader.as_mut() {
            reader.wheel(delta);
        }
    }

    /// F11's answer: enters concentration from the windowed reader, leaves it from concentration.
    fn toggle_concentration(&mut self, window: &mut Window) {
        if self
            .reader
            .as_ref()
            .is_some_and(|reader| reader.concentrating)
        {
            self.leave_concentration(window);
        } else {
            self.enter_concentration(window);
        }
    }

    /// Enters concentration: the chrome leaves and the window goes to real fullscreen (S8).
    fn enter_concentration(&mut self, window: &mut Window) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        reader.enter_concentration();
        if !window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    /// Leaves concentration and restores the window.
    fn leave_concentration(&mut self, window: &mut Window) {
        if let Some(reader) = self.reader.as_mut() {
            reader.leave_concentration();
        }
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    /// Closes the reader for good, restoring the window when concentration owned it, and returns to the
    /// screen the document was opened from.
    fn close_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut writes = Vec::new();
        if let Some(reader) = self.reader.as_mut() {
            if reader.concentrating {
                reader.leave_concentration();
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            }
            reader.retire();
            writes = reader.bookkeeping.take_writes();
        }
        self.reader = None;
        self.reader_timer = None;
        self.reader_timer_deadline = None;
        self.apply_bookkeeping_writes(writes);
        self.state.close_reader();
        cx.notify();
    }

    /// Hands the document to the system's own viewer, the fallback a failed open offers.
    fn fallback_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.reader.as_ref().map(|reader| reader.id) else {
            return;
        };
        // The reader leaves before the handoff, as the web shell did.
        self.close_reader(window, cx);
        let outcome = match self.store.as_ref() {
            Some(store) => {
                let launcher = mirk_platform::backends().launcher;
                commands::open_document(store, launcher.as_ref(), id)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
            None => Err(self.t().get("app.outsideTauri")),
        };
        if let Err(message) = outcome {
            eprintln!("the document could not be opened with the system viewer: {message}");
        }
    }
}

/// What the reader's controls do in the shell.
fn reader_actions(weak: &WeakEntity<Shell>) -> reader::ReaderActions {
    reader::ReaderActions {
        close: window_action(weak, |shell, window, cx| {
            shell.close_reader(window, cx);
        }),
        fallback: {
            let weak = weak.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.fallback_reader(window, cx);
                    cx.notify();
                })
                .ok();
            })
        },
        zoom_toggle: window_action(weak, |shell, window, cx| {
            shell.reader_interact();
            let opening = shell.reader.as_ref().is_some_and(|reader| !reader.zooming);
            if let Some(reader) = shell.reader.as_mut() {
                reader.toggle_zoom_menu();
                if opening {
                    let handle = reader.zoom_focus.clone();
                    window.focus(&handle, cx);
                }
            }
        }),
        zoom_key: {
            let weak = weak.clone();
            Rc::new(move |key: PopoverKey, window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    let mut closed = false;
                    if let Some(reader) = shell.reader.as_mut() {
                        reader.zoom_key(key);
                        closed = !reader.zooming;
                    }
                    if closed {
                        if let Some(reader) = shell.reader.as_ref() {
                            let handle = reader.focus.clone();
                            window.focus(&handle, cx);
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
        },
        choose_fit: {
            let weak = weak.clone();
            Rc::new(move |fit: ReaderFit, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    if let Some(reader) = shell.reader.as_mut() {
                        reader.choose_fit(fit);
                    }
                    shell.drain_reader_writes();
                    cx.notify();
                })
                .ok();
            })
        },
        choose_percent: {
            let weak = weak.clone();
            Rc::new(move |value: f64, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    if let Some(reader) = shell.reader.as_mut() {
                        reader.choose_percent(value);
                    }
                    shell.drain_reader_writes();
                    cx.notify();
                })
                .ok();
            })
        },
        concentrate: {
            let weak = weak.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    shell.enter_concentration(window);
                    cx.notify();
                })
                .ok();
            })
        },
        leave_concentration: {
            let weak = weak.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    shell.leave_concentration(window);
                    cx.notify();
                })
                .ok();
            })
        },
        jump_open: {
            let weak = weak.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    if let Some(reader) = shell.reader.as_mut() {
                        reader.open_jump_field();
                        let handle = reader.jump_focus.clone();
                        window.focus(&handle, cx);
                    }
                    cx.notify();
                })
                .ok();
            })
        },
        jump_focus: {
            let weak = weak.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    if let Some(reader) = shell.reader.as_ref() {
                        let handle = reader.jump_focus.clone();
                        window.focus(&handle, cx);
                    }
                    cx.notify();
                })
                .ok();
            })
        },
        jump_key: field_key_action(weak, |shell, key, window, cx| {
            shell.reader_interact();
            let closed = match shell.reader.as_mut() {
                Some(reader) => {
                    if text_input::handle_clipboard_key(
                        &mut reader.typed,
                        &mut reader.typed_edit,
                        &key,
                        cx,
                    ) {
                        false
                    } else {
                        reader.jump_field_key(&key)
                    }
                }
                None => false,
            };
            if closed {
                if let Some(reader) = shell.reader.as_ref() {
                    let handle = reader.focus.clone();
                    window.focus(&handle, cx);
                }
            }
        }),
        jump_pointer: field_pointer_action(weak, |shell, pointer, _window, _cx| {
            if let Some(reader) = shell.reader.as_mut() {
                reader.typed_edit.pointer(&reader.typed, &pointer);
            }
        }),
        key: {
            let weak = weak.clone();
            Rc::new(
                move |key: reader::ReaderKey, window: &mut Window, cx: &mut App| {
                    weak.update(cx, |shell, cx| {
                        shell.reader_key(key, window, cx);
                        shell.drain_reader_writes();
                        shell.sync_reader_timer(cx);
                        cx.notify();
                    })
                    .ok();
                },
            )
        },
        wheel: {
            let weak = weak.clone();
            Rc::new(move |delta: f32, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    shell.reader_wheel(delta);
                    shell.drain_reader_writes();
                    shell.sync_reader_timer(cx);
                    cx.notify();
                })
                .ok();
            })
        },
        interact: {
            let weak = weak.clone();
            Rc::new(move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, _cx| {
                    shell.reader_interact();
                })
                .ok();
            })
        },
        retry: {
            let weak = weak.clone();
            Rc::new(move |page: u32, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.reader_interact();
                    let requests = match shell.reader.as_mut() {
                        Some(reader) => reader.retry(page),
                        None => Vec::new(),
                    };
                    shell.spawn_reader_requests(requests, cx);
                    cx.notify();
                })
                .ok();
            })
        },
    }
}

/// Wraps a change to the shell's state as a plain control action.
fn window_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> WindowAction {
    let weak = weak.clone();
    Rc::new(move |window: &mut Window, cx: &mut App| {
        weak.update(cx, |shell, cx| {
            change(shell, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// Wraps a change to the shell's state as one field's pointer handler (T15).
fn field_pointer_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, FieldPointer, &mut Window, &mut Context<Shell>) + 'static,
) -> FieldPointerAction {
    let weak = weak.clone();
    Rc::new(
        move |pointer: FieldPointer, window: &mut Window, cx: &mut App| {
            weak.update(cx, |shell, cx| {
                change(shell, pointer, window, cx);
                cx.notify();
            })
            .ok();
        },
    )
}

/// Builds the two callbacks one field's text-input adapter uses to reach the shell's own state (T15).
///
/// The screen keeps the only copy of the text; the adapter reads it and hands back each edit the
/// platform's text input asks for (commits and compositions), which the shell then applies through
/// the field's own [`FieldState`] rule.
fn field_link(
    weak: &WeakEntity<Shell>,
    read: impl Fn(&Shell) -> FieldSnapshot + 'static,
    apply: impl Fn(&mut Shell, &FieldImeOp) + 'static,
) -> FieldLink {
    let weak_read = weak.clone();
    let weak_apply = weak.clone();
    FieldLink {
        read: Rc::new(move |cx: &App| {
            weak_read
                .read_with(cx, |shell, _| read(shell))
                .unwrap_or_default()
        }),
        apply: Rc::new(move |op: FieldImeOp, cx: &mut App| {
            weak_apply
                .update(cx, |shell, cx| {
                    apply(shell, &op);
                    cx.notify();
                })
                .ok();
        }),
    }
}

/// How the document editor's three fields reach the shell's drafts (T15).
fn editor_links(weak: &WeakEntity<Shell>) -> document_editor::EditorLinks {
    document_editor::EditorLinks {
        title: field_link(
            weak,
            |shell| {
                shell
                    .editor
                    .as_ref()
                    .map(|editor| FieldSnapshot {
                        text: editor.state.draft.clone(),
                        edit: editor.state.draft_edit.clone(),
                    })
                    .unwrap_or_default()
            },
            |shell, op| {
                if let Some(editor) = shell.editor.as_mut() {
                    editor
                        .state
                        .draft_edit
                        .apply_ime(&mut editor.state.draft, op);
                }
            },
        ),
        author: field_link(
            weak,
            |shell| {
                shell
                    .editor
                    .as_ref()
                    .map(|editor| FieldSnapshot {
                        text: editor.state.author_input.clone(),
                        edit: editor.state.author_edit.clone(),
                    })
                    .unwrap_or_default()
            },
            |shell, op| {
                if let Some(editor) = shell.editor.as_mut() {
                    editor
                        .state
                        .author_edit
                        .apply_ime(&mut editor.state.author_input, op);
                }
            },
        ),
        page: field_link(
            weak,
            |shell| {
                shell
                    .editor
                    .as_ref()
                    .map(|editor| FieldSnapshot {
                        text: editor.state.cover_page_draft.clone(),
                        edit: editor.state.cover_page_edit.clone(),
                    })
                    .unwrap_or_default()
            },
            |shell, op| {
                if let Some(editor) = shell.editor.as_mut() {
                    editor
                        .state
                        .cover_page_edit
                        .apply_ime(&mut editor.state.cover_page_draft, op);
                }
            },
        ),
    }
}

/// Wraps a change to the shell's state as a text field's keystroke handler.
fn field_key_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, FieldKey, &mut Window, &mut Context<Shell>) + 'static,
) -> FieldKeyAction {
    let weak = weak.clone();
    Rc::new(move |key: FieldKey, window: &mut Window, cx: &mut App| {
        weak.update(cx, |shell, cx| {
            change(shell, key, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// Wraps a change to the shell's state as a handler that takes one string, such as a chip's name.
fn text_action(
    weak: &WeakEntity<Shell>,
    change: impl Fn(&mut Shell, &str, &mut Window, &mut Context<Shell>) + 'static,
) -> StrAction {
    let weak = weak.clone();
    Rc::new(move |value: &str, window: &mut Window, cx: &mut App| {
        let value = value.to_string();
        weak.update(cx, |shell, cx| {
            change(shell, &value, window, cx);
            cx.notify();
        })
        .ok();
    })
}

/// What the onboarding flow's controls do in the shell (T7).
fn onboarding_actions(weak: &WeakEntity<Shell>) -> onboarding::OnboardingActions {
    onboarding::OnboardingActions {
        choose_folder: {
            let weak = weak.clone();
            Rc::new(move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |_shell, cx| {
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        let picked = executor.spawn(async move { dialogs::pick_folder() }).await;
                        this.update(cx, |shell, cx| {
                            shell.onboarding_folder_picked(picked);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                })
                .ok();
            })
        },
        skip: window_action(weak, |shell, _window, cx| {
            shell.leave_onboarding_for_library(cx)
        }),
        back: window_action(weak, |shell, _window, _cx| {
            if let Some(flow) = shell.onboarding.as_mut() {
                flow.state.back_to_welcome();
            }
        }),
        scan: window_action(weak, |shell, _window, cx| shell.start_onboarding_scan(cx)),
        cancel_scan: window_action(weak, |shell, _window, cx| shell.cancel_onboarding_scan(cx)),
        open_library: window_action(weak, |shell, _window, cx| {
            shell.leave_onboarding_for_library(cx)
        }),
    }
}

/// What Historial's controls, options menu and modals do in the shell.
fn history_actions(weak: &WeakEntity<Shell>) -> history_screen::HistoryActions {
    history_screen::HistoryActions {
        select_day: Rc::new({
            let weak = weak.clone();
            move |date: LocalDate, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.history.select(date);
                    cx.notify();
                })
                .ok();
            }
        }),
        toggle_pages: Rc::new({
            let weak = weak.clone();
            move |doc_id: i64, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.history.toggle_pages(doc_id);
                    cx.notify();
                })
                .ok();
            }
        }),
        toggle_menu: window_action(weak, |shell, window, cx| {
            shell.history.toggle_menu();
            if shell.history.menu_open {
                let handle = shell.history_menu_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        close_menu: window_action(weak, |shell, _window, _cx| shell.history.close_menu()),
        open_backups: window_action(weak, |shell, window, cx| {
            let t = shell.t();
            let listed = match shell.store.as_ref() {
                Some(store) => store
                    .list_history_backups()
                    .map_err(|error| error.to_string()),
                None => Err(t.get("history.error.store")),
            };
            match listed {
                Ok(backups) => {
                    shell.history.open_backups(backups);
                    let handle = shell.history_modal_focus.clone();
                    window.focus(&handle, cx);
                }
                Err(message) => {
                    eprintln!("the history backups could not be listed: {message}");
                    let notice = if shell.store.is_none() {
                        HistoryNotice::StoreUnavailable
                    } else {
                        HistoryNotice::BackupsUnavailable(message)
                    };
                    shell.history.apply_failure(notice);
                }
            }
        }),
        ask_clear: window_action(weak, |shell, window, cx| {
            shell.history.open_clear_confirm();
            let handle = shell.history_modal_focus.clone();
            window.focus(&handle, cx);
        }),
        ask_restore: Rc::new({
            let weak = weak.clone();
            move |id: String, window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    if shell.history.open_restore_confirm(&id) {
                        let handle = shell.history_modal_focus.clone();
                        window.focus(&handle, cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        }),
        ask_delete: Rc::new({
            let weak = weak.clone();
            move |id: String, window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    if shell.history.open_delete_confirm(&id) {
                        let handle = shell.history_modal_focus.clone();
                        window.focus(&handle, cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        }),
        confirm_clear: window_action(weak, |shell, _window, cx| {
            shell.confirm_history_clear(cx);
        }),
        confirm_restore: window_action(weak, |shell, _window, cx| {
            shell.confirm_history_restore(cx);
        }),
        confirm_delete: window_action(weak, |shell, _window, cx| {
            shell.confirm_history_delete(cx);
        }),
        cancel_modal: window_action(weak, |shell, _window, _cx| {
            shell.history.cancel_modal();
        }),
    }
}

/// What the merged Ajustes screen's Biblioteca controls do in the shell.
fn settings_library_actions(
    weak: &WeakEntity<Shell>,
) -> settings_library_screen::SettingsLibraryActions {
    settings_library_screen::SettingsLibraryActions {
        open_folder: Rc::new(|path: &str, _window: &mut Window, _cx: &mut App| {
            let launcher = mirk_platform::backends().launcher;
            if let Err(error) = commands::open_folder(launcher.as_ref(), Path::new(path)) {
                eprintln!("the folder could not be opened: {error}");
            }
        }),
        choose_folder: {
            // The native chooser blocks, so it runs off the UI thread; its answer starts the
            // background scan through the same `folder_scan` service onboarding uses.
            let weak = weak.clone();
            Rc::new(move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |_shell, cx| {
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        let picked = executor.spawn(async move { dialogs::pick_folder() }).await;
                        this.update(cx, |shell, cx| {
                            if let Err(error) = &picked {
                                eprintln!("the folder chooser could not be opened: {error}");
                            }
                            shell.settings_folder_picked(picked, cx);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                })
                .ok();
            })
        },
        stop_scan: window_action(weak, |shell, _window, cx| {
            shell.stop_settings_scan(cx);
        }),
        retry_scan: window_action(weak, |shell, _window, cx| {
            shell.retry_settings_scan(cx);
        }),
        recheck_folders: window_action(weak, |shell, _window, _cx| {
            if let Some(store) = shell.store.as_ref() {
                shell.state.load_folders(store);
            }
        }),
        ask_removal: {
            let weak = weak.clone();
            Rc::new(move |id: i64, window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.folders_error = None;
                    let plan = match shell.store.as_ref() {
                        Some(store) => commands::folder_removal(store, id)
                            .map(|view| view.map(state::folder_removal_from_view))
                            .map_err(|error| error.to_string()),
                        None => Err(shell.t().get("app.outsideTauri")),
                    };
                    match plan {
                        Ok(Some(removal)) => {
                            shell.settings_library.removal = Some(removal);
                            let handle = shell.settings_library.modal_focus.clone();
                            window.focus(&handle, cx);
                        }
                        // The folder is already gone: there is nothing to confirm, so the list is
                        // re-read and the answer corrected rather than announced.
                        Ok(None) => {
                            if let Some(store) = shell.store.as_ref() {
                                shell.state.load_folders(store);
                            }
                        }
                        Err(message) => shell.state.folders_error = Some(message),
                    }
                    cx.notify();
                })
                .ok();
            })
        },
        confirm_removal: window_action(weak, |shell, _window, _cx| {
            // The dialog closes before the call, so a failure cannot leave a stale confirmation on
            // screen over a store that has already changed.
            let Some(pending) = shell.settings_library.removal.take() else {
                return;
            };
            let outcome = match shell.store.as_ref() {
                Some(store) => commands::remove_folder(store, pending.folder.id)
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
                None => Err(shell.t().get("app.outsideTauri")),
            };
            match outcome {
                Ok(()) => {
                    shell.settings_library.notice = None;
                    if let Some(store) = shell.store.as_ref() {
                        shell.state.load_folders(store);
                        shell.state.load_library(store);
                    }
                }
                Err(message) => shell.state.folders_error = Some(message),
            }
        }),
        cancel_removal: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.removal = None;
        }),
    }
}

/// What the merged Ajustes screen's Aplicación controls do in the shell.
fn settings_app_actions(weak: &WeakEntity<Shell>) -> settings_app_screen::SettingsAppActions {
    settings_app_screen::SettingsAppActions {
        set_locale: {
            let weak = weak.clone();
            Rc::new(
                move |locale: mirk_i18n::Locale, window: &mut Window, cx: &mut App| {
                    weak.update(cx, |shell, cx| {
                        match shell.store.as_ref() {
                            Some(store) => shell.state.choose_locale(store, locale),
                            None => shell.state.locale = locale,
                        }
                        // R1: the tray is re-worded so the language changes without a restart,
                        // reading the visibility from the window as usual.
                        shell.refresh_tray(window, cx, None);
                        cx.notify();
                    })
                    .ok();
                },
            )
        },
        check_update: window_action(weak, |shell, _window, cx| {
            shell.start_update_check(cx);
        }),
        install_update: window_action(weak, |shell, _window, cx| {
            shell.start_update_install(cx);
        }),
        show_whats_new: window_action(weak, |shell, _window, _cx| {
            shell.show_whats_new();
        }),
    }
}

/// Sizes the GPUI window to the layout the reader just chose (S6).
///
/// Full screen maximizes the window, which is what the compositor honours; the windowed state leaves
/// the maximize state first and then asks for the exact 634 × 844 size the three-column layout pins.
fn apply_window_layout(window: &mut Window, layout: WindowLayout) {
    match app_layout(layout) {
        mirk_app::layout::WindowLayout::Auto => {
            if !window.is_maximized() {
                window.zoom_window();
            }
        }
        preset => {
            if window.is_maximized() {
                window.zoom_window();
            }
            if let Some((width, height)) = preset.window_size() {
                window.resize(size(px(width as f32), px(height as f32)));
            }
        }
    }
}

/// The viewport width the normal screens measure their content against.
///
/// The normal screens subtract the compact rail width ([`theme::RAIL_WIDTH`]) and their own side
/// paddings from the width they receive. When the window is maximized the rail expands to
/// [`theme::RAIL_EXPANDED_WIDTH`], so those formulas receive the viewport width reduced by the
/// rail's extra width. Windowed layouts, the reader and onboarding keep the measured viewport.
pub(crate) fn effective_screen_width(
    window_width: Option<f64>,
    expanded_rail: bool,
) -> Option<f64> {
    if expanded_rail {
        window_width.map(|width| width - (theme::RAIL_EXPANDED_WIDTH - theme::RAIL_WIDTH) as f64)
    } else {
        window_width
    }
}

/// Share of the viewport from the bottom at which Biblioteca appends its next batch (S1).
const LIBRARY_SCROLL_LOAD_FRACTION: f32 = 0.25;

/// Whether a vertical scroll position is close enough to the bottom to load another library batch.
///
/// GPUI reports `offset_y` as zero at the top and negative as the reader scrolls down, while
/// `max_offset_y` is the positive distance the content can scroll. The chosen threshold is the last
/// quarter of the viewport, at least 1 px, so the next batch starts loading just before the loading
/// row reaches the bottom and a content that fits the screen still loads on scroll without looping.
pub(crate) fn library_scroll_should_load(
    offset_y: f32,
    max_offset_y: f32,
    viewport_height: f32,
) -> bool {
    if !offset_y.is_finite() || !max_offset_y.is_finite() || !viewport_height.is_finite() {
        return false;
    }
    let remaining = (max_offset_y + offset_y).max(0.0);
    let threshold = (viewport_height * LIBRARY_SCROLL_LOAD_FRACTION).max(1.0);
    remaining <= threshold
}

/// The layout correction a compositor maximize or restore gesture needs immediately.
///
/// Windows + Up/Down talks to the window manager directly, so the window reports its new bounds
/// first and the stored layout would otherwise follow on a later debounced tick. Handling both
/// directions in that same bounds callback prevents the opposite arrangement from painting once at
/// the new size.
fn layout_after_window_gesture(
    was_maximized: bool,
    is_maximized: bool,
    layout: WindowLayout,
) -> Option<WindowLayout> {
    match (was_maximized, is_maximized, layout) {
        (true, false, WindowLayout::Auto) => Some(WindowLayout::Columns3),
        (false, true, WindowLayout::Columns3) => Some(WindowLayout::Auto),
        _ => None,
    }
}

/// The interface model's layout as `mirk_app::layout`'s own enum.
fn app_layout(layout: WindowLayout) -> mirk_app::layout::WindowLayout {
    match layout {
        WindowLayout::Columns3 => mirk_app::layout::WindowLayout::Columns3,
        WindowLayout::Auto => mirk_app::layout::WindowLayout::Auto,
    }
}

/// Builds the editor's save payload, committing a typed-but-not-yet-added author first.
///
/// The author field is an add field rather than the value, but a reader who types a name and presses
/// Save without pressing Enter still meant that name to be part of the saved list.
fn prepare_editor_save(
    state: &mut document_editor::EditorState,
    t: &Translate,
) -> Option<(String, Vec<String>)> {
    let pending = state.author_input.clone();
    if !pending.trim().is_empty() {
        state.add_author(&pending);
        // A duplicate already present in the chips needs no new chip, but the saved save still
        // consumes the typed text so the field does not stay dirty after the save succeeds.
        state.author_input.clear();
        state.author_edit.reset();
    }
    state.title_to_save(t)
}

/// Writes the editor's saved values into the PDF when its opt-in checkbox is ticked (S1, S2, S4).
///
/// When the checkbox is off this does nothing and never calls the writer, so an unchecked save
/// behaves as it did before. On success the editor learns its document now has stored originals and
/// the library refreshes; on failure the sentence is returned for the group that saved.
fn write_editor_file_if_opted_in(shell: &mut Shell) -> Result<(), String> {
    let Some(editor) = shell.editor.as_ref() else {
        return Ok(());
    };
    if !editor.state.write_to_file {
        return Ok(());
    }
    let id = editor.state.id();
    let outcome = match (shell.store.as_ref(), shell.data_directory.as_deref()) {
        (Some(store), Some(directory)) => {
            commands::write_file_metadata(store, id, directory).map_err(|error| error.to_string())
        }
        _ => Err(shell.t().get("app.outsideTauri")),
    };
    outcome?;
    if let Some(editor) = shell.editor.as_mut() {
        editor.state.has_file_original = true;
    }
    if let Some(store) = shell.store.as_ref() {
        shell.state.refresh_library(store);
    }
    Ok(())
}

/// Refuses an app-side save when the opted-in file write would be refused (S5).
fn refuse_unwritable_file(shell: &mut Shell, cover: bool) -> bool {
    let Some(editor) = shell.editor.as_ref() else {
        return false;
    };
    if !editor.state.write_to_file {
        return false;
    }
    let Some(store) = shell.store.as_ref() else {
        return false;
    };
    let Err(error) = commands::check_file_writable(store, editor.state.id()) else {
        return false;
    };
    let message = error.to_string();
    if let Some(editor) = shell.editor.as_mut() {
        if cover {
            editor.state.cover_error = Some(message);
        } else {
            editor.state.title_error = Some(message);
        }
    }
    true
}

/// Saves the editor's title and chips through the one command the store offers (R31, R42).
fn save_editor_title(shell: &mut Shell, t: &Translate) {
    if refuse_unwritable_file(shell, false) {
        return;
    }
    let Some((title, chips)) = shell
        .editor
        .as_mut()
        .and_then(|editor| prepare_editor_save(&mut editor.state, t))
    else {
        return;
    };
    let (Some(id), Some(editor)) = (
        shell.editor.as_ref().map(|editor| editor.state.id()),
        shell.editor.as_ref(),
    ) else {
        return;
    };
    // An untouched author list stays untouched, so a title-only save or Restore never turns the
    // document's own author into a reader's author or an explicit clear.
    let authors = (editor.state.author_chips != editor.state.saved_chips).then_some(chips);
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => commands::set_document_naming(store, id, Some(&title), authors)
            .map_err(|error| error.to_string()),
    };
    match outcome {
        Ok(()) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.title_error = None;
                editor.state.accept_title(title);
            }
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
            if let Err(message) = write_editor_file_if_opted_in(shell) {
                if let Some(editor) = shell.editor.as_mut() {
                    editor.state.title_error = Some(message);
                }
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.title_error = Some(message);
            }
        }
    }
}

/// Runs one cover action and applies what it left behind, or keeps its failure on the editor.
fn run_editor_cover_action(
    shell: &mut Shell,
    t: &Translate,
    operation: impl FnOnce(&Store, &Path, i64) -> Result<(), String>,
    image_state: Option<(bool, bool)>,
) {
    if refuse_unwritable_file(shell, true) {
        return;
    }
    let Some(editor) = shell.editor.as_ref() else {
        return;
    };
    let id = editor.state.id();
    let outcome = match (shell.store.as_ref(), shell.data_directory.as_deref()) {
        (Some(store), Some(directory)) => operation(store, directory, id),
        _ => Err(t.get("app.outsideTauri")),
    };
    match outcome {
        Ok(()) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.cover_error = None;
                if let Some((has, active)) = image_state {
                    editor.state.accept_cover_image(has, active);
                }
            }
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
            if let Err(message) = write_editor_file_if_opted_in(shell) {
                if let Some(editor) = shell.editor.as_mut() {
                    editor.state.cover_error = Some(message);
                }
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.cover_error = Some(message);
            }
        }
    }
}

/// Saves the cover page the editor's field means (R32, R20).
fn save_editor_cover_page(shell: &mut Shell, t: &Translate) {
    if refuse_unwritable_file(shell, true) {
        return;
    }
    let Some(page) = shell
        .editor
        .as_mut()
        .and_then(|editor| editor.state.cover_page_choice(t))
    else {
        return;
    };
    let Some(id) = shell.editor.as_ref().map(|editor| editor.state.id()) else {
        return;
    };
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => commands::set_cover_page(store, id, page).map_err(|error| error.to_string()),
    };
    match outcome {
        Ok(()) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.cover_error = None;
                editor.state.accept_cover_page(page);
            }
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
            if let Err(message) = write_editor_file_if_opted_in(shell) {
                if let Some(editor) = shell.editor.as_mut() {
                    editor.state.cover_error = Some(message);
                }
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.cover_error = Some(message);
            }
        }
    }
}

/// Reverts the PDF file to its stored originals and closes the editor (S4).
fn revert_editor_file(shell: &mut Shell, t: &Translate) {
    let Some(editor) = shell.editor.as_ref() else {
        return;
    };
    let id = editor.state.id();
    let outcome = match (shell.store.as_ref(), shell.data_directory.as_deref()) {
        (Some(store), Some(directory)) => {
            commands::restore_file_metadata(store, id, directory).map_err(|error| error.to_string())
        }
        _ => Err(t.get("app.outsideTauri")),
    };
    match outcome {
        Ok(()) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.file_revert_open = false;
            }
            shell.editor = None;
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.cover_error = Some(message);
            }
        }
    }
}

/// Restores the document's own title and closes the editor (R31).
fn restore_editor_title(shell: &mut Shell, t: &Translate) {
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    editor.state.restore_open = false;
    let id = editor.state.id();
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => {
            commands::set_document_naming(store, id, None, None).map_err(|error| error.to_string())
        }
    };
    match outcome {
        Ok(()) => {
            shell.editor = None;
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.title_error = Some(message);
            }
        }
    }
}

/// What the document editor's controls do in the shell.
fn editor_actions(weak: &WeakEntity<Shell>, t: Translate) -> EditorActions {
    EditorActions {
        close: window_action(weak, |shell, window, cx| {
            let dirty = shell
                .editor
                .as_ref()
                .map(|editor| editor.state.has_unsaved_changes())
                .unwrap_or(false);
            if dirty {
                if let Some(editor) = shell.editor.as_mut() {
                    editor.state.suggestions_open = false;
                    editor.state.highlighted = -1;
                    editor.state.close_confirm_open = true;
                    let handle = editor.close_confirm_focus.clone();
                    window.focus(&handle, cx);
                }
            } else {
                shell.editor = None;
            }
        }),
        title_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_ref() {
                let handle = editor.title_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        title_key: field_key_action(weak, move |shell, key, _window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                if !text_input::handle_clipboard_key(
                    &mut editor.state.draft,
                    &mut editor.state.draft_edit,
                    &key,
                    cx,
                ) {
                    editor.state.title_key(&key);
                }
            }
            if key == FieldKey::Enter {
                let t = shell.t();
                save_editor_title(shell, &t);
                cx.notify();
            }
        }),
        title_pointer: field_pointer_action(weak, |shell, pointer, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                let state = &mut editor.state;
                state.draft_edit.pointer(&state.draft, &pointer);
            }
        }),
        save_title: window_action(weak, move |shell, _window, cx| {
            let t = shell.t();
            save_editor_title(shell, &t);
            cx.notify();
        }),
        cancel_close: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.close_confirm_open = false;
                let handle = editor.modal_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        confirm_close: window_action(weak, |shell, _window, _cx| {
            shell.editor = None;
        }),
        ask_restore: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.restore_open = true;
                let handle = editor.restore_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        cancel_restore: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.restore_open = false;
                let handle = editor.modal_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        confirm_restore: window_action(weak, move |shell, _window, cx| {
            restore_editor_title(shell, &t);
            cx.notify();
        }),
        toggle_write_to_file: window_action(weak, |shell, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.toggle_write_to_file();
            }
        }),
        ask_revert_file: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.suggestions_open = false;
                editor.state.highlighted = -1;
                editor.state.file_revert_open = true;
                let handle = editor.file_revert_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        cancel_revert_file: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.file_revert_open = false;
                let handle = editor.modal_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        confirm_revert_file: window_action(weak, move |shell, _window, cx| {
            revert_editor_file(shell, &t);
            cx.notify();
        }),
        author_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.suggestions_open = true;
                let handle = editor.author_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        author_key: field_key_action(weak, |shell, key, _window, cx| {
            let known = library_authors(&shell.state.entries, shell.state.locale.as_str());
            if let Some(editor) = shell.editor.as_mut() {
                if !text_input::handle_clipboard_key(
                    &mut editor.state.author_input,
                    &mut editor.state.author_edit,
                    &key,
                    cx,
                ) {
                    editor.author_key(&key, &known);
                }
            }
        }),
        author_pointer: field_pointer_action(weak, |shell, pointer, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                let state = &mut editor.state;
                state.author_edit.pointer(&state.author_input, &pointer);
            }
        }),
        pick_author: text_action(weak, |shell, name, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.pick_author(name);
            }
        }),
        dismiss_suggestions: window_action(weak, |shell, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.dismiss_suggestions();
            }
        }),
        remove_author: text_action(weak, |shell, name, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.remove_author(name);
            }
        }),
        page_focus: window_action(weak, |shell, window, cx| {
            if let Some(editor) = shell.editor.as_ref() {
                let handle = editor.page_focus.clone();
                window.focus(&handle, cx);
            }
        }),
        page_key: field_key_action(weak, move |shell, key, _window, cx| {
            if let Some(editor) = shell.editor.as_mut() {
                if !text_input::handle_clipboard_key(
                    &mut editor.state.cover_page_draft,
                    &mut editor.state.cover_page_edit,
                    &key,
                    cx,
                ) {
                    editor.state.page_key(&key);
                }
            }
            if key == FieldKey::Enter {
                let t = shell.t();
                save_editor_cover_page(shell, &t);
                cx.notify();
            }
        }),
        page_pointer: field_pointer_action(weak, |shell, pointer, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                let state = &mut editor.state;
                state
                    .cover_page_edit
                    .pointer(&state.cover_page_draft, &pointer);
            }
        }),
        save_page: window_action(weak, move |shell, _window, cx| {
            let t = shell.t();
            save_editor_cover_page(shell, &t);
            cx.notify();
        }),
        choose_image: {
            // R32: the native chooser and the install both run off the UI thread — the dialog blocks
            // and the image is user data read from disk — and the answer is applied on the window.
            let weak = weak.clone();
            Rc::new(move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    let Some(id) = shell.editor.as_ref().map(|editor| editor.state.id()) else {
                        return;
                    };
                    if refuse_unwritable_file(shell, true) {
                        cx.notify();
                        return;
                    }
                    let Some(directory) = shell.data_directory.clone() else {
                        let message = shell.t().get("app.outsideTauri");
                        if let Some(editor) = shell.editor.as_mut() {
                            editor.state.finish_cover_image(Err(message));
                        }
                        cx.notify();
                        return;
                    };
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        let settled: Result<bool, String> = executor
                            .spawn(async move {
                                let Some(source) = dialogs::pick_image()? else {
                                    // A cancel is a normal answer: the modal stays open, nothing changes.
                                    return Ok(false);
                                };
                                let store = open_store().map_err(|failure| failure.reason)?;
                                commands::set_cover_image(
                                    &store,
                                    id,
                                    &directory,
                                    Some(Path::new(&source)),
                                )
                                .map_err(|error| error.to_string())?;
                                Ok(true)
                            })
                            .await;
                        this.update(cx, |shell, cx| {
                            shell.editor_cover_image_settled(settled);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                })
                .ok();
            })
        },
        use_image: window_action(weak, move |shell, _window, cx| {
            run_editor_cover_action(
                shell,
                &t,
                |store, _directory, id| {
                    commands::use_cover_image(store, id).map_err(|error| error.to_string())
                },
                Some((true, true)),
            );
            cx.notify();
        }),
        remove_image: window_action(weak, move |shell, _window, cx| {
            run_editor_cover_action(
                shell,
                &t,
                |store, directory, id| {
                    commands::set_cover_image(store, id, directory, None)
                        .map_err(|error| error.to_string())
                },
                Some((false, false)),
            );
            cx.notify();
        }),
    }
}

/// Opens the production database with the cause named, as the desktop shell's reported opener does.
fn open_store() -> Result<Store, FailureReason> {
    let path = mirk_store::database_path().map_err(|error| {
        let view = commands::ReasonView::from_mirk(error, mirk_store::reason::STORE_CORRUPT);
        FailureReason {
            reason: view.reason,
            reason_code: Some(view.reason_code),
        }
    })?;
    Store::open_reported(path).map_err(|failure| FailureReason {
        reason: failure.reason,
        reason_code: Some(failure.reason_code.to_string()),
    })
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep the open reader's page window, fit and render queue in step with the window.
        if self.reader.is_some() {
            self.sync_reader(window, cx);
        }
        // The reader's bar draws the work's cover from the same cache every card reads, so a cover
        // that is not on disk yet is asked for once and appears when it is written (T12).
        if let Some(reader) = self.reader.as_mut() {
            if reader.cover_path.is_none() {
                if let Some(entry) = self
                    .state
                    .entries
                    .iter()
                    .find(|entry| entry.id == reader.id)
                {
                    reader.cover_path = self.covers.path(entry);
                }
            }
        }
        let t = self.t();
        let maximized = self.state.full_screen() == Some(true);
        let screen_crumb = if self.reader.is_some() || self.onboarding.is_some() {
            None
        } else {
            match self.state.view {
                View::Screen(Screen::Settings) => Some(t.get("settings.crumb")),
                View::Screen(Screen::Home) => Some(t.get("home.crumb")),
                _ => None,
            }
        };
        let weak = cx.entity().downgrade();
        let bar_actions = window_bar::BarActions {
            close: window_action(&weak, |shell, window, cx| shell.hide_window(window, cx)),
            toggle_maximize: window_action(&weak, |shell, window, cx| {
                shell.toggle_full_screen(window, cx)
            }),
            install_update: window_action(&weak, |shell, _window, cx| {
                shell.start_update_install(cx);
            }),
        };
        let update_chip =
            mirk_ui_model::update::update_chip(&self.state.update, env!("CARGO_PKG_VERSION"), &t);

        if self.state.pending_whats_new.is_some() && !self.whats_new_focus_claimed {
            let handle = self.whats_new_focus.clone();
            window.focus(&handle, cx);
            self.whats_new_focus_claimed = true;
        }

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::canvas())
            .text_color(theme::fg())
            .font_family(theme::FONT_SANS)
            .text_size(theme::text_base());

        if let Some(flow) = self.onboarding.as_ref() {
            // S10: onboarding owns the whole window with its own top row — no rail, no normal bar.
            let actions = onboarding_actions(&weak);
            root = root.child(onboarding::render(
                &flow.state,
                self.state.window_width,
                t,
                &actions,
                &bar_actions,
                maximized,
            ));
        } else if self.reader.is_some() {
            let actions = reader_actions(&weak);
            if let Some(reader) = self.reader.as_ref() {
                let jump_focused = reader.jump_focus.is_focused(window);
                // S8: concentration draws no chrome at all, beginning with the strip that carries the
                // work and the window's controls and the bottom reader bar.
                if !reader.concentrating {
                    let max_controls = if reader::top_controls_visible(
                        self.state.window_layout,
                        matches!(reader.phase, reader::ReaderPhase::Ready),
                        reader.concentrating,
                    ) {
                        Some(reader::top_controls(reader, t, &actions, jump_focused))
                    } else {
                        None
                    };
                    root = root.child(window_bar::render(
                        t,
                        maximized,
                        &bar_actions,
                        update_chip.clone(),
                        Some(window_bar::ReaderChrome {
                            title: &reader.title,
                            byline: &reader.byline,
                            cover_path: reader.cover_path.as_deref(),
                            layout: self.state.window_layout,
                            on_back: actions.close.clone(),
                            max_controls,
                            on_toggle_concentration: window_action(&weak, |shell, window, _cx| {
                                shell.toggle_concentration(window);
                            }),
                        }),
                        None,
                    ));
                }
                root = root.child(reader::render(reader, t, &actions, jump_focused));
            }
        } else {
            let view = self.state.view;
            let screen_area = self.screen_area(window, cx);
            let select_weak = weak.clone();
            let on_select = move |screen: Screen, _window: &mut Window, cx: &mut App| {
                let weak = select_weak.clone();
                weak.update(cx, |shell, cx| {
                    shell.select_screen(screen);
                    cx.notify();
                })
                .ok();
            };
            // S6: permanent rail on the left (56 px windowed, 184 px with labels maximized), then the
            // 44 px hairline top row over the scrollable screen. The reader above keeps the
            // full-width no-rail layout.
            root = root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(navbar::render(view, t, maximized, on_select))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(window_bar::render(
                                t,
                                maximized,
                                &bar_actions,
                                update_chip,
                                None,
                                screen_crumb.as_deref(),
                            ))
                            .child(screen_area),
                    ),
            );
        }

        // The document editor sits over everything, and the restore confirmation over it (R18).
        if let Some(editor) = self.editor.as_ref() {
            let known = library_authors(&self.state.entries, self.state.locale.as_str());
            let actions = editor_actions(&weak, t);
            for modal in document_editor::modals(document_editor::ModalsView {
                editor,
                entries: &self.state.entries,
                known_authors: &known,
                covers: &self.covers,
                window_width: self.state.window_width,
                t,
                actions: &actions,
                window: &*window,
            }) {
                root = root.child(modal);
            }
        }

        // The scoped removal confirmation sits over the whole window while Ajustes is open (S9).
        if self.state.view == View::Screen(Screen::Settings)
            && self.reader.is_none()
            && self.onboarding.is_none()
        {
            let actions = settings_library_actions(&weak);
            if let Some(modal) = settings_screen::removal_modal(&self.settings_library, t, &actions)
            {
                root = root.child(modal);
            }
        }

        // Historial's backups manager and its confirmations sit over the whole window (S3, S5).
        if self.state.view == View::Screen(Screen::History)
            && self.reader.is_none()
            && self.onboarding.is_none()
        {
            let actions = history_actions(&weak);
            if let Some(modal) = history_screen::history_modal(history_screen::HistoryModalView {
                state: &self.history,
                t,
                focus: &self.history_modal_focus,
                actions: &actions,
                viewport_height: window.viewport_size().height.to_f64() as f32,
            }) {
                root = root.child(modal);
            }
        }

        // The "What's new" modal sits above every screen and every other overlay (S1, S6).
        if self.state.pending_whats_new.is_some() {
            let dismiss = window_action(&weak, |shell, _window, _cx| shell.dismiss_whats_new());
            if let Some(modal) = whats_new::whats_new_modal(whats_new::WhatsNewView {
                state: &self.state,
                t,
                focus: &self.whats_new_focus,
                dismiss: &dismiss,
                viewport_height: window.viewport_size().height.to_f64() as f32,
                viewport_width: window.viewport_size().width.to_f64() as f32,
                maximized: window.is_maximized(),
            }) {
                root = root.child(modal);
            }
        }

        // Every cover this frame asked for and did not find starts its render now, off the UI thread.
        self.request_missing_covers(cx);

        root
    }
}

/// The bordered placeholder every route renders until T6–T9 fill its screen in.
fn placeholder_box() -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::space_2())
        .p(theme::space_4())
        .bg(theme::surface())
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_lg())
}

/// The stored layout the next window should open with, falling back to the default when the store
/// cannot be read — a failed read must never stop a window opening.
fn stored_window_layout() -> WindowLayout {
    open_store()
        .ok()
        .and_then(|store| commands::get_window_layout(&store).ok().flatten())
        .and_then(|key| WindowLayout::parse(&key))
        .unwrap_or(DEFAULT_WINDOW_LAYOUT)
}

/// The initial window size for `layout`: the 634 × 844 windowed frame in both states, which
/// `Shell::new` then maximizes for full screen.
pub(crate) fn initial_window_size_for(layout: WindowLayout) -> (f32, f32) {
    match layout {
        WindowLayout::Auto => (634.0, 844.0),
        preset => app_layout(preset)
            .window_size()
            .map(|(width, height)| (width as f32, height as f32))
            .unwrap_or((634.0, 844.0)),
    }
}

/// The options every Mirk window opens with: undecorated client bar, the shared app id and title, and
/// the minimum width the narrowest preset names (T20, S2).
fn main_window_options(bounds: Bounds<gpui::Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_decorations: Some(WindowDecorations::Client),
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        app_id: Some(app_id(cfg!(debug_assertions)).to_string()),
        window_min_size: Some(size(px(430.0), px(844.0))),
        ..Default::default()
    }
}

/// The placement a reopened window takes: the bounds it had when it hid, when those numbers can
/// place a window at all, else the caller's centred fallback (T24, S2).
///
/// X11, Windows and macOS honour the position; Wayland has no client-set toplevel position, so
/// there the compositor places the fresh window and this is only the size it asks for.
pub(crate) fn reopen_bounds<F>(
    saved: Option<Bounds<gpui::Pixels>>,
    centred: F,
) -> Bounds<gpui::Pixels>
where
    F: FnOnce() -> Bounds<gpui::Pixels>,
{
    match saved.filter(bounds_place_a_window) {
        Some(bounds) => bounds,
        None => centred(),
    }
}

/// Whether `bounds` names a real rectangle: finite origin and size, and a positive width and height.
fn bounds_place_a_window(bounds: &Bounds<gpui::Pixels>) -> bool {
    let values = [
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    ];
    values.iter().all(|value| value.is_finite())
        && f32::from(bounds.size.width) > 0.0
        && f32::from(bounds.size.height) > 0.0
}

/// Opens the main window at the size of the stored layout, reading it from the store first so the
/// first frame already has the right shape; a reopen after a hide returns to the bounds the last
/// window had, and a first run stays centred (T20, T24, S3).
pub(crate) fn open_main_window(cx: &mut App) {
    let layout = stored_window_layout();
    let (width, height) = initial_window_size_for(layout);
    // The maximised and preset arrangements come back through `Shell::new`'s layout pass, so only the
    // placement is chosen here.
    let bounds = reopen_bounds(platform::saved_bounds(cx), || {
        Bounds::centered(None, size(px(width), px(height)), cx)
    });
    cx.open_window(main_window_options(bounds), |window, cx| {
        cx.new(|cx| Shell::new(window, cx, true))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

/// Shows the application's window for a tray entry: brings an existing window forward, or opens a new
/// one after a real hide and routes it to `screen` when one was asked for (T20).
pub(crate) fn show_main_window(cx: &mut App, screen: Option<&'static str>) {
    let existing = cx
        .windows()
        .into_iter()
        .find_map(|handle| handle.downcast::<Shell>());
    if let Some(handle) = existing {
        let _ = handle.update(cx, |shell, window, cx| {
            if let Some(screen) = screen {
                if !shell.state.open_screen_request(screen) {
                    eprintln!("the tray asked for a screen this build does not know: {screen}");
                }
            }
            window.activate_window();
            shell.refresh_tray(window, cx, Some(true));
            cx.notify();
        });
        return;
    }
    platform::set_pending_screen(cx, screen);
    open_main_window(cx);
}

fn main() {
    // S5: an installed package carries pdfium inside its own layout; record that directory before
    // any reader or cover call can ask the resolver where the library lives.
    packaging::register_packaged_pdfium();
    // T20/T25: hiding removes the only window without ending the application, so closing the last
    // window must not quit on its own; only the tray menu's Quit (and the updater's restart) call
    // `cx.quit()`.
    application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx: &mut App| {
            theme::load_fonts(cx);
            cx.set_app_identity(app_id(cfg!(debug_assertions)), APP_NAME);
            open_main_window(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_carries_the_installed_app_id_and_name() {
        let bounds = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(634.0), px(844.0)),
        };
        let options = main_window_options(bounds);
        assert_eq!(app_id(false), "mirk");
        assert_eq!(app_id(true), "mirk-dev");
        assert_eq!(
            options.app_id.as_deref(),
            Some(app_id(cfg!(debug_assertions)))
        );
        assert_eq!(
            options
                .titlebar
                .as_ref()
                .and_then(|titlebar| titlebar.title.as_deref()),
            Some("Mirk")
        );
        assert!(matches!(
            options.window_decorations,
            Some(WindowDecorations::Client)
        ));
    }

    #[test]
    fn a_reopened_window_takes_the_bounds_it_hid_with() {
        let saved = Bounds {
            origin: point(px(120.0), px(80.0)),
            size: size(px(838.0), px(844.0)),
        };
        let chosen = reopen_bounds(Some(saved), || panic!("the centred fallback must not run"));
        assert_eq!(chosen.origin, point(px(120.0), px(80.0)));
        assert_eq!(chosen.size, size(px(838.0), px(844.0)));
    }

    #[test]
    fn a_first_window_with_no_saved_bounds_falls_back_to_the_centred_placement() {
        let centred = Bounds {
            origin: point(px(643.0), px(100.0)),
            size: size(px(634.0), px(844.0)),
        };
        assert_eq!(reopen_bounds(None, || centred), centred);
    }

    #[test]
    fn a_saved_bounds_that_cannot_place_a_window_falls_back_to_centred() {
        let centred = || Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(634.0), px(844.0)),
        };
        let unusable = [
            Bounds {
                origin: point(px(f32::NAN), px(10.0)),
                size: size(px(634.0), px(844.0)),
            },
            Bounds {
                origin: point(px(0.0), px(f32::INFINITY)),
                size: size(px(634.0), px(844.0)),
            },
            Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(f32::NAN), px(844.0)),
            },
            Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(634.0), px(0.0)),
            },
            Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(-634.0), px(844.0)),
            },
        ];
        for bounds in unusable {
            assert_eq!(reopen_bounds(Some(bounds), centred), centred());
        }
    }

    #[test]
    fn a_window_opens_centred_at_the_634_by_844_windowed_size_for_both_states() {
        assert_eq!(
            initial_window_size_for(WindowLayout::Columns3),
            (634.0, 844.0)
        );
        assert_eq!(initial_window_size_for(WindowLayout::Auto), (634.0, 844.0));
    }

    #[test]
    fn the_window_keeps_the_compact_430_px_minimum_width() {
        let bounds = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(634.0), px(844.0)),
        };
        let options = main_window_options(bounds);
        let min = options
            .window_min_size
            .expect("the window declares a minimum size");
        assert_eq!(f32::from(min.width), 430.0);
    }

    #[test]
    fn saving_the_editor_commits_a_typed_author_before_sending_the_list() {
        let opened = LibraryEntry {
            id: 7,
            path: "/library/seven.pdf".to_string(),
            title: "Original".to_string(),
            user_title: None,
            authors: vec!["Ursula K. Le Guin".to_string()],
            reader_authors: Vec::new(),
            pages: Some(200),
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        };
        let t = mirk_i18n::Locale::En.translate();

        let mut state = document_editor::EditorState::seed(std::slice::from_ref(&opened), &opened);
        state.remove_author("Ursula K. Le Guin");
        state.author_input = "Ada Lovelace".to_string();
        let (title, chips) = prepare_editor_save(&mut state, &t).expect("save payload");
        assert_eq!(title, "Original");
        assert_eq!(chips, vec!["Ada Lovelace"]);
        assert!(state.author_input.is_empty());

        let mut untouched =
            document_editor::EditorState::seed(std::slice::from_ref(&opened), &opened);
        untouched.author_input = "   ".to_string();
        let (_, chips) = prepare_editor_save(&mut untouched, &t).expect("save payload");
        assert_eq!(chips, vec!["Ursula K. Le Guin"]);
    }

    #[test]
    fn loads_the_next_library_batch_within_the_last_quarter_of_the_viewport() {
        // Deeper than the threshold: the reader is still reading the loaded batches.
        assert!(!library_scroll_should_load(0.0, 600.0, 800.0));
        assert!(!library_scroll_should_load(-399.0, 600.0, 800.0));
        // Exactly at the threshold and nearer the bottom the next batch loads.
        assert!(library_scroll_should_load(-400.0, 600.0, 800.0));
        assert!(library_scroll_should_load(-550.0, 600.0, 800.0));
        assert!(library_scroll_should_load(-600.0, 600.0, 800.0));
        // An offset clamped past the bottom still reads as at the bottom, never negative.
        assert!(library_scroll_should_load(-700.0, 600.0, 800.0));
        // Content that does not overflow yet loads on any scroll instead of looping.
        assert!(library_scroll_should_load(0.0, 0.0, 800.0));
        // Non-finite measurements never trigger a load.
        assert!(!library_scroll_should_load(f32::NAN, 600.0, 800.0));
        assert!(!library_scroll_should_load(0.0, f32::INFINITY, 800.0));
    }

    #[test]
    fn the_expanded_rail_only_narrows_the_width_the_screens_measure() {
        assert_eq!(effective_screen_width(Some(1440.0), false), Some(1440.0));
        assert_eq!(effective_screen_width(Some(1440.0), true), Some(1312.0));
        assert_eq!(effective_screen_width(None, false), None);
        assert_eq!(effective_screen_width(None, true), None);

        let windowed = book_grid::grid_geometry(
            WindowLayout::Columns3,
            effective_screen_width(Some(634.0), false),
        );
        assert_eq!(
            windowed,
            book_grid::grid_geometry(WindowLayout::Columns3, Some(634.0))
        );

        // Maximized at 1440 px: 1440 - 184 rail - 96 padding = 1160 px beside the expanded rail.
        let maximized = book_grid::grid_geometry(
            WindowLayout::Auto,
            effective_screen_width(Some(1440.0), true),
        );
        assert!((maximized.card_width - 148.571_43).abs() < 0.01);
    }

    #[test]
    fn window_shortcuts_switch_both_layout_directions_before_the_debounced_tick() {
        assert_eq!(
            layout_after_window_gesture(true, false, WindowLayout::Auto),
            Some(WindowLayout::Columns3)
        );
        assert_eq!(
            layout_after_window_gesture(false, true, WindowLayout::Columns3),
            Some(WindowLayout::Auto)
        );
        assert_eq!(
            layout_after_window_gesture(true, false, WindowLayout::Columns3),
            None,
            "an already windowed layout needs no correction"
        );
        assert_eq!(
            layout_after_window_gesture(false, true, WindowLayout::Auto),
            None,
            "an already maximized layout needs no correction"
        );
        assert_eq!(
            layout_after_window_gesture(true, true, WindowLayout::Auto),
            None,
            "a resize that is still maximized stays in the maximized layout"
        );
        assert_eq!(
            layout_after_window_gesture(false, false, WindowLayout::Auto),
            None,
            "a resize that is still restored does nothing"
        );
    }
}
