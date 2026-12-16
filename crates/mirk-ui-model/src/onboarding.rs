//! First-run onboarding: the persisted gate and the pure step machine (S10, T7).
//!
//! The shell asks two questions: whether a store should show onboarding at all, and where the
//! three-step flow is now. Both live here as plain values so the rules can be tested without a
//! window, a store or a native folder picker. The store write itself belongs to the desktop shell
//! and the wording belongs to the catalogue; this module only names the keys and the transitions.

use std::path::Path;

use mirk_i18n::Translate;

/// How many steps the top row's ticks and `1 / 3` counter name.
pub const TOTAL_STEPS: u8 = 3;

/// What the startup gate decides for a usable store (S10).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnboardingGate {
    /// First run: no flag and no library yet, so onboarding owns the window.
    Show,
    /// Onboarding was already completed or skipped.
    Done,
    /// A library already exists without the setting, so mark it done without a retroactive tour.
    MarkDone,
}

/// Decides whether a store shows onboarding, is already done, or must be marked done.
///
/// A library that already has folders or entries is never sent through onboarding retroactively:
/// the first V2 launch of an existing library records it as done and opens on the normal screens.
pub fn gate(stored_done: Option<bool>, has_folders: bool, has_entries: bool) -> OnboardingGate {
    match stored_done {
        Some(true) => OnboardingGate::Done,
        Some(false) | None => {
            if has_folders || has_entries {
                OnboardingGate::MarkDone
            } else {
                OnboardingGate::Show
            }
        }
    }
}

/// The five screens the onboarding flow can show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Welcome,
    Folder,
    Scanning,
    Ready,
    NoPdfs,
}

impl Step {
    /// The `n` in `n / 3` and the number of lit ticks.
    pub fn number(self) -> u8 {
        match self {
            Step::Welcome => 1,
            Step::Folder | Step::NoPdfs => 2,
            Step::Scanning | Step::Ready => 3,
        }
    }

    /// The kicker key above the display title.
    pub fn kicker_key(self) -> &'static str {
        match self {
            Step::Welcome => "onboarding.welcome.kicker",
            Step::Folder => "onboarding.folder.kicker",
            Step::Scanning => "onboarding.scanning.kicker",
            Step::Ready => "onboarding.ready.kicker",
            Step::NoPdfs => "onboarding.empty.kicker",
        }
    }

    /// The lede key below the display title.
    pub fn lede_key(self) -> &'static str {
        match self {
            Step::Welcome => "onboarding.welcome.lede",
            Step::Folder => "onboarding.folder.lede",
            Step::Scanning => "onboarding.scanning.lede",
            Step::Ready => "onboarding.ready.lede",
            Step::NoPdfs => "onboarding.empty.lede",
        }
    }

    /// The quiet hint under the actions.
    pub fn hint_key(self) -> &'static str {
        match self {
            Step::Welcome => "onboarding.welcome.hint",
            Step::Folder => "onboarding.folder.hint",
            Step::Scanning => "onboarding.scanning.hint",
            Step::Ready => "onboarding.ready.hint",
            Step::NoPdfs => "onboarding.empty.hint",
        }
    }
}

/// The onboarding flow's own values; no window or store in sight.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OnboardingState {
    step: Step,
    path: Option<String>,
    found: usize,
    error_code: Option<String>,
}

impl OnboardingState {
    /// Starts on the welcome screen with nothing chosen.
    pub fn new() -> Self {
        Self {
            step: Step::Welcome,
            path: None,
            found: 0,
            error_code: None,
        }
    }

