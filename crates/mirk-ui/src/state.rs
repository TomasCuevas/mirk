//! The shell's own state and the rules that fill it from the store.
//!
//! `App.svelte` kept this orchestration in the view; here it is a value with no window in it, so the
//! shell renders what it holds and the loading rules can be checked without a display. Every read goes
//! through `mirk_app::commands`, the same functions the Tauri shell calls, and the pure decisions —
//! routing, hashes, the navbar's destination, the categories' titles, the window's layout rules and the
//! update states — come from `mirk_ui_model`/`mirk_library_model` rather than being re-derived here.

use std::collections::HashMap;

use mirk_app::commands;
use mirk_i18n::Translate;
use mirk_library_model::library::{
    category_entries, CoverSource, FailureReason, HomeCategory, LibraryEntry, Progress,
    HOME_CATEGORIES,
};
use mirk_store::Store;
use mirk_ui_model::onboarding::{self, OnboardingGate};
use mirk_ui_model::screens::{
    category_title, hash_for_view, reader_origin, view_from_hash, FolderRemoval, ReaderOrigin,
    Screen, View, WatchedFolder,
};
use mirk_ui_model::update::UpdateState;
use mirk_ui_model::whats_new::Release;
use mirk_ui_model::window::{
    self as window_model, WindowLayout, DEFAULT_WINDOW_LAYOUT, RESTORE_WINDOW_LAYOUT,
};

use crate::settings_library_screen::{probe_folder_health, FolderHealth};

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
    /// The filesystem health of each watched folder, probed when the folders load.
    pub folder_health: HashMap<i64, FolderHealth>,
    /// The update state the shell drives from the signed updater (T12B).
    pub update: UpdateState,
    /// The reader's stored window layout, and the size that arranges the grid.
    pub window_layout: WindowLayout,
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
    /// Whether first-run onboarding was completed or skipped (S10).
    pub onboarding_done: bool,
    /// The "What's new" modal waiting to be dismissed after an update, if any.
    pub pending_whats_new: Option<PendingWhatsNew>,
}

