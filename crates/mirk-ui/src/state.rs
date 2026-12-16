//! The shell's own state and the rules that fill it from the store.
//!
//! `App.svelte` kept this orchestration in the view; here it is a value with no window in it, so the
//! shell renders what it holds and the loading rules can be checked without a display. Every read goes
//! through `mirk_app::commands`, the same functions the Tauri shell calls, and the pure decisions —
//! routing, hashes, the navbar's destination, the categories' titles, the window's layout rules and the
//! update states — come from `mirk_ui_model`/`mirk_library_model` rather than being re-derived here.

use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{
    category_entries, CountedDocument, CoverSource, FailureReason, HomeCategory, LibraryEntry,
    Progress, ScanFailure, ScanReport, HOME_CATEGORIES,
};
use mirk_library_model::suggestions::{self, DetectorBelief, Suggestion};
use mirk_store::Store;
use mirk_ui_model::screens::{
    category_title, hash_for_view, reader_origin, settings_section_title, view_from_hash,
    FolderRemoval, ReaderOrigin, Screen, View, WatchedFolder,
};
use mirk_ui_model::update::UpdateState;
use mirk_ui_model::window::{
    self as window_model, WindowLayout, DEFAULT_WINDOW_LAYOUT, RESTORE_WINDOW_LAYOUT,
};

/// What the shell knows about the application at one moment.
pub struct AppState {
    /// The interface language, defaulting to English until the store says otherwise.
    pub locale: mirk_i18n::Locale,
    /// The view currently routed to, resolved through `view_from_hash` from [`Self::hash`].
    pub view: View,
    /// The hash that names [`Self::view`]. Native has no address bar, but keeping the hash makes one
    /// navigation path for the navbar, a category, a settings row and a tray request, as on the web shell.
    pub hash: String,
    /// The user's library rows, already resolved by the core and converted to the model shape.
    pub entries: Vec<LibraryEntry>,
    /// True while the first library read is running.
    pub library_loading: bool,
    /// The listing's failure, carrying the log's reason and the catalogue code.
    pub library_error: Option<FailureReason>,
    /// The watched folders, or `None` while the store has not answered.
    pub folders: Option<Vec<WatchedFolder>>,
    /// The watched folders' read failure, in the store's words for the log.
    pub folders_error: Option<String>,
    /// Whether the reader has suggestions on. Off, the queue is never read and the Sugerencias
    /// route is not a destination; nothing stored is on, the same rule as the stored setting.
    pub suggestions_enabled: bool,
    /// The suggestion queue, or `None` while it has not answered.
    pub suggestions: Option<Vec<Suggestion>>,
    /// The queue could not be read.
    pub suggestion_read_error: Option<String>,
    /// A decision could not be recorded.
    pub suggestion_decision_error: Option<String>,
    /// The desktop history could not be read this run.
    pub history_error: Option<String>,
    /// What the machine's open-document detector has answered.
    pub detector: DetectorBelief,
    /// True while a suggestion decision is being recorded.
    pub deciding: bool,
    /// The update state the shell drives from the signed updater (T12B).
    pub update: UpdateState,
    /// The reader's stored window layout, and the size that arranges the grid.
    pub window_layout: WindowLayout,
    /// The windowed layout the maximise control returns to.
    pub last_preset: WindowLayout,
    /// The measured width in logical pixels, or `None` before the window has been measured.
    pub window_width: Option<f64>,
    /// Whether the window manager says the window is maximized, or `None` when unknown.
    pub window_maximized: Option<bool>,
    /// The open document, when a reader has taken the window (T10 fills its view).
    pub reading: Option<LibraryEntry>,
    /// The screen the open document was requested from.
    #[allow(dead_code)]
    pub reading_from: ReaderOrigin,
    /// A store that could not be opened. It is a screen-level error, never a panic.
    pub store_error: Option<FailureReason>,
}

impl AppState {
    /// The state before the store has answered: Inicio, English, loading, and the default layout.
    pub fn new() -> Self {
        Self {
            locale: mirk_i18n::Locale::En,
            view: view_from_hash(""),
            hash: String::new(),
            entries: Vec::new(),
            library_loading: true,
            library_error: None,
            folders: None,
            folders_error: None,
            suggestions_enabled: true,
            suggestions: None,
            suggestion_read_error: None,
            suggestion_decision_error: None,
            history_error: None,
            detector: DetectorBelief::Unknown,
            deciding: false,
            update: UpdateState::Idle,
            window_layout: DEFAULT_WINDOW_LAYOUT,
            last_preset: RESTORE_WINDOW_LAYOUT,
            window_width: None,
            window_maximized: None,
            reading: None,
            reading_from: ReaderOrigin::Library,
            store_error: None,
        }
    }