    pub fn step(&self) -> Step {
        self.step
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn found(&self) -> usize {
        self.found
    }

    pub fn error_code(&self) -> Option<&str> {
        self.error_code.as_deref()
    }

    /// The chosen folder's own component, as the scanning and empty titles name it.
    pub fn folder_name(&self) -> Option<String> {
        self.path.as_deref().map(folder_name)
    }

    /// The display title in the current language, with the folder name interpolated where needed.
    pub fn title(&self, t: &Translate) -> String {
        match self.step {
            Step::Welcome => t.get("onboarding.welcome.title"),
            Step::Folder => t.get("onboarding.folder.title"),
            Step::Scanning => {
                let name = self.folder_name().unwrap_or_default();
                t.with("onboarding.scanning.title", &[("name", &name)])
            }
            Step::Ready => t.get("onboarding.ready.title"),
            Step::NoPdfs => {
                let name = self.folder_name().unwrap_or_default();
                t.with("onboarding.empty.title", &[("name", &name)])
            }
        }
    }

    /// Records a chosen folder and moves to step 2.
    ///
    /// Choosing from Welcome, Ready or NoPdfs enters step 2 with that path; choosing on step 2
    /// replaces the current path (the "Cambiar…" control). Cancelling the picker is handled by the
    /// caller and never calls this.
    pub fn choose_folder(&mut self, path: &str) -> bool {
        if path.trim().is_empty() || self.step == Step::Scanning {
            return false;
        }
        self.path = Some(path.to_string());
        self.step = Step::Folder;
        self.found = 0;
        self.error_code = None;
        true
    }

    /// The back control on step 2 returns to Welcome and clears the selection.
    pub fn back_to_welcome(&mut self) -> bool {
        if self.step != Step::Folder {
            return false;
        }
        self.step = Step::Welcome;
        self.path = None;
        self.found = 0;
        self.error_code = None;
        true
    }

    /// Moves from step 2 to the scanning screen when a path is chosen.
    pub fn start_scan(&mut self) -> bool {
        if self.step != Step::Folder || self.path.is_none() {
            return false;
        }
        self.step = Step::Scanning;
        self.found = 0;
        self.error_code = None;
        true
    }

    /// Cancels the scan and returns to step 2 with the same path.
    pub fn cancel_scan(&mut self) -> bool {
        if self.step != Step::Scanning {
            return false;
        }
        self.step = Step::Folder;
        self.found = 0;
        self.error_code = None;
        true
    }

    /// Settles a scan into Ready (positive) or NoPdfs (zero).
    pub fn scan_finished(&mut self, discovered: usize) -> bool {
        if self.step != Step::Scanning {
            return false;
        }
        self.found = discovered;
        self.error_code = None;
        self.step = if discovered == 0 {
            Step::NoPdfs
        } else {
            Step::Ready
        };
        true
    }

    /// Returns to step 2 with the same path and the failure code to translate inline.
    pub fn scan_failed(&mut self, reason_code: &str) -> bool {
        if self.step != Step::Scanning {
            return false;
        }
        self.step = Step::Folder;
        self.found = 0;
        self.error_code = Some(reason_code.to_string());
        true
    }
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self::new()
    }
}