/// The releases one update shows, plus the versions the modal's wording names.
#[derive(Clone, Debug)]
pub struct PendingWhatsNew {
    /// The selected releases, newest first.
    pub releases: Vec<&'static Release>,
    /// The version the reader came from, or `None` for existing data with no stored version.
    pub previous: Option<String>,
    /// The running version.
    pub current: String,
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
            folder_health: HashMap::new(),
            update: UpdateState::Idle,
            window_layout: DEFAULT_WINDOW_LAYOUT,
            window_width: None,
            window_maximized: None,
            reading: None,
            reading_from: ReaderOrigin::Library,
            store_error: None,
            onboarding_done: false,
            pending_whats_new: None,
        }
    }

    /// Loads every fact the shell owns from an opened store, in the order `App.svelte`'s mount used.
    pub(crate) fn load(&mut self, store: &Store) {
        self.load_language(store);
        self.load_window_layout(store);
        self.load_library(store);
        self.load_folders(store);
        self.load_onboarding(store);
        self.load_whats_new(store);
    }

    /// Decides whether this launch shows the "What's new" modal, using the running version.
    pub(crate) fn load_whats_new(&mut self, store: &Store) {
        self.load_whats_new_for(store, env!("CARGO_PKG_VERSION"));
    }

    /// The version-taking form of [`Self::load_whats_new`], so tests can use synthetic versions.
    pub(crate) fn load_whats_new_for(&mut self, store: &Store, current_version: &str) {
        let previous = match commands::get_last_seen_version(store) {
            Ok(version) => version,
            Err(error) => {
                eprintln!("the last seen version could not be read: {error}");
                None
            }
        };
        let has_existing_data = self.onboarding_done
            || !self.entries.is_empty()
            || self
                .folders
                .as_ref()
                .is_some_and(|folders| !folders.is_empty());
        match mirk_ui_model::whats_new::should_show(
            previous.as_deref(),
            current_version,
            has_existing_data,
        ) {
            Some(releases) => {
                self.pending_whats_new = Some(PendingWhatsNew {
                    releases,
                    previous,
                    current: current_version.to_string(),
                });
            }
            None => {
                self.pending_whats_new = None;
                // A fresh empty install has no update to announce, but records this build so the
                // next real update is shown (S3).
                if previous.is_none() && !has_existing_data {
                    if let Err(error) = commands::set_last_seen_version(store, current_version) {
                        eprintln!("the last seen version could not be stored: {error}");
                    }
                }
            }
        }
    }

    /// Reopens the update modal from Ajustes with every release up to the running version.
    pub(crate) fn show_whats_new(&mut self, current_version: &str) {
        let releases = mirk_ui_model::whats_new::all_up_to(current_version);
        if releases.is_empty() {
            return;
        }
        self.pending_whats_new = Some(PendingWhatsNew {
            releases,
            previous: None,
            current: current_version.to_string(),
        });
    }

    /// Dismisses the modal and records the running version, clearing memory even if the write fails.
    pub(crate) fn dismiss_whats_new(&mut self, store: Option<&Store>, current_version: &str) {
        self.pending_whats_new = None;
        if let Some(store) = store {
            if let Err(error) = commands::set_last_seen_version(store, current_version) {
                eprintln!("the last seen version could not be stored: {error}");
            }
        }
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
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("the stored window layout could not be read: {error}"),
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
    ///
    /// Older watches may have been recorded as top-level only; V2 always includes subfolders (S3), so
    /// the store is normalised in place through its own `record_folder` upsert, keeping the folder
    /// row and every document it owns. Each watch's filesystem health is probed here for the inline
    /// missing/permission rows.
    pub(crate) fn load_folders(&mut self, store: &Store) {
        self.folders_error = None;
        match commands::watched_folders(store) {
            Ok(folders) => {
                let mut normalized = Vec::with_capacity(folders.len());
                let mut health = HashMap::new();
                for mut view in folders {
                    if !view.recursive {
                        match store.record_folder(&view.path, true) {
                            Ok(_) => view.recursive = true,
                            Err(error) => {
                                eprintln!("the watched folder could not be normalised: {error}")
                            }
                        }
                    }
                    let folder = folder_from_view(view);
                    health.insert(folder.id, probe_folder_health(&folder.path));
                    normalized.push(folder);
                }
                self.folder_health = health;
                self.folders = Some(normalized);
            }
            Err(error) => {
                eprintln!("the watched folders could not be read: {error}");
                self.folders_error = Some(error.to_string());
            }
        }
    }

    /// Decides whether this store opens on onboarding, is already done, or must be marked done.
    ///
    /// A library that already has folders or entries is never sent through onboarding
    /// retroactively: it is recorded as done once and the normal screens open.
    pub(crate) fn load_onboarding(&mut self, store: &Store) {
        let stored = match commands::get_onboarding_done(store) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("the onboarding setting could not be read: {error}");
                None
            }
        };
        let has_folders = self
            .folders
            .as_ref()
            .is_some_and(|folders| !folders.is_empty());
        let has_entries = !self.entries.is_empty();
        match onboarding::gate(stored, has_folders, has_entries) {
            OnboardingGate::Show => self.onboarding_done = false,
            OnboardingGate::Done => self.onboarding_done = true,
            OnboardingGate::MarkDone => {
                self.onboarding_done = true;
                if let Err(error) = commands::set_onboarding_done(store) {
                    eprintln!("the onboarding setting could not be stored: {error}");
                }
            }
        }
    }

    /// Records onboarding as completed or skipped in memory and in the store.
    ///
    /// The in-memory flag is set even when the write fails, so the current session leaves the
    /// flow instead of looping; the failure is reported on stderr for the log.
    pub(crate) fn finish_onboarding(&mut self, store: Option<&Store>) -> bool {
        self.onboarding_done = true;
        match store {
            Some(store) => match commands::set_onboarding_done(store) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("the onboarding setting could not be stored: {error}");
                    false
                }
            },
            None => false,
        }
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
    /// The legacy `window_preset` key is kept normalised to the three-column window so old
    /// `columns-2` / `columns-4` values migrate on the next layout write.
    pub(crate) fn save_window_layout(&mut self, store: &Store, next: WindowLayout) -> bool {
        self.window_layout = next;

        if let Err(error) = commands::set_window_layout(store, next.as_str()) {
            eprintln!("the window layout could not be applied: {error}");
            self.load_window_layout(store);
            return false;
        }
        if let Err(error) = store.set_setting(
            mirk_app::layout::PRESET_SETTING,
            RESTORE_WINDOW_LAYOUT.as_str(),
        ) {
            eprintln!("the window preset could not be stored: {error}");
        }
        true
    }

    /// Routes to a view by writing its hash and resolving it back, the way the web shell navigated.
    pub(crate) fn navigate(&mut self, view: View) {
        self.hash = hash_for_view(view);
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

    /// Whether the window is really maximized, as the bar draws it.
    pub(crate) fn full_screen(&self) -> Option<bool> {
        window_model::full_screen(self.window_maximized)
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

    /// The periodic re-read: the listing silently, so a document the watch counted appears on its
    /// card.
    pub(crate) fn refresh_periodic(&mut self, store: &Store) {
        self.refresh_library(store);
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
        View::Screen(Screen::History) => t.get("history.heading"),
        View::Screen(Screen::Settings) => t.get("settings.heading"),
        View::Category(category) => category_title(category, t),
    }
}

/// The failure a labelled command answer stands for, keeping the code the screen translates.
pub(crate) fn failure_from_reason(view: commands::ReasonView) -> FailureReason {
    FailureReason {
        reason: view.reason,
        reason_code: Some(view.reason_code),
    }
}

/// The layout the bar's maximise control chooses next (S6).
///
/// A window that really is maximized restores to the three-column 634 × 844 window; anything else —
/// including a state not known yet — asks for the maximized work area.
pub(crate) fn maximize_control_layout(full_screen: Option<bool>) -> WindowLayout {
    if full_screen == Some(true) {
        RESTORE_WINDOW_LAYOUT
    } else {
        WindowLayout::Auto
    }
}

/// Converts `mirk_app::layout`'s layout name back to the interface model's.
pub(crate) fn layout_from_app(layout: mirk_app::layout::WindowLayout) -> WindowLayout {
    match layout {
        mirk_app::layout::WindowLayout::Columns3 => WindowLayout::Columns3,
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

/// One watched folder from the command's view shape to the screens' own shape.
fn folder_from_view(view: commands::WatchedFolderView) -> WatchedFolder {
    WatchedFolder {
        id: view.id,
        path: view.path,
        recursive: view.recursive,
        enabled: view.enabled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;
    use mirk_ui_model::screens::{navbar_screen, HomeCategory};

    fn every_view() -> Vec<View> {
        vec![
            View::Screen(Screen::Home),
            View::Screen(Screen::Library),
            View::Screen(Screen::History),
            View::Screen(Screen::Settings),
            View::Category(HomeCategory::InProgress),
            View::Category(HomeCategory::Finished),
            View::Category(HomeCategory::Stale),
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
    fn loading_reads_language_layout_and_rows_from_the_store() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_language(&store, "es").expect("store Spanish");
        store
            .set_setting(mirk_app::layout::LAYOUT_SETTING, "columns-2")
            .expect("store a legacy columns-2 layout");
        store
            .set_setting(mirk_app::layout::PRESET_SETTING, "columns-4")
            .expect("store a legacy preset");

        let mut state = AppState::new();
        state.load_language(&store);
        state.load_window_layout(&store);
        state.load_library(&store);
        state.load_folders(&store);

        assert_eq!(state.locale, Locale::Es);
        assert_eq!(state.window_layout, WindowLayout::Columns3);
        assert!(!state.library_loading);
        assert!(state.library_error.is_none());
        assert!(state.entries.is_empty());
        assert_eq!(state.folders, Some(Vec::new()));
        assert!(state.folders_error.is_none());
    }

    #[test]
    fn loading_watched_folders_normalises_legacy_non_recursive_watches_to_recursive() {
        let store = Store::open_in_memory().expect("in-memory store");
        store
            .record_folder("/library/legacy", false)
            .expect("record a legacy non-recursive folder");
        let mut state = AppState::new();
        state.load_folders(&store);

        let folders = state.folders.clone().expect("folders were read");
        assert_eq!(folders.len(), 1);
        assert!(
            folders[0].recursive,
            "the loaded watch always includes subfolders"
        );
        assert!(
            store.folders().expect("read the stores folders")[0].recursive,
            "the store is normalised through its own folder API"
        );
        assert_eq!(
            state.folder_health.get(&folders[0].id),
            Some(&FolderHealth::Missing)
        );
    }

    #[test]
    fn a_fresh_store_keeps_english_and_opens_windowed_at_three_columns() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();
        state.load_language(&store);
        state.load_window_layout(&store);

        assert_eq!(state.locale, Locale::En);
        assert_eq!(state.window_layout, WindowLayout::Columns3);
    }

    #[test]
    fn a_stored_auto_layout_stays_maximized() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_window_layout(&store, "auto").expect("store full screen");
        let mut state = AppState::new();
        state.load_window_layout(&store);
        assert_eq!(state.window_layout, WindowLayout::Auto);
    }

    #[test]
    fn choosing_a_layout_stores_it_and_normalises_the_legacy_preset() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();

        assert!(state.save_window_layout(&store, WindowLayout::Columns3));
        assert_eq!(
            commands::get_window_layout(&store).expect("read layout"),
            Some("columns-3".to_string())
        );
        assert!(state.save_window_layout(&store, WindowLayout::Auto));
        assert_eq!(
            commands::get_window_layout(&store).expect("read layout"),
            Some("auto".to_string())
        );
        assert_eq!(
            store
                .get_setting(mirk_app::layout::PRESET_SETTING)
                .expect("read preset"),
            Some("columns-3".to_string())
        );
    }

    #[test]
    fn the_maximise_control_toggles_between_full_screen_and_three_columns() {
        use window_model::WindowLayout as Layout;
        assert_eq!(maximize_control_layout(Some(true)), Layout::Columns3);
        assert_eq!(maximize_control_layout(Some(false)), Layout::Auto);
        assert_eq!(maximize_control_layout(None), Layout::Auto);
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
    fn the_restore_control_reads_the_real_maximized_state() {
        let mut state = AppState::new();
        state.window_maximized = Some(true);
        assert_eq!(state.full_screen(), Some(true));
        state.window_maximized = Some(false);
        assert_eq!(state.full_screen(), Some(false));
        state.window_maximized = None;
        assert_eq!(state.full_screen(), None);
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
    fn a_fresh_store_shows_onboarding_and_an_existing_library_marks_it_done() {
        let fresh = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();
        state.load_library(&fresh);
        state.load_folders(&fresh);
        state.load_onboarding(&fresh);
        assert!(!state.onboarding_done);
        assert_eq!(commands::get_onboarding_done(&fresh).expect("read"), None);

        let existing = Store::open_in_memory().expect("in-memory store");
        existing
            .record_folder("/home/ana/Documentos/Lecturas", true)
            .expect("record a folder");
        let mut state = AppState::new();
        state.load_library(&existing);
        state.load_folders(&existing);
        state.load_onboarding(&existing);
        assert!(state.onboarding_done);
        assert_eq!(
            commands::get_onboarding_done(&existing).expect("read"),
            Some(true),
            "an existing library is recorded as done without onboarding retroactively"
        );

        let done = Store::open_in_memory().expect("in-memory store");
        commands::set_onboarding_done(&done).expect("mark done");
        let mut state = AppState::new();
        state.load_library(&done);
        state.load_folders(&done);
        state.load_onboarding(&done);
        assert!(state.onboarding_done);
    }

    #[test]
    fn finishing_onboarding_persists_the_done_flag_for_skip_or_completion() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();
        assert!(state.finish_onboarding(Some(&store)));
        assert!(state.onboarding_done);
        assert_eq!(
            commands::get_onboarding_done(&store).expect("read"),
            Some(true)
        );
    }

    fn load_ready_state(store: &Store) -> AppState {
        let mut state = AppState::new();
        state.load_library(store);
        state.load_folders(store);
        state.load_onboarding(store);
        state
    }

    fn release_versions(pending: &PendingWhatsNew) -> Vec<&'static str> {
        pending
            .releases
            .iter()
            .map(|release| release.version)
            .collect()
    }

    fn sample_entry() -> LibraryEntry {
        LibraryEntry {
            id: 1,
            path: "/library/one.pdf".to_string(),
            title: "One".to_string(),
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
    fn fresh_install_without_data_records_the_current_version_and_shows_nothing() {
        let store = Store::open_in_memory().expect("in-memory store");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.7.0");

        assert!(state.pending_whats_new.is_none());
        assert!(!state.onboarding_done);
        assert_eq!(
            commands::get_last_seen_version(&store).expect("read"),
            Some("0.7.0".to_string()),
            "a fresh install records its version immediately"
        );
    }

    #[test]
    fn legacy_existing_data_without_a_stored_version_shows_every_release() {
        let all = vec![
            "0.8.0", "0.7.0", "0.6.1", "0.6.0", "0.5.0", "0.4.0", "0.3.0", "0.1.0",
        ];

        let completed = Store::open_in_memory().expect("in-memory store");
        commands::set_onboarding_done(&completed).expect("onboarding completed");
        let mut state = load_ready_state(&completed);
        state.load_whats_new_for(&completed, "0.8.0");
        let pending = state
            .pending_whats_new
            .as_ref()
            .expect("existing data shows every release");
        assert_eq!(pending.previous, None);
        assert_eq!(pending.current, "0.8.0");
        assert_eq!(release_versions(pending), all);
        assert_eq!(
            commands::get_last_seen_version(&completed).expect("read"),
            None,
            "showing the modal does not record the version before dismissal"
        );

        let folders = Store::open_in_memory().expect("in-memory store");
        folders
            .record_folder("/library/existing", true)
            .expect("record a folder");
        let mut state = AppState::new();
        state.load_library(&folders);
        state.load_folders(&folders);
        state.load_whats_new_for(&folders, "0.8.0");
        assert_eq!(
            release_versions(state.pending_whats_new.as_ref().expect("folders count")),
            all
        );

        let entries = Store::open_in_memory().expect("in-memory store");
        let mut state = AppState::new();
        state.entries.push(sample_entry());
        state.load_whats_new_for(&entries, "0.8.0");
        assert_eq!(
            release_versions(state.pending_whats_new.as_ref().expect("entries count")),
            all
        );
    }

    #[test]
    fn upgrading_across_releases_lists_every_newer_version_newest_first() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.4.0").expect("store previous version");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.7.0");

        let pending = state.pending_whats_new.as_ref().expect("an upgrade shows");
        assert_eq!(pending.previous.as_deref(), Some("0.4.0"));
        assert_eq!(pending.current, "0.7.0");
        assert_eq!(
            release_versions(pending),
            vec!["0.7.0", "0.6.1", "0.6.0", "0.5.0"]
        );
        assert_eq!(
            commands::get_last_seen_version(&store).expect("read"),
            Some("0.4.0".to_string()),
            "the old version stays stored until dismissal"
        );
    }

    #[test]
    fn a_single_newer_release_shows_that_release_only() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.6.1").expect("store previous version");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.7.0");

        let pending = state.pending_whats_new.as_ref().expect("an upgrade shows");
        assert_eq!(release_versions(pending), vec!["0.7.0"]);
    }

    #[test]
    fn same_or_older_current_version_shows_nothing() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.7.0").expect("store previous version");
        for current in ["0.7.0", "0.6.1"] {
            let mut state = load_ready_state(&store);
            state.load_whats_new_for(&store, current);
            assert!(
                state.pending_whats_new.is_none(),
                "{current} must not show a modal"
            );
            assert_eq!(
                commands::get_last_seen_version(&store).expect("read"),
                Some("0.7.0".to_string()),
                "the stored version stays unchanged"
            );
        }
    }

    #[test]
    fn an_undismissed_update_reappears_on_the_next_launch() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.6.1").expect("store previous version");

        let mut first = load_ready_state(&store);
        first.load_whats_new_for(&store, "0.7.0");
        assert!(first.pending_whats_new.is_some());
        drop(first);

        let mut second = load_ready_state(&store);
        second.load_whats_new_for(&store, "0.7.0");
        let pending = second
            .pending_whats_new
            .as_ref()
            .expect("the undismissed update reappears");
        assert_eq!(release_versions(pending), vec!["0.7.0"]);
    }

    #[test]
    fn dismissing_the_modal_records_the_current_version_and_clears_it() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.6.1").expect("store previous version");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.7.0");
        assert!(state.pending_whats_new.is_some());

        state.dismiss_whats_new(Some(&store), "0.7.0");
        assert!(state.pending_whats_new.is_none());
        assert_eq!(
            commands::get_last_seen_version(&store).expect("read"),
            Some("0.7.0".to_string())
        );

        let mut next = load_ready_state(&store);
        next.load_whats_new_for(&store, "0.7.0");
        assert!(next.pending_whats_new.is_none());
    }

    #[test]
    fn dismissing_without_a_store_still_clears_the_modal_in_memory() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.6.1").expect("store previous version");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.7.0");
        state.dismiss_whats_new(None, "0.7.0");
        assert!(state.pending_whats_new.is_none());
        assert_eq!(
            commands::get_last_seen_version(&store).expect("read"),
            Some("0.6.1".to_string())
        );
    }

    #[test]
    fn reopening_from_settings_shows_all_releases_without_changing_the_stored_version() {
        let store = Store::open_in_memory().expect("in-memory store");
        commands::set_last_seen_version(&store, "0.8.0").expect("store current version");
        let mut state = load_ready_state(&store);
        state.load_whats_new_for(&store, "0.8.0");
        assert!(state.pending_whats_new.is_none(), "no update pending");

        state.show_whats_new("0.8.0");
        let pending = state.pending_whats_new.as_ref().expect("manual reopen");
        assert_eq!(pending.previous, None);
        assert_eq!(pending.current, "0.8.0");
        assert_eq!(
            release_versions(pending),
            vec!["0.8.0", "0.7.0", "0.6.1", "0.6.0", "0.5.0", "0.4.0", "0.3.0", "0.1.0"]
        );
        assert_eq!(
            commands::get_last_seen_version(&store).expect("read"),
            Some("0.8.0".to_string())
        );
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
