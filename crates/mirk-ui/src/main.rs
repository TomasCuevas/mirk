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
mod home_screen;
mod library_screen;
mod modal;
mod navbar;
mod packaging;
mod platform;
mod popover;
mod reader;
mod reconcile;
mod services;
mod settings_app_screen;
mod settings_library_screen;
mod settings_screen;
mod settings_window_screen;
mod state;
mod suggestion_cover;
mod suggestions_screen;
mod text_input;
mod theme;
mod tray;
mod updater;
mod window_bar;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::*, px, size, AnyElement, App, Bounds, Context, Div, QuitMode,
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
use mirk_library_model::suggestions::{SuggestionSort, SUGGESTION_SORTS};
use mirk_store::Store;
use mirk_ui_model::screens::{Screen, SettingsSection, View};
use mirk_ui_model::update::{checked, installing, UpdateState};
use mirk_ui_model::window::{
    reader_wide_mode, NavMode, ReaderFit, WindowLayout, DEFAULT_WINDOW_LAYOUT,
};

use crate::actions::StrAction;
use crate::book_card::CardAction;
use crate::covers::{CoverCache, CoverRequest};
use crate::document_editor::{Editor, EditorActions};
use crate::library_screen::{LibraryActions, LibraryState, SelectKind, WindowAction};
use crate::popover::PopoverKey;
use crate::reconcile::ReconcileDebounce;
use crate::state::AppState;
use crate::suggestions_screen::{SuggestionsActions, SuggestionsState};
use crate::text_input::{
    FieldImeOp, FieldKey, FieldKeyAction, FieldLink, FieldPointer, FieldPointerAction,
    FieldSnapshot,
};
/// The application identifier the desktop entry and the Wayland/X11 window share (T20, S2).
///
/// `mirk.desktop` installs itself under this basename with `StartupWMClass=mirk`, so the dock and
/// alt-tab group the window with the installed entry and draw its icon and "Mirk" name.
pub(crate) const APP_ID: &str = "mirk";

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
    /// Each Inicio carousel's scroll offset, kept across renders so its arrows and strip agree.
    carousel_scrollers: home_screen::CarouselScrollers,
    /// The data directory beside the database, when it can be resolved; the covers live inside it.
    data_directory: Option<PathBuf>,
    /// The covers directory and the requests the last frame recorded, shared by every screen (T12).
    covers: CoverCache,
    /// Biblioteca's own controls: the query, the author, the order and the page.
    library: LibraryState,
    /// Sugerencias' own controls, page and per-document previews.
    suggestions: SuggestionsState,
    /// Ajustes → Biblioteca's own controls, the scan's outcome and the confirmations it opens.
    settings_library: settings_library_screen::SettingsLibraryState,
    /// The open document editor, one dialog for the whole window (BookGrid's own editor).
    editor: Option<Editor>,
    /// The shell's one scrolling container, so turning a library page can return to the top (L73).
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
                search_edit.apply_ime(&mut controls.query, op);
            },
        );
        let suggestions_link = field_link(
            &weak,
            |shell| FieldSnapshot {
                text: shell.suggestions.controls.query.clone(),
                edit: shell.suggestions.search_edit.clone(),
            },
            |shell, op| {
                let SuggestionsState {
                    controls,
                    search_edit,
                    ..
                } = &mut shell.suggestions;
                search_edit.apply_ime(&mut controls.query, op);
            },
        );
        let folder_link = field_link(
            &weak,
            |shell| FieldSnapshot {
                text: shell.settings_library.folder.clone(),
                edit: shell.settings_library.folder_edit.clone(),
            },
            |shell, op| {
                let state = &mut shell.settings_library;
                state.folder_edit.apply_ime(&mut state.folder, op);
            },
        );

        Self {
            state,
            pending_update: None,
            store,
            carousel_scrollers: home_screen::CarouselScrollers::new(),
            data_directory,
            covers,
            library: LibraryState::new(cx, library_link),
            suggestions: SuggestionsState::new(cx, suggestions_link),
            settings_library: settings_library_screen::SettingsLibraryState::new(cx, folder_link),
            editor: None,
            screen_scroller: ScrollHandle::new(),
            reader: None,
            window_visible_active,
            reader_timer: None,
            reader_timer_deadline: None,
            _refresh_task: refresh,
            _reconcile_task: reconcile_task,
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
    /// state. Ajustes → Ventana and the bar's maximise control both call this, the one path the Svelte
    /// shell kept through `chooseWindowLayout` (T20, S2).
    fn choose_window_layout(
        &mut self,
        layout: WindowLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let persisted = match self.store.as_ref() {
            Some(store) => self.state.save_window_layout(store, layout),
            None => {
                self.state.window_layout = layout;
                if layout != WindowLayout::Auto {
                    self.state.last_preset = layout;
                }
                true
            }
        };
        if !persisted {
            return;
        }
        apply_window_layout(window, layout);
        self.state.window_width = Some(window.viewport_size().width.to_f64());
        self.state.window_maximized = Some(window.is_maximized());
        cx.notify();
    }

    /// Toggles the window between full screen and the reader's remembered preset — the bar's maximise
    /// control and its double click. Both follow the window's real state, never the stored preference
    /// alone (S20).
    fn toggle_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = state::maximize_control_layout(self.state.full_screen(), self.state.last_preset);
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
                            self.library.controls.author_choice = author;
                        }
                        SelectChoice::Sort(sort) => self.library.controls.sort = sort,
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

    /// Applies one keystroke to Sugerencias' open order selector (T15).
    fn suggestions_sort_key(&mut self, key: PopoverKey, cx: &mut Context<Self>) {
        if !self.suggestions.sort_open {
            return;
        }
        match key {
            PopoverKey::Up | PopoverKey::Down => {
                let highlight =
                    popover::step(self.suggestions.sort_highlight, SUGGESTION_SORTS.len(), key);
                self.suggestions.sort_highlight = highlight;
                if let Some(index) = highlight {
                    self.suggestions.sort_scroll.scroll_to_item(index);
                }
            }
            PopoverKey::Enter => {
                if let Some(sort) = self
                    .suggestions
                    .sort_highlight
                    .and_then(|index| SUGGESTION_SORTS.get(index).copied())
                {
                    self.suggestions.controls.sort = sort;
                }
                self.suggestions.sort_open = false;
                self.suggestions.sort_highlight = None;
            }
            PopoverKey::Escape => {
                self.suggestions.sort_open = false;
                self.suggestions.sort_highlight = None;
            }
            PopoverKey::None => {}
        }
        cx.notify();
    }

    /// The screen area over the current route, wiring its actions to this shell.
    fn screen_area(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t();
        let weak = cx.entity().downgrade();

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
                    let editor = Editor::open(&shell.state.entries, &entry, cx, links);
                    window.focus(&editor.modal_focus, cx);
                    shell.library.open_select = None;
                    shell.editor = Some(editor);
                    cx.notify();
                })
                .ok();
            }
        });
        let on_open_category: home_screen::CategoryAction = Rc::new({
            let weak = weak.clone();
            move |category, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    shell.state.navigate(View::Category(category));
                    cx.notify();
                })
                .ok();
            }
        });
        let on_navigate: home_screen::NavigateAction = Rc::new({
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
                        window_width: self.state.window_width,
                        t,
                        scrollers: &self.carousel_scrollers,
                        covers: &self.covers,
                        on_open_document: &on_open_document,
                        on_open_folder: &on_open_folder,
                        on_edit_document: &on_edit_document,
                        on_open_category: &on_open_category,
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
                        window_width: self.state.window_width,
                        t,
                        covers: &self.covers,
                        on_open_document: &on_open_document,
                        on_open_folder: &on_open_folder,
                        on_edit_document: &on_edit_document,
                        on_back: &on_back,
                    })
                }
                View::Screen(Screen::Library) => {
                    let suggestions_count = self.state.suggestions.as_ref().map(Vec::len);
                    let actions = LibraryActions {
                        open_document: on_open_document.clone(),
                        open_folder: on_open_folder.clone(),
                        edit_document: on_edit_document.clone(),
                        open_suggestions: window_action(&weak, |shell, _window, _cx| {
                            // Leaving the screen remounts it on the web shell, so its controls open
                            // afresh; the previews stay, because they are a fact about the documents.
                            shell.suggestions.reset();
                            shell.state.navigate(View::Suggestions);
                        }),
                        search_focus: window_action(&weak, |shell, window, cx| {
                            let handle = shell.library.search_focus.clone();
                            window.focus(&handle, cx);
                            shell.library.open_select = None;
                            shell.library.select_highlight = None;
                        }),
                        search_key: field_key_action(&weak, |shell, key, _window, cx| {
                            let LibraryState {
                                controls,
                                search_edit,
                                ..
                            } = &mut shell.library;
                            if !text_input::handle_clipboard_key(
                                &mut controls.query,
                                search_edit,
                                &key,
                                cx,
                            ) {
                                text_input::apply_field_key(&mut controls.query, search_edit, &key);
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
                                    shell.library.controls.author_choice = author;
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
                                    shell.library.controls.sort = sort;
                                    shell.library.open_select = None;
                                    shell.library.select_highlight = None;
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                        turn_to: {
                            let weak = weak.clone();
                            Rc::new(move |page: i64, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.library.controls.turn_to(page);
                                    // L73: the shell owns the one scrolling container, so turning a
                                    // page returns to the top.
                                    shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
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
                        window_width: self.state.window_width,
                        locale: self.state.locale.as_str(),
                        t,
                        covers: &self.covers,
                        suggestions_enabled: self.state.suggestions_enabled,
                        suggestions_count,
                        actions: &actions,
                        window: &mut *window,
                    })
                }
                View::Suggestions => {
                    self.request_suggestion_covers(cx);
                    let actions = SuggestionsActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.select_screen(Screen::Library);
                        }),
                        decide: {
                            let weak = weak.clone();
                            Rc::new(
                                move |id: i64, accept: bool, _window: &mut Window, cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        let outside = shell.t().get("app.outsideTauri");
                                        shell.state.run_decision(
                                            shell.store.as_ref(),
                                            id,
                                            accept,
                                            outside,
                                        );
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                        open_folder: Rc::new(
                            move |path: &str, _window: &mut Window, _cx: &mut App| {
                                let launcher = mirk_platform::backends().launcher;
                                if let Err(error) = commands::open_containing_folder(
                                    launcher.as_ref(),
                                    Path::new(path),
                                ) {
                                    eprintln!("the folder could not be opened: {error}");
                                }
                            },
                        ),
                        search_focus: window_action(&weak, |shell, window, cx| {
                            let handle = shell.suggestions.search_focus.clone();
                            window.focus(&handle, cx);
                            shell.suggestions.sort_open = false;
                            shell.suggestions.sort_highlight = None;
                        }),
                        search_key: field_key_action(&weak, |shell, key, _window, cx| {
                            let SuggestionsState {
                                controls,
                                search_edit,
                                ..
                            } = &mut shell.suggestions;
                            if !text_input::handle_clipboard_key(
                                &mut controls.query,
                                search_edit,
                                &key,
                                cx,
                            ) {
                                text_input::apply_field_key(&mut controls.query, search_edit, &key);
                            }
                        }),
                        search_pointer: field_pointer_action(
                            &weak,
                            |shell, pointer, _window, _cx| {
                                let SuggestionsState {
                                    controls,
                                    search_edit,
                                    ..
                                } = &mut shell.suggestions;
                                search_edit.pointer(&controls.query, &pointer);
                            },
                        ),
                        sort_key: {
                            let weak = weak.clone();
                            Rc::new(move |key: PopoverKey, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.suggestions_sort_key(key, cx);
                                })
                                .ok();
                            })
                        },
                        toggle_sort: window_action(&weak, |shell, window, cx| {
                            shell.suggestions.sort_highlight = None;
                            let opening = !shell.suggestions.sort_open;
                            shell.suggestions.sort_open = opening;
                            if opening {
                                let handle = shell.suggestions.sort_focus.clone();
                                window.focus(&handle, cx);
                            }
                        }),
                        choose_sort: {
                            let weak = weak.clone();
                            Rc::new(
                                move |sort: SuggestionSort, _window: &mut Window, cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        shell.suggestions.controls.sort = sort;
                                        shell.suggestions.sort_open = false;
                                        shell.suggestions.sort_highlight = None;
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                        turn_to: {
                            let weak = weak.clone();
                            Rc::new(move |page: i64, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    shell.suggestions.controls.turn_to(page);
                                    // L73: turning a page returns the shell's one scrolling
                                    // container to the top.
                                    shell.screen_scroller.set_offset(point(px(0.0), px(0.0)));
                                    cx.notify();
                                })
                                .ok();
                            })
                        },
                    };
                    suggestions_screen::render(
                        &self.suggestions,
                        self.state.suggestions.as_deref(),
                        self.state.suggestion_read_error.as_deref(),
                        self.state.suggestion_decision_error.as_deref(),
                        self.state.history_error.as_deref(),
                        self.state.detector,
                        self.state.deciding,
                        self.state.window_layout,
                        self.state.window_width,
                        self.state.locale.as_str(),
                        t,
                        &actions,
                        window,
                    )
                }
                View::Screen(Screen::Settings) => {
                    let open = {
                        let weak = weak.clone();
                        Rc::new(
                            move |section: SettingsSection, _window: &mut Window, cx: &mut App| {
                                weak.update(cx, |shell, cx| {
                                    if section == SettingsSection::Library {
                                        // The manual route is the one control the sub-screen owns, so
                                        // it opens afresh on every visit as the web component did.
                                        shell.settings_library.folder.clear();
                                        shell.settings_library.folder_edit.reset();
                                        shell.settings_library.manual_open = false;
                                    }
                                    shell.state.navigate(View::Settings(section));
                                    cx.notify();
                                })
                                .ok();
                            },
                        )
                    };
                    settings_screen::render(
                        &self.state.update,
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        open,
                    )
                }
                View::Settings(SettingsSection::App) => {
                    let actions = settings_app_screen::SettingsAppActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.state.select_screen(Screen::Settings);
                        }),
                        set_locale: {
                            let weak = weak.clone();
                            Rc::new(
                                move |locale: mirk_i18n::Locale,
                                      window: &mut Window,
                                      cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        match shell.store.as_ref() {
                                            Some(store) => shell.state.choose_locale(store, locale),
                                            None => shell.state.locale = locale,
                                        }
                                        // R1: the tray is re-worded so the language changes without a
                                        // restart, reading the visibility from the window as usual.
                                        shell.refresh_tray(window, cx, None);
                                        cx.notify();
                                    })
                                    .ok();
                                },
                            )
                        },
                        check_update: window_action(&weak, |shell, _window, cx| {
                            shell.start_update_check(cx);
                        }),
                        install_update: window_action(&weak, |shell, _window, cx| {
                            shell.start_update_install(cx);
                        }),
                    };
                    settings_app_screen::render(
                        self.state.locale,
                        Some(env!("CARGO_PKG_VERSION")),
                        &self.state.update,
                        t,
                        &actions,
                    )
                }
                View::Settings(SettingsSection::Window) => {
                    let actions = settings_window_screen::SettingsWindowActions {
                        back: window_action(&weak, |shell, _window, _cx| {
                            shell.state.select_screen(Screen::Settings);
                        }),
                        choose: {
                            let weak = weak.clone();
                            Rc::new(
                                move |layout: WindowLayout, window: &mut Window, cx: &mut App| {
                                    weak.update(cx, |shell, cx| {
                                        shell.choose_window_layout(layout, window, cx);
                                    })
                                    .ok();
                                },
                            )
                        },
                    };
                    settings_window_screen::render(
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        &actions,
                    )
                }
                View::Settings(SettingsSection::Library) => {
                    let actions = settings_library_actions(&weak);
                    settings_library_screen::render(
                        &self.settings_library,
                        self.state.folders.as_deref(),
                        self.state.folders_error.as_deref(),
                        self.state.suggestions_enabled,
                        self.state.window_layout,
                        self.state.window_width,
                        t,
                        &actions,
                        window,
                    )
                }
            }
        };

        div()
            .id("screen-scroller")
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen_scroller)
            .pt(theme::space_4())
            .pb(theme::space_4())
            .pl(theme::space_4())
            .pr(theme::space_4())
            .child(content)
    }

    /// Asks for the first-page preview of every suggestion on the current page that has not answered.
    ///
    /// The preview belongs to one document and is asked exactly once (L60): the queue is re-read on the
    /// interval, and a card that asked again on every read would render the same first page over and
    /// over for no new information. The render runs on a background thread so a preview never blocks
    /// the window.
    fn request_suggestion_covers(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.state.suggestions.as_deref() else {
            return;
        };
        let page = self.suggestions.controls.paged(
            list,
            self.state.locale.as_str(),
            self.state.window_layout,
        );
        let executor = cx.background_executor().clone();
        for suggestion in page.items {
            if self.suggestions.covers.contains_key(&suggestion.path) {
                continue;
            }
            if !self
                .suggestions
                .cover_requests
                .insert(suggestion.path.clone())
            {
                continue;
            }
            let path = suggestion.path.clone();
            let key = suggestion.path;
            let executor = executor.clone();
            cx.spawn(async move |this, cx| {
                let settled = executor
                    .spawn(async move {
                        commands::suggestion_cover(Path::new(&path))
                            .map_err(|error| error.to_string())
                    })
                    .await;
                this.update(cx, move |shell, cx| {
                    shell.suggestions.cover_requests.remove(&key);
                    shell
                        .suggestions
                        .covers
                        .insert(key.clone(), suggestion_cover::cover_preview(settled));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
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
        let requests = match self.reader.as_mut() {
            Some(reader) => reader.sync(viewport, layout),
            None => return,
        };
        self.spawn_reader_requests(requests, cx);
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

    /// Answers one reader key: Escape leaves concentration first and then the reader; the other keys
    /// page or scroll the pages.
    fn reader_key(&mut self, key: reader::ReaderKey, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Enters concentration: the chrome leaves and the window goes to real fullscreen (S8).
    fn enter_concentration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        reader.enter_concentration();
        if !window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        // One still-watch per concentration: the way out hides after two still seconds and reappears
        // when the pointer moves.
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let keep = weak
                .update(cx, |shell, cx| match shell.reader.as_mut() {
                    Some(reader) if reader.concentrating => {
                        if reader.hide_pill_if_still() {
                            cx.notify();
                        }
                        true
                    }
                    _ => false,
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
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
                    shell.enter_concentration(window, cx);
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
        pointer_moved: {
            let weak = weak.clone();
            Rc::new(move |_window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    if let Some(reader) = shell.reader.as_mut() {
                        if reader.reveal_pill() {
                            cx.notify();
                        }
                    }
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

/// What Ajustes → Biblioteca's controls do in the shell.
fn settings_library_actions(
    weak: &WeakEntity<Shell>,
) -> settings_library_screen::SettingsLibraryActions {
    settings_library_screen::SettingsLibraryActions {
        back: window_action(weak, |shell, _window, _cx| {
            shell.state.select_screen(Screen::Settings);
        }),
        open_folder: Rc::new(|path: &str, _window: &mut Window, _cx: &mut App| {
            let launcher = mirk_platform::backends().launcher;
            if let Err(error) = commands::open_folder(launcher.as_ref(), Path::new(path)) {
                eprintln!("the folder could not be opened: {error}");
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
                            shell.settings_library.refusal = None;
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
            // The modal closes before the call, so a failure cannot leave a stale confirmation on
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
        close_refusal: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.refusal = None;
        }),
        set_suggestions: {
            // T23: the switch takes effect at once in the shell — the entry leaves Biblioteca and
            // the queue leaves the state — and the store is written first so what the screen shows
            // cannot disagree with what was stored. The tray, updater and watcher keep running: this
            // is the suggestions queue's own consent, nothing else's.
            let weak = weak.clone();
            Rc::new(move |enabled: bool, _window: &mut Window, cx: &mut App| {
                weak.update(cx, |shell, cx| {
                    let store = shell.store.as_ref();
                    shell.state.choose_suggestions_enabled(store, enabled);
                    cx.notify();
                })
                .ok();
            })
        },
        scan: window_action(weak, |shell, window, cx| {
            run_scan(shell, window, cx);
        }),
        choose_folder: {
            // R11: the chooser runs off the UI thread because the native dialog blocks, and its answer
            // only fills the field — the scan is still the action that reads the folder.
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
                            let current = shell.settings_library.folder.clone();
                            shell.settings_library.folder =
                                settings_library_screen::folder_after_choice(&current, picked);
                            shell
                                .settings_library
                                .folder_edit
                                .jump_to_end(&shell.settings_library.folder);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                })
                .ok();
            })
        },
        toggle_manual: window_action(weak, |shell, _window, _cx| {
            shell.settings_library.manual_open = !shell.settings_library.manual_open;
        }),
        folder_focus: window_action(weak, |shell, window, cx| {
            let handle = shell.settings_library.folder_focus.clone();
            window.focus(&handle, cx);
        }),
        folder_key: field_key_action(weak, |shell, key, window, cx| {
            {
                let state = &mut shell.settings_library;
                if !text_input::handle_clipboard_key(
                    &mut state.folder,
                    &mut state.folder_edit,
                    &key,
                    cx,
                ) {
                    text_input::apply_field_key(&mut state.folder, &mut state.folder_edit, &key);
                }
            }
            if key == FieldKey::Enter {
                run_scan(shell, window, cx);
            }
        }),
        folder_pointer: field_pointer_action(weak, |shell, pointer, _window, _cx| {
            let state = &mut shell.settings_library;
            state.folder_edit.pointer(&state.folder, &pointer);
        }),
    }
}

/// Scans the folder the Biblioteca sub-screen holds (R22, R25).
///
/// A folder a watched one already covers is refused before anything is scanned, and the modal names
/// the folder that covers it. A scan that runs refreshes both views it can change: the library it
/// added documents to and the folder list that named it.
fn run_scan(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    if !settings_library_screen::can_scan(
        shell.settings_library.scanning,
        &shell.settings_library.folder,
    ) {
        return;
    }
    let path = shell.settings_library.folder.trim().to_string();
    let folders = shell.state.folders.clone().unwrap_or_default();
    if let Some(refusal) = settings_library_screen::refusal_for(&folders, &path) {
        shell.settings_library.refusal = Some(refusal);
        shell.settings_library.removal = None;
        let handle = shell.settings_library.modal_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
        return;
    }
    shell.settings_library.refusal = None;
    shell.settings_library.scanning = true;
    shell.settings_library.scan_error = None;
    shell.settings_library.scan_report = None;

    let outcome = match shell.store.as_ref() {
        Some(store) => {
            let identity = mirk_platform::backends().file_identity;
            commands::scan_path(store, identity.as_ref(), Path::new(&path))
                .map(state::scan_report_from_view)
                .map_err(state::failure_from_reason)
        }
        None => Err(mirk_library_model::library::failure_reason(
            Some(&shell.t().get("app.outsideTauri")),
            None,
        )),
    };
    match outcome {
        Ok(report) => {
            shell.settings_library.scan_report = Some(report);
            if let Some(store) = shell.store.as_ref() {
                shell.state.load_library(store);
                shell.state.load_folders(store);
                // The queue is read against the library, so the scan that just filled it has put any
                // suggestion for those documents out of date: re-read it now instead of leaving the
                // stale rows on screen until the next periodic tick (T21).
                shell.state.load_suggestions(store);
            }
        }
        Err(failure) => {
            eprintln!("the folder could not be scanned: {}", failure.reason);
            shell.settings_library.scan_error = Some(failure);
        }
    }
    shell.settings_library.scanning = false;
}

/// Sizes the GPUI window to the layout the reader just chose (S3, S20).
///
/// The store already holds the choice (`commands::set_window_layout`); this is the window taking it
/// now rather than on the next launch, the way the desktop shell applies it. Full screen maximizes
/// the window, which is what the compositor honours; a preset leaves the maximize state first and
/// then asks for the exact size the layout pins.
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

/// The interface model's layout as `mirk_app::layout`'s own enum.
fn app_layout(layout: WindowLayout) -> mirk_app::layout::WindowLayout {
    match layout {
        WindowLayout::Columns2 => mirk_app::layout::WindowLayout::Columns2,
        WindowLayout::Columns3 => mirk_app::layout::WindowLayout::Columns3,
        WindowLayout::Columns4 => mirk_app::layout::WindowLayout::Columns4,
        WindowLayout::Auto => mirk_app::layout::WindowLayout::Auto,
    }
}

/// Saves the editor's title and chips through the one command the store offers (R31, R42).
fn save_editor_title(shell: &mut Shell, t: &Translate) {
    let Some((title, chips)) = shell
        .editor
        .as_mut()
        .and_then(|editor| editor.state.title_to_save(t))
    else {
        return;
    };
    let Some(id) = shell.editor.as_ref().map(|editor| editor.state.id()) else {
        return;
    };
    let outcome = match shell.store.as_ref() {
        None => Err(t.get("app.outsideTauri")),
        Some(store) => commands::set_document_naming(store, id, Some(&title), Some(chips))
            .map_err(|error| error.to_string()),
    };
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.title_error = None;
            editor.state.accept_title(title);
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.title_error = Some(message),
    }
}

/// Runs one cover action and applies what it left behind, or keeps its failure on the editor.
fn run_editor_cover_action(
    shell: &mut Shell,
    t: &Translate,
    operation: impl FnOnce(&Store, &Path, i64) -> Result<(), String>,
    image_state: Option<(bool, bool)>,
) {
    let Some(editor) = shell.editor.as_ref() else {
        return;
    };
    let id = editor.state.id();
    let outcome = match (shell.store.as_ref(), shell.data_directory.as_deref()) {
        (Some(store), Some(directory)) => operation(store, directory, id),
        _ => Err(t.get("app.outsideTauri")),
    };
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.cover_error = None;
            if let Some((has, active)) = image_state {
                editor.state.accept_cover_image(has, active);
            }
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.cover_error = Some(message),
    }
}

/// Saves the cover page the editor's field means (R32, R20).
fn save_editor_cover_page(shell: &mut Shell, t: &Translate) {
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
    let Some(editor) = shell.editor.as_mut() else {
        return;
    };
    match outcome {
        Ok(()) => {
            editor.state.cover_error = None;
            editor.state.accept_cover_page(page);
            if let Some(store) = shell.store.as_ref() {
                shell.state.refresh_library(store);
            }
        }
        Err(message) => editor.state.cover_error = Some(message),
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
        close: window_action(weak, |shell, _window, _cx| {
            shell.editor = None;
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
        discard_text: window_action(weak, |shell, _window, _cx| {
            if let Some(editor) = shell.editor.as_mut() {
                editor.state.discard_text();
            }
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
        let weak = cx.entity().downgrade();
        let bar_actions = window_bar::BarActions {
            close: window_action(&weak, |shell, window, cx| shell.hide_window(window, cx)),
            toggle_maximize: window_action(&weak, |shell, window, cx| {
                shell.toggle_full_screen(window, cx)
            }),
        };

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::canvas())
            .text_color(theme::fg())
            .font_family(theme::FONT_SANS)
            .text_size(theme::text_base());

        if self.reader.is_some() {
            let actions = reader_actions(&weak);
            if let Some(reader) = self.reader.as_ref() {
                // S8: concentration draws no chrome at all, beginning with the strip that carries the
                // work and the window's controls.
                if !reader.concentrating {
                    let view_controls = if reader_wide_mode(self.state.window_layout) {
                        Some(reader::view_controls(reader, t, true, &actions))
                    } else {
                        None
                    };
                    root = root.child(window_bar::render(
                        t,
                        maximized,
                        &bar_actions,
                        Some(window_bar::ReaderChrome {
                            title: &reader.title,
                            byline: &reader.byline,
                            cover_path: reader.cover_path.as_deref(),
                            page: reader.current_page + 1,
                            total: reader.total,
                            layout: self.state.window_layout,
                            asking: reader.asking,
                            typed: &reader.typed,
                            typed_edit: &reader.typed_edit,
                            jump_input: &reader.typed_input,
                            jump_focus: &reader.jump_focus,
                            jump_focused: reader.jump_focus.is_focused(window),
                            view_controls,
                            on_back: actions.close.clone(),
                            on_jump_open: actions.jump_open.clone(),
                            on_jump_focus: actions.jump_focus.clone(),
                            on_jump_key: actions.jump_key.clone(),
                            on_jump_pointer: actions.jump_pointer.clone(),
                        }),
                    ));
                }
                root = root.child(reader::render(reader, t, &actions));
            }
        } else {
            let nav_mode = self.state.nav_mode();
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
            let body = if nav_mode == NavMode::Side {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(navbar::render(nav_mode, view, t, on_select))
                    .child(screen_area)
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(screen_area)
                    .child(navbar::render(nav_mode, view, t, on_select))
            };
            root = root
                .child(window_bar::render(t, maximized, &bar_actions, None))
                .child(body);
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

        // Ajustes → Biblioteca's confirmation and refusal sit over the whole window (R26, R27).
        if self.state.view == View::Settings(SettingsSection::Library) {
            let actions = settings_library_actions(&weak);
            for modal in settings_library_screen::modals(&self.settings_library, t, &actions) {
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

/// The initial window size for `layout`: the preset's pinned size, or the 634 × 844 restore frame for
/// full screen, which `Shell::new` then maximises (T20, S2).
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
        app_id: Some(APP_ID.to_string()),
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
            cx.set_app_identity(APP_ID, APP_NAME);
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
        assert_eq!(options.app_id.as_deref(), Some("mirk"));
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
    fn a_window_opens_at_the_size_its_stored_layout_pins() {
        assert_eq!(
            initial_window_size_for(WindowLayout::Columns2),
            (430.0, 844.0)
        );
        assert_eq!(
            initial_window_size_for(WindowLayout::Columns3),
            (634.0, 844.0)
        );
        assert_eq!(
            initial_window_size_for(WindowLayout::Columns4),
            (838.0, 844.0)
        );
        assert_eq!(initial_window_size_for(WindowLayout::Auto), (634.0, 844.0));
    }
}