/// The component a path names, such as `Lecturas` for `~/Documentos/Lecturas`.
pub fn folder_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    #[test]
    fn the_gate_shows_only_for_an_empty_library_and_marks_existing_ones_done() {
        assert_eq!(gate(None, false, false), OnboardingGate::Show);
        assert_eq!(gate(Some(false), false, false), OnboardingGate::Show);
        assert_eq!(gate(Some(true), false, false), OnboardingGate::Done);
        assert_eq!(gate(None, true, false), OnboardingGate::MarkDone);
        assert_eq!(gate(None, false, true), OnboardingGate::MarkDone);
        assert_eq!(gate(Some(false), true, true), OnboardingGate::MarkDone);
        assert_eq!(gate(Some(true), true, true), OnboardingGate::Done);
    }

    #[test]
    fn the_steps_number_the_three_ticks_as_the_boards_do() {
        assert_eq!(TOTAL_STEPS, 3);
        assert_eq!(Step::Welcome.number(), 1);
        assert_eq!(Step::Folder.number(), 2);
        assert_eq!(Step::Scanning.number(), 3);
        assert_eq!(Step::Ready.number(), 3);
        // Board 05 / 10 draw the zero-PDF result as step 2 of 3.
        assert_eq!(Step::NoPdfs.number(), 2);
        for step in [
            Step::Welcome,
            Step::Folder,
            Step::Scanning,
            Step::Ready,
            Step::NoPdfs,
        ] {
            assert!(step.kicker_key().starts_with("onboarding."));
            assert!(step.lede_key().starts_with("onboarding."));
            assert!(step.hint_key().starts_with("onboarding."));
        }
    }

    #[test]
    fn the_flow_walks_welcome_folder_scanning_ready_and_keeps_the_count() {
        let mut state = OnboardingState::new();
        assert_eq!(state.step(), Step::Welcome);
        assert_eq!(state.path(), None);

        assert!(state.choose_folder("/home/ana/Documentos/Lecturas"));
        assert_eq!(state.step(), Step::Folder);
        assert_eq!(state.path(), Some("/home/ana/Documentos/Lecturas"));
        assert_eq!(state.folder_name().as_deref(), Some("Lecturas"));

        assert!(state.start_scan());
        assert_eq!(state.step(), Step::Scanning);

        assert!(state.scan_finished(18));
        assert_eq!(state.step(), Step::Ready);
        assert_eq!(state.found(), 18);
    }

    #[test]
    fn changing_the_folder_replaces_the_path_only_while_choosing_and_cancel_keeps_it() {
        let mut state = OnboardingState::new();
        assert!(state.choose_folder("/libros"));
        assert_eq!(state.path(), Some("/libros"));
        assert!(state.choose_folder("/libros/nuevos"));
        assert_eq!(state.step(), Step::Folder);
        assert_eq!(state.path(), Some("/libros/nuevos"));
    }

    #[test]
    fn back_returns_to_welcome_and_clears_the_choice() {
        let mut state = OnboardingState::new();
        state.choose_folder("/libros");
        assert!(state.back_to_welcome());
        assert_eq!(state.step(), Step::Welcome);
        assert_eq!(state.path(), None);
    }

    #[test]
    fn cancelling_a_scan_returns_to_the_folder_step_with_the_same_path() {
        let mut state = OnboardingState::new();
        state.choose_folder("/libros");
        assert!(state.start_scan());
        assert!(state.cancel_scan());
        assert_eq!(state.step(), Step::Folder);
        assert_eq!(state.path(), Some("/libros"));
        // Cancelling is only meaningful while scanning.
        assert!(!state.cancel_scan());
    }

    #[test]
    fn a_zero_pdf_scan_shows_no_pdfs_and_offers_another_folder() {
        let mut state = OnboardingState::new();
        state.choose_folder("/home/ana/Documentos/Revistas");
        state.start_scan();
        assert!(state.scan_finished(0));
        assert_eq!(state.step(), Step::NoPdfs);
        assert_eq!(state.found(), 0);

        assert!(state.choose_folder("/home/ana/Documentos/Libros"));
        assert_eq!(state.step(), Step::Folder);
        assert_eq!(state.path(), Some("/home/ana/Documentos/Libros"));
    }

    #[test]
    fn a_failed_scan_goes_back_to_the_folder_step_with_the_same_path_and_code() {
        let mut state = OnboardingState::new();
        state.choose_folder("/home/ana/SinPermiso");
        state.start_scan();
        assert!(state.scan_failed("folder-permission"));
        assert_eq!(state.step(), Step::Folder);
        assert_eq!(state.path(), Some("/home/ana/SinPermiso"));
        assert_eq!(state.error_code(), Some("folder-permission"));
        assert!(state.start_scan());
        assert_eq!(state.error_code(), None);
    }

    #[test]
    fn the_titles_name_the_chosen_folder_in_both_languages() {
        let mut state = OnboardingState::new();
        state.choose_folder("/home/ana/Documentos/Lecturas");
        state.start_scan();
        for locale in [Locale::Es, Locale::En] {
            let t = locale.translate();
            let title = state.title(&t);
            assert!(title.contains("Lecturas"), "{title}");
            assert!(!title.contains("{name}"), "{title}");
        }
        state.scan_finished(0);
        let t = Locale::Es.translate();
        let title = state.title(&t);
        assert!(title.contains("No encontramos PDF"), "{title}");
        assert!(title.contains("Lecturas"), "{title}");
    }

    #[test]
    fn a_folder_name_is_the_last_component_and_the_path_itself_when_there_is_none() {
        assert_eq!(folder_name("~/Documentos/Lecturas"), "Lecturas");
        assert_eq!(folder_name("/home/ana/Documentos/Lecturas/"), "Lecturas");
        assert_eq!(folder_name("/"), "/");
        assert_eq!(folder_name("Lecturas"), "Lecturas");
    }
}