    /// Loads every fact the shell owns from an opened store, in the order `App.svelte`'s mount used.
    pub(crate) fn load(&mut self, store: &Store) {
        self.load_language(store);
        self.load_window_layout(store);
        self.load_window_preset(store);
        self.load_library(store);
        self.load_folders(store);
        self.load_suggestions_enabled(store);
        self.load_suggestion_queue(store);
    }

    /// Records a store-open failure as screen state and stops the first-read loader.
    pub(crate) fn set_store_error(&mut self, failure: FailureReason) {
        eprintln!("the store could not be opened: {}", failure.reason);
        self.library_loading = false;
        self.store_error = Some(failure);
    }

    /// Reads the stored language; an unknown value or a failed read leaves English standing.
    pub(crate) fn load_language(&mut self, store: &Store) {
        match commands::get_language(store) {
            Ok(Some(language)) => {
                if let Some(locale) = mirk_i18n::Locale::parse(&language) {
                    self.locale = locale;
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("the stored language could not be read: {error}"),
        }
    }

    /// Reads the stored window layout; a failed read leaves the default and reports it.
    pub(crate) fn load_window_layout(&mut self, store: &Store) {
        match commands::get_window_layout(store) {
            Ok(Some(key)) => {
                if let Some(layout) = WindowLayout::parse(&key) {
                    self.window_layout = layout;
                    if layout != WindowLayout::Auto {
                        self.last_preset = layout;
                    }
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("the stored window layout could not be read: {error}"),
        }
    }

    /// Reads the remembered windowed layout through `mirk_app::layout`'s own fallback rule.
    ///
    /// This is the GPUI shell's `get_window_preset`: `mirk-app` owns both the setting key and the
    /// fallback (`layout::preset`), so the interface and the desktop process cannot answer "which rows
    /// does restore return to" differently.
    pub(crate) fn load_window_preset(&mut self, store: &Store) {
        match store.get_setting(mirk_app::layout::PRESET_SETTING) {
            Ok(stored) => {
                self.last_preset = layout_from_app(mirk_app::layout::preset(stored.as_deref()));
            }
            Err(error) => eprintln!("the stored window preset could not be read: {error}"),
        }
    }

    /// Reads the library rows, raising the loading state; a failure is the listing's failure state.
    pub(crate) fn load_library(&mut self, store: &Store) {
        self.library_loading = true;
        self.library_error = None;
        match commands::library_entries(store) {
            Ok(entries) => {
                self.entries = entries.into_iter().map(entry_from_view).collect();
            }
            Err(error) => {
                let failure = failure_from_reason(commands::library_failure(error));
                eprintln!("the library could not be read: {}", failure.reason);
                self.library_error = Some(failure);
            }
        }
        self.library_loading = false;
    }

    /// Re-reads the library without raising the loading state, the silent path the interval uses.
    pub(crate) fn refresh_library(&mut self, store: &Store) {
        match commands::library_entries(store) {
            Ok(entries) => {
                self.entries = entries.into_iter().map(entry_from_view).collect();
                self.library_error = None;
            }
            Err(error) => {
                let failure = failure_from_reason(commands::library_failure(error));
                eprintln!("the library could not be re-read: {}", failure.reason);
                self.library_error = Some(failure);
            }
        }
    }

    /// Reads the watched folders; `None` stays the "still reading" state until the store answers.
    pub(crate) fn load_folders(&mut self, store: &Store) {
        self.folders_error = None;
        match commands::watched_folders(store) {
            Ok(folders) => {
                self.folders = Some(folders.into_iter().map(folder_from_view).collect());
            }
            Err(error) => {
                eprintln!("the watched folders could not be read: {error}");
                self.folders_error = Some(error.to_string());
            }
        }
    }

    /// Reads the stored suggestions switch; a failed read leaves it on and reports the read.
    ///
    /// Nothing stored is on: an installation that never chose keeps observing what the reader
    /// opens, which is the rule `commands::get_suggestions_enabled` owns.
    pub(crate) fn load_suggestions_enabled(&mut self, store: &Store) {
        match commands::get_suggestions_enabled(store) {
            Ok(enabled) => self.suggestions_enabled = enabled,
            Err(error) => {
                eprintln!("the suggestions setting could not be read: {error}");
                self.suggestions_enabled = true;
            }
        }
    }

    /// Stores the reader's switch and applies it to the shell at once (T23).
    ///
    /// Off, the queue leaves the shell's state and the Sugerencias route stops being a destination;
    /// on, the queue is read again through [`Self::load_suggestions`], the one queue path the
    /// periodic refresh uses, so the rows the store kept waiting reappear without a restart. The
    /// store is written first so what the interface shows cannot disagree with what it stored.
    pub(crate) fn choose_suggestions_enabled(&mut self, store: Option<&Store>, enabled: bool) {
        self.suggestions_enabled = enabled;
        match store {
            Some(store) => {
                if let Err(error) = commands::set_suggestions_enabled(store, enabled) {
                    eprintln!("the suggestions setting could not be stored: {error}");
                }
                self.load_suggestions(store);
            }
            None => self.clear_suggestion_queue(),
        }
        // The route resolves through the same rule navigation uses, so a shell standing on
        // Sugerencias when the switch goes off lands on Biblioteca rather than on nothing.
        self.navigate(visible_view(self.view, self.suggestions_enabled));
    }

    /// Drops everything the shell held about the queue, leaving the store untouched.
    fn clear_suggestion_queue(&mut self) {
        self.suggestions = None;
        self.suggestion_read_error = None;
        self.suggestion_decision_error = None;
    }

    /// The startup queue fill: history first, then the queue, as `App.svelte` orders it.
    pub(crate) fn load_suggestion_queue(&mut self, store: &Store) {
        self.observe_recent_documents(store);
        self.load_suggestions(store);
    }

    /// Reads the desktop's recent history once per run; its return count is diagnostic, not the queue.
    pub(crate) fn observe_recent_documents(&mut self, store: &Store) {
        let backends = mirk_platform::backends();
        match commands::observe_recent_documents(store, backends.recent_documents.as_ref()) {
            Ok(_) => self.history_error = None,
            Err(error) => {
                eprintln!("the recent documents could not be read: {error}");
                self.history_error = Some(error.to_string());
            }
        }
    }

    /// Re-reads the suggestion queue and asks the detector when its answer is not yet definitive.
    ///
    /// Off means off (T23): while suggestions are disabled nothing is read and the state stays
    /// empty, so neither the startup fill nor the periodic refresh can put rows back on screen.
    pub(crate) fn load_suggestions(&mut self, store: &Store) {
        if !self.suggestions_enabled {
            self.clear_suggestion_queue();
            return;
        }
        self.load_suggestion_capability();
        self.suggestion_read_error = None;
        self.suggestion_decision_error = None;
        match commands::list_suggestions(store) {
            Ok(list) => {
                self.suggestions = Some(list.into_iter().map(suggestion_from_view).collect());
            }
            Err(error) => {
                eprintln!("the suggestions could not be read: {error}");
                self.suggestion_read_error = Some(error.to_string());
            }
        }
    }

    /// Asks the detector until it answers definitively; a failed ask never becomes a claim.
    fn load_suggestion_capability(&mut self) {
        if suggestions::detector_settled(self.detector) {
            return;
        }
        let backends = mirk_platform::backends();
        let view = commands::suggestion_detector(backends.open_documents.as_ref());
        self.detector = suggestions::detector_belief(Some(&view.availability));
    }

    /// Reads the stored language and writes the chosen one, keeping the switch on a write failure.
    pub(crate) fn choose_locale(&mut self, store: &Store, next: mirk_i18n::Locale) {
        self.locale = next;
        if let Err(error) = commands::set_language(store, next.as_str()) {
            eprintln!("the language could not be stored: {error}");
        }
    }

    /// Applies a chosen layout to the state and the store, re-reading the store when the write fails.
    ///
    /// A windowed choice is also remembered as the preset, because full screen is not a preset and
    /// choosing it must leave the rows restore returns to untouched (`mirk_app::layout`).
    pub(crate) fn save_window_layout(&mut self, store: &Store, next: WindowLayout) -> bool {
        if next != WindowLayout::Auto {
            self.last_preset = next;
        }
        self.window_layout = next;

        if let Err(error) = commands::set_window_layout(store, next.as_str()) {
            eprintln!("the window layout could not be applied: {error}");
            self.load_window_layout(store);
            self.load_window_preset(store);
            return false;
        }
        if next != WindowLayout::Auto {
            if let Err(error) = store.set_setting(mirk_app::layout::PRESET_SETTING, next.as_str()) {
                eprintln!("the window preset could not be stored: {error}");
            }
        }
        true
    }

    /// Routes to a view by writing its hash and resolving it back, the way the web shell navigated.
    ///
    /// With suggestions disabled, Sugerencias is not a destination: the request resolves to
    /// Biblioteca through [`visible_view`], and the hash names where the shell really is.
    pub(crate) fn navigate(&mut self, view: View) {
        let resolved = visible_view(view, self.suggestions_enabled);
        self.hash = hash_for_view(resolved);
        self.view = view_from_hash(&self.hash);
    }

    /// Routes to one of the navbar's three screens.
    pub(crate) fn select_screen(&mut self, screen: Screen) {
        self.navigate(View::Screen(screen));
    }

    /// Handles an external `open-screen` request (the tray in T12): unknown names are ignored.
    #[allow(dead_code)]
    pub(crate) fn open_screen_request(&mut self, requested: &str) -> bool {
        match Screen::parse(requested) {
            Some(screen) => {
                self.select_screen(screen);
                true
            }
            None => false,
        }
    }

    /// The navigation's arrangement for the stored layout and measured width (the 838 px line).
    pub(crate) fn nav_mode(&self) -> window_model::NavMode {
        window_model::nav_mode(self.window_layout, self.window_width)
    }

    /// Whether the window is really in the full-screen arrangement, as the bar and grid draw it.
    pub(crate) fn full_screen(&self) -> Option<bool> {
        window_model::full_screen(self.window_maximized, self.window_width)
    }

    /// Opens a document in the reader from the current screen, recording that origin.
    #[allow(dead_code)]
    pub(crate) fn open_document(&mut self, entry: LibraryEntry) {
        self.reading_from = reader_origin(self.view);
        self.reading = Some(entry);
    }

    /// Leaves the reader back to the screen the document came from (S17).
    #[allow(dead_code)]
    pub(crate) fn close_reader(&mut self) {
        self.reading = None;
        let screen = match self.reading_from {
            ReaderOrigin::Home => Screen::Home,
            ReaderOrigin::Library => Screen::Library,
        };
        self.select_screen(screen);
    }

    /// The three Inicio carousels, measured against one instant so "a long time" cannot differ between them.
    pub(crate) fn home_sections(&self, now: i64) -> [(HomeCategory, Vec<LibraryEntry>); 3] {
        HOME_CATEGORIES.map(|category| (category, category_entries(&self.entries, category, now)))
    }

    /// One category's full list, measured against the same instant as Inicio's carousels.
    pub(crate) fn category_items(&self, category: HomeCategory, now: i64) -> Vec<LibraryEntry> {
        category_entries(&self.entries, category, now)
    }

    /// The periodic re-read: the listing silently and the queue, never the history again.
    pub(crate) fn refresh_periodic(&mut self, store: &Store) {
        self.refresh_library(store);
        self.load_suggestions(store);
    }

    /// Records one suggestion decision through the store and applies its answer.
    ///
    /// The order after a recorded decision is `App.svelte`'s: the row leaves the list at once — the
    /// backend refuses a second decision, so leaving it visible would offer a promise the application
    /// cannot keep — accepting also re-reads the library without raising the loading state, and the
    /// queue is asked again either way. A failed decision keeps the row and states its reason.
    pub(crate) fn run_decision(
        &mut self,
        store: Option<&Store>,
        id: i64,
        accept: bool,
        outside: String,
    ) {
        self.suggestion_decision_error = None;
        self.deciding = true;
        let settled = match store {
            None => Err(outside),
            Some(store) => {
                let result = if accept {
                    let identity = mirk_platform::backends().file_identity;
                    commands::accept_suggestion(store, identity.as_ref(), id)
                } else {
                    commands::discard_suggestion(store, id)
                };
                result.map_err(|error| error.to_string())
            }
        };
        self.deciding = false;
        match suggestions::suggestion_outcome(settled, id) {
            suggestions::SuggestionOutcome::Failed { message, .. } => {
                self.suggestion_decision_error = Some(message);
            }
            suggestions::SuggestionOutcome::Decided { id } => {
                if let Some(list) = self.suggestions.as_mut() {
                    *list = suggestions::without_suggestion(list, id);
                }
                if accept {
                    if let Some(store) = store {
                        self.refresh_library(store);
                    }
                }
                if let Some(store) = store {
                    self.load_suggestions(store);
                }
            }
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// The catalogue title one view's placeholder states.
#[allow(dead_code)]
pub(crate) fn view_title(view: View, t: &Translate) -> String {
    match view {
        View::Screen(Screen::Home) => t.get("home.heading"),
        View::Screen(Screen::Library) => t.get("library.heading"),
        View::Screen(Screen::Settings) => t.get("settings.heading"),
        View::Category(category) => category_title(category, t),
        View::Settings(section) => settings_section_title(section, t),
        View::Suggestions => t.get("suggestion.heading"),
    }
}

/// The view the shell may actually show for a requested one (T23).
///
/// One rule, used by navigation and by the switch itself: while suggestions are disabled the
/// Sugerencias route is unreachable, so entering it anyway lands on Biblioteca — the screen the
/// queue is reached from — instead of on a queue nobody asked to see.
pub(crate) fn visible_view(view: View, suggestions_enabled: bool) -> View {
    match view {
        View::Suggestions if !suggestions_enabled => View::Screen(Screen::Library),
        other => other,
    }
}

/// The failure a labelled command answer stands for, keeping the code the screen translates.
pub(crate) fn failure_from_reason(view: commands::ReasonView) -> FailureReason {
    FailureReason {
        reason: view.reason,
        reason_code: Some(view.reason_code),
    }
}

/// The layout the bar's maximise control chooses next (T20, S2).
///
/// A window that really is full screen comes back to the reader's preset; anything else — including a
/// state not known yet — asks for full screen, because that is the only thing the unpressed control
/// can mean. The decision is the Svelte shell's `toggleWindowLayout`, kept as a value so the bar and
/// the model cannot disagree about which way the control toggles.
pub(crate) fn maximize_control_layout(
    full_screen: Option<bool>,
    last_preset: WindowLayout,
) -> WindowLayout {
    if full_screen == Some(true) {
        last_preset
    } else {
        WindowLayout::Auto
    }
}

/// Converts `mirk_app::layout`'s layout name back to the interface model's.
pub(crate) fn layout_from_app(layout: mirk_app::layout::WindowLayout) -> WindowLayout {
    match layout {
        mirk_app::layout::WindowLayout::Columns2 => WindowLayout::Columns2,
        mirk_app::layout::WindowLayout::Columns3 => WindowLayout::Columns3,
        mirk_app::layout::WindowLayout::Columns4 => WindowLayout::Columns4,
        mirk_app::layout::WindowLayout::Auto => WindowLayout::Auto,
    }
}

/// One library row from the command's view shape to the model shape the screens consume.
pub(crate) fn entry_from_view(view: commands::LibraryEntryView) -> LibraryEntry {
    LibraryEntry {
        id: view.id,
        path: view.path,
        title: view.title,
        user_title: view.user_title,
        authors: view.authors,
        reader_authors: view.reader_authors,
        pages: view.pages,
        progress: view.progress.map(progress_from_view),
        cover_page: view.cover_page,
        cover_image: view.cover_image,
        cover_source: view.cover_source.as_deref().and_then(cover_source_from_str),
    }
}

/// One progress row from the command's view shape to the model shape.
fn progress_from_view(view: commands::ProgressView) -> Progress {
    Progress {
        page: view.page,
        total: view.total,
        source: view.source,
        confidence: view.confidence,
        recorded_at: view.recorded_at,
        read_at: view.read_at,
    }
}

/// The cover source a stored word names; an unknown word is no source, as a pre-choice library was.
fn cover_source_from_str(value: &str) -> Option<CoverSource> {
    match value {
        "page" => Some(CoverSource::Page),
        "image" => Some(CoverSource::Image),
        _ => None,
    }
}

/// What removing one watch would take, from the command's view shape to the screens' own shape.
pub(crate) fn folder_removal_from_view(view: commands::FolderRemovalView) -> FolderRemoval {
    FolderRemoval {
        folder: folder_from_view(view.folder),
        documents: view.documents,
        kept: view.kept,
    }
}

/// One scan report from the command's view shape to the model shape the screen renders.
pub(crate) fn scan_report_from_view(view: commands::ScanReportView) -> ScanReport {
    ScanReport {
        root: view.root,
        discovered: view.discovered,
        counted: view
            .counted
            .into_iter()
            .map(|document| CountedDocument {
                path: document.path,
                pages: document.pages,
                title: document.title,
                author: document.author,
            })
            .collect(),
        skipped: view.skipped,
        failures: view
            .failures
            .into_iter()
            .map(|failure| ScanFailure {
                path: failure.path,
                reason: failure.reason,
                reason_code: Some(failure.reason_code),
            })
            .collect(),
    }
}

/// One watched folder from the command's view shape to the screens' own shape.
fn folder_from_view(view: commands::WatchedFolderView) -> WatchedFolder {
    WatchedFolder {
        id: view.id,
        path: view.path,
        recursive: view.recursive,
        enabled: view.enabled,
    }
}

/// One suggestion from the command's view shape to the model shape.
fn suggestion_from_view(view: commands::SuggestionView) -> Suggestion {
    Suggestion {
        id: view.id,
        path: view.path,
        seen_count: view.seen_count,
        first_seen_at: view.first_seen_at,
        history_at: view.history_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_ui_model::screens::{navbar_screen, HomeCategory, SettingsSection};

    fn every_view() -> Vec<View> {
        vec![
            View::Screen(Screen::Home),
            View::Screen(Screen::Library),
            View::Screen(Screen::Settings),
            View::Category(HomeCategory::InProgress),
            View::Category(HomeCategory::Finished),
            View::Category(HomeCategory::Stale),
            View::Settings(SettingsSection::Library),
            View::Settings(SettingsSection::Window),
            View::Settings(SettingsSection::App),
            View::Suggestions,
        ]
    }

    #[test]
    fn every_view_resolves_through_its_hash_and_its_navbar_destination() {
        let mut state = AppState::new();
        for view in every_view() {
            state.navigate(view);
            assert_eq!(state.view, view, "navigation resolves {view:?}");
            assert_eq!(state.hash, hash_for_view(view));
            assert_eq!(state.view, view_from_hash(&state.hash));
            assert_eq!(navbar_screen(state.view), navbar_screen(view));
        }
    }

    #[test]
    fn every_view_states_a_title_in_both_languages() {
        for view in every_view() {
            for locale in [Locale::En, Locale::Es] {
                let title = view_title(view, &locale.translate());
                assert!(!title.trim().is_empty(), "{view:?} in {locale:?}");
                assert!(!title.starts_with("home."), "{title}");
                assert!(!title.starts_with("settings."), "{title}");
                assert!(!title.starts_with("suggestion."), "{title}");
            }
        }
    }

    #[test]
    fn a_tray_screen_request_moves_only_for_a_known_screen() {
        let mut state = AppState::new();
        assert!(state.open_screen_request("settings"));
        assert_eq!(state.view, View::Screen(Screen::Settings));
        assert_eq!(state.hash, "#/settings");
        assert!(!state.open_screen_request("nonsense"));
        assert_eq!(state.view, View::Screen(Screen::Settings));
    }

    #[test]
    fn loading_reads_language_layout_preset_and_rows_from_the_store() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_language(&store, "es").expect("store Spanish");
        commands::set_window_layout(&store, "columns-2").expect("store columns-2");
        store
            .set_setting(mirk_app::layout::PRESET_SETTING, "columns-4")
            .expect("store preset");

        let mut state = AppState::new();
        state.load_language(&store);
        state.load_window_layout(&store);
        state.load_window_preset(&store);
        state.load_library(&store);
        state.load_folders(&store);

        assert_eq!(state.locale, Locale::Es);
        assert_eq!(state.window_layout, WindowLayout::Columns2);
        assert_eq!(state.last_preset, WindowLayout::Columns4);
        assert!(!state.library_loading);
        assert!(state.library_error.is_none());
        assert!(state.entries.is_empty());
        assert_eq!(state.folders, Some(Vec::new()));
        assert!(state.folders_error.is_none());
    }

    #[test]
    fn a_fresh_store_keeps_english_full_screen_and_three_per_row_restore() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();
        state.load_language(&store);
        state.load_window_layout(&store);
        state.load_window_preset(&store);

        assert_eq!(state.locale, Locale::En);
        assert_eq!(state.window_layout, WindowLayout::Auto);
        assert_eq!(state.last_preset, WindowLayout::Columns3);
    }

    #[test]
    fn choosing_a_windowed_layout_remembers_it_as_the_preset_and_full_screen_keeps_it() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();

        assert!(state.save_window_layout(&store, WindowLayout::Columns4));
        assert_eq!(
            commands::get_window_layout(&store).expect("read layout"),
            Some("columns-4".to_string())
        );
        assert!(state.save_window_layout(&store, WindowLayout::Auto));
        assert_eq!(
            commands::get_window_layout(&store).expect("read layout"),
            Some("auto".to_string())
        );
        assert_eq!(state.last_preset, WindowLayout::Columns4);
        assert_eq!(
            store
                .get_setting(mirk_app::layout::PRESET_SETTING)
                .expect("read preset"),
            Some("columns-4".to_string())
        );
    }

    #[test]
    fn the_maximise_control_toggles_between_full_screen_and_the_remembered_preset() {
        use window_model::WindowLayout as Layout;
        assert_eq!(
            maximize_control_layout(Some(true), Layout::Columns2),
            Layout::Columns2
        );
        assert_eq!(
            maximize_control_layout(Some(false), Layout::Columns4),
            Layout::Auto
        );
        assert_eq!(
            maximize_control_layout(None, Layout::Columns3),
            Layout::Auto
        );
    }

    #[test]
    fn a_store_error_is_screen_state_and_stops_the_first_load() {
        let mut state = AppState::new();
        assert!(state.library_loading);
        state.set_store_error(FailureReason {
            reason: "the database is locked".to_string(),
            reason_code: Some("store-locked".to_string()),
        });
        assert!(!state.library_loading);
        assert_eq!(
            state
                .store_error
                .as_ref()
                .and_then(|failure| failure.reason_code.as_deref()),
            Some("store-locked")
        );
    }

    #[test]
    fn the_navbar_arrangement_uses_the_838_px_line_and_the_measured_width() {
        let mut state = AppState::new();
        state.window_layout = WindowLayout::Auto;
        state.window_width = Some(837.0);
        assert_eq!(state.nav_mode(), window_model::NavMode::Bottom);
        state.window_width = Some(838.0);
        assert_eq!(state.nav_mode(), window_model::NavMode::Side);
        state.window_layout = WindowLayout::Columns4;
        assert_eq!(state.nav_mode(), window_model::NavMode::Bottom);
    }

    #[test]
    fn groups_the_library_into_the_three_carousels_with_the_models_own_rules() {
        use mirk_library_model::library::Progress;
        let mut state = AppState::new();
        let now = 1_000_000_000i64;
        let progress = |page: u32, read_at: Option<i64>| {
            Some(Progress {
                page,
                total: Some(10),
                source: "native".to_string(),
                confidence: "exact".to_string(),
                recorded_at: read_at,
                read_at,
            })
        };
        let entry = |id: i64, title: &str, progress| LibraryEntry {
            id,
            path: format!("/library/{id}.pdf"),
            title: title.to_string(),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: Some(10),
            progress,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        };
        state.entries = vec![
            entry(1, "Reading", progress(2, Some(now))),
            entry(2, "Done", progress(9, Some(now))),
            entry(3, "Forgotten", progress(2, Some(now - 31 * 24 * 60 * 60))),
        ];

        let sections = state.home_sections(now);
        assert_eq!(
            sections.each_ref().map(|(category, _)| *category),
            HOME_CATEGORIES
        );
        let titles: Vec<Vec<String>> = sections
            .iter()
            .map(|(_, items)| items.iter().map(|item| item.title.clone()).collect())
            .collect();
        assert_eq!(titles[0], ["Reading", "Forgotten"]);
        assert_eq!(titles[1], ["Done"]);
        assert_eq!(titles[2], ["Forgotten"]);
        assert_eq!(state.category_items(HomeCategory::Finished, now).len(), 1);
    }

    #[test]
    fn a_discarded_suggestion_leaves_the_queue_and_an_unrecorded_one_states_its_reason() {
        let store = Store::open_in_memory().expect("in-memory store");
        let id = store
            .record_suggestion("/docs/missing.pdf")
            .expect("record a suggestion");
        let mut state = AppState::new();
        state.load_suggestions(&store);
        assert_eq!(state.suggestions.as_ref().map(Vec::len), Some(1));

        // A decision the store cannot record keeps the row and states the reason the screen shows.
        state.suggestion_decision_error = Some("a previous cycle's sentence".to_string());
        state.run_decision(Some(&store), id, true, "outside".to_string());
        let message = state
            .suggestion_decision_error
            .clone()
            .expect("a failure sentence");
        assert!(message.contains("no longer exists"), "{message}");
        assert_eq!(state.suggestions.as_ref().map(Vec::len), Some(1));
        assert!(!state.deciding);

        // A recorded discard leaves the queue and clears the sentence.
        state.run_decision(Some(&store), id, false, "outside".to_string());
        assert!(state.suggestion_decision_error.is_none());
        assert_eq!(state.suggestions.as_ref().map(Vec::len), Some(0));

        // No store is the outside-the-shell failure, never a recorded decision.
        state.run_decision(
            None,
            99,
            true,
            "Not running in the desktop shell.".to_string(),
        );
        assert_eq!(
            state.suggestion_decision_error.as_deref(),
            Some("Not running in the desktop shell.")
        );
    }

    #[test]
    fn switching_suggestions_off_clears_the_queue_hides_the_route_and_reloads_on() {
        // T23: the switch is the reader's. Off, the queue leaves the shell's state and the route
        // falls back to Biblioteca; on, the queue is read again through the one queue path.
        let store = Store::open_in_memory().expect("in-memory store");
        let waiting = store
            .record_suggestion("/docs/waiting.pdf")
            .expect("record a suggestion");
        let mut state = AppState::new();
        state.load_suggestions_enabled(&store);
        state.load_suggestions(&store);
        assert!(state.suggestions_enabled, "nothing stored reads as on");
        assert_eq!(state.suggestions.as_ref().map(Vec::len), Some(1));
        state.navigate(View::Suggestions);
        assert_eq!(
            state.view,
            View::Suggestions,
            "the route is reachable while on"
        );

        state.choose_suggestions_enabled(Some(&store), false);
        assert!(!state.suggestions_enabled);
        assert!(!commands::get_suggestions_enabled(&store).expect("read"));
        assert!(
            state.suggestions.is_none(),
            "the queue is cleared from state"
        );
        assert_eq!(state.view, View::Screen(Screen::Library));
        assert_eq!(state.hash, hash_for_view(View::Screen(Screen::Library)));
        state.navigate(View::Suggestions);
        assert_eq!(
            state.view,
            View::Screen(Screen::Library),
            "entering the route anyway falls back to Biblioteca"
        );
        // The row stays in the store: nothing is deleted, only out of sight.
        let rows = store.suggestions().expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, waiting);

        state.choose_suggestions_enabled(Some(&store), true);
        assert!(state.suggestions_enabled);
        assert_eq!(state.suggestions.as_ref().map(Vec::len), Some(1));
        state.navigate(View::Suggestions);
        assert_eq!(state.view, View::Suggestions);
    }

    #[test]
    fn a_store_with_suggestions_off_loads_the_queue_empty_and_states_no_error() {
        let store = Store::open_in_memory().expect("in-memory store");
        store
            .record_suggestion("/docs/waiting.pdf")
            .expect("record a suggestion");
        commands::set_suggestions_enabled(&store, false).expect("store off");

        let mut state = AppState::new();
        state.load_suggestions_enabled(&store);
        assert!(!state.suggestions_enabled);
        state.load_suggestions(&store);
        assert!(state.suggestions.is_none());
        assert!(state.suggestion_read_error.is_none());
        assert!(state.suggestion_decision_error.is_none());
    }

    #[test]
    fn opening_and_closing_the_reader_remembers_the_origin_screen() {
        let mut state = AppState::new();
        state.select_screen(Screen::Library);
        let entry = LibraryEntry {
            id: 1,
            path: "/docs/a.pdf".to_string(),
            title: "A".to_string(),
            user_title: None,
            authors: Vec::new(),
            reader_authors: Vec::new(),
            pages: None,
            progress: None,
            cover_page: None,
            cover_image: None,
            cover_source: None,
        };
        state.open_document(entry);
        assert_eq!(state.reading_from, ReaderOrigin::Library);
        state.select_screen(Screen::Settings);
        state.close_reader();
        assert!(state.reading.is_none());
        assert_eq!(state.view, View::Screen(Screen::Library));
    }
}
