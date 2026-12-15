//! Which screen is shown, and the wording the shell shows around it.
//!
//! The decisions live here as plain values and functions, so they can be tested without mounting a
//! component and so no screen can invent its own wording. `screens.rs` owns the shell — the
//! destinations and the hash that names one, the headings and definitions of the home categories, and
//! the text of the screens that do not list documents — while the honesty rule about reading progress
//! belongs to `library.ts` (T4).

use mirk_i18n::Translate;

/// The three destinations of the bottom navbar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Library,
    Settings,
}

/// Every screen, in navbar order.
pub const SCREENS: [Screen; 3] = [Screen::Home, Screen::Library, Screen::Settings];

impl Screen {
    /// The screen's own name, the word the hash and the catalogue key carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            Screen::Home => "home",
            Screen::Library => "library",
            Screen::Settings => "settings",
        }
    }

    /// Whether a string names a screen. Anything else is not a destination.
    pub fn parse(value: &str) -> Option<Screen> {
        SCREENS.iter().copied().find(|screen| screen.as_str() == value)
    }
}

/// The sections Ajustes is an index of.
///
/// The user's report was that Ajustes was *"nada intuitiva"*, and the shape they chose when asked was an
/// index of sub-screens rather than unrelated blocks on one page. The order is theirs — Biblioteca,
/// Lectura, Aplicación — and it is the order the index renders in; Ventana was appended last when the
/// window's size became a stored choice, so the three rows the reader chose keep their order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsSection {
    Library,
    Window,
    App,
}

/// Every settings section, in the index's order.
pub const SETTINGS_SECTIONS: [SettingsSection; 3] = [
    SettingsSection::Library,
    SettingsSection::Window,
    SettingsSection::App,
];

impl SettingsSection {
    /// The section's own name, the word the hash and the catalogue key carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            SettingsSection::Library => "library",
            SettingsSection::Window => "window",
            SettingsSection::App => "app",
        }
    }

    /// Whether a string names a settings section. Anything else is not a sub-screen.
    pub fn parse(value: &str) -> Option<SettingsSection> {
        SETTINGS_SECTIONS
            .iter()
            .copied()
            .find(|section| section.as_str() == value)
    }
}

/// One home category's list, which is a screen of its own (B2 of `library.ts`).
///
/// `/mirk-ui-model` owns this mirror of `homeCategories` and `STALE_AFTER_DAYS` until T4 ports
/// `library.ts` into a crate of its own; the names and the order are that module's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HomeCategory {
    InProgress,
    Finished,
    Stale,
}

/// Every home category, in the order Inicio draws them.
pub const HOME_CATEGORIES: [HomeCategory; 3] = [
    HomeCategory::InProgress,
    HomeCategory::Finished,
    HomeCategory::Stale,
];

/// How many days without a recorded read make a document stale.
pub const STALE_AFTER_DAYS: u32 = 30;

impl HomeCategory {
    /// The category's own name, the word the hash and the catalogue key carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            HomeCategory::InProgress => "inProgress",
            HomeCategory::Finished => "finished",
            HomeCategory::Stale => "stale",
        }
    }

    /// Whether a string names a home category. Anything else is not one.
    pub fn parse(value: &str) -> Option<HomeCategory> {
        HOME_CATEGORIES
            .iter()
            .copied()
            .find(|category| category.as_str() == value)
    }
}

/// The screen name inside a `#/...` hash, or an empty string when there is none.
fn hash_name(hash: &str) -> &str {
    hash.strip_prefix("#/").unwrap_or("")
}

/// The screen a URL hash names, defaulting to Inicio.
///
/// Navigation writes the screen into the hash and reads it back, so a reload keeps the reader where
/// they were and an unknown or hand-typed hash lands somewhere honest instead of a blank page.
pub fn screen_from_hash(hash: &str) -> Screen {
    Screen::parse(hash_name(hash)).unwrap_or(Screen::Home)
}

/// The hash that names a screen. The inverse of [`screen_from_hash`].
pub fn hash_for_screen(screen: Screen) -> String {
    format!("#/{}", screen.as_str())
}

/// A hash-named view: one of the navbar screens, one home category's list on a screen of its own (B2),
/// one of Ajustes' sub-screens (R43), or the suggestions screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Screen(Screen),
    Category(HomeCategory),
    Settings(SettingsSection),
    Suggestions,
}

/// The hash the suggestions screen answers to (S1 of `odd/tasks/suggestions-screen.md`).
///
/// It is its own address and not a flag on Biblioteca, so a reload — or a link the reader keeps — lands
/// on the queue rather than on the library, exactly as a home category and an Ajustes sub-screen do.
const SUGGESTIONS_HASH: &str = "suggestions";

/// The view a hash names, defaulting to Inicio.
///
/// A category list is a screen of its own rather than a flag on Inicio, so a reload or a shared link
/// lands on the list the reader was looking at; an unknown category falls back to Inicio the same way
/// [`screen_from_hash`] falls back for an unknown screen. An unknown settings sub-screen belongs to
/// Ajustes, so it lands on the index — with the three choices in front of the reader — rather than on
/// Inicio. The suggestions screen is neither a navbar screen nor a child of one in the type's own
/// terms: it is reached from Biblioteca but is not a view OF Biblioteca's listing, so it gets its own
/// kind rather than a category-like seat inside [`SCREENS`], which would have made it a fourth navbar
/// entry.
pub fn view_from_hash(hash: &str) -> View {
    let name = hash_name(hash);

    if name == SUGGESTIONS_HASH {
        return View::Suggestions;
    }

    if let Some(category) = name.strip_prefix("category/") {
        if let Some(category) = HomeCategory::parse(category) {
            return View::Category(category);
        }
    }

    if let Some(section) = name.strip_prefix("settings/") {
        return match SettingsSection::parse(section) {
            Some(section) => View::Settings(section),
            None => View::Screen(Screen::Settings),
        };
    }

    View::Screen(Screen::parse(name).unwrap_or(Screen::Home))
}

/// The hash that names a view. The inverse of [`view_from_hash`].
pub fn hash_for_view(view: View) -> String {
    match view {
        View::Category(category) => format!("#/category/{}", category.as_str()),
        View::Settings(section) => format!("#/settings/{}", section.as_str()),
        View::Suggestions => format!("#/{SUGGESTIONS_HASH}"),
        View::Screen(screen) => hash_for_screen(screen),
    }
}

/// The navbar destination a view belongs to.
///
/// A category list belongs to Inicio, a settings sub-screen belongs to Ajustes, and the suggestions queue
/// belongs to Biblioteca — the screen it is reached from — so the navbar keeps that destination marked
/// while the reader is inside one rather than marking nothing. The rule lives here, once, because it is
/// the same rule for every kind of view; and because Biblioteca is what stays marked, the suggestions
/// screen is not a fourth navbar entry.
pub fn navbar_screen(view: View) -> Screen {
    match view {
        View::Category(_) => Screen::Home,
        View::Settings(_) => Screen::Settings,
        View::Suggestions => Screen::Library,
        View::Screen(screen) => screen,
    }
}

/// The screen a document was opened from (S17 of `odd/tasks/ui-0.3.0.md`).
///
/// The owner's rule is *"Al hacer escape, se debe volver a la pagina Biblioteca o Inicio, dependiendo de
/// donde se haya abierto el lector"*, so the reader carries one of these two and never works it out for
/// itself: the shell is the component that knows which screen requested the document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderOrigin {
    Home,
    Library,
}

/// The origin of a document opened while `view` was on screen.
///
/// A category list and the queue are views OF a navbar screen — Inicio's and Biblioteca's — and that
/// parent is the page the owner's rule names, so both answer with it instead of inventing a third
/// destination. A document cannot be opened from Ajustes at all; answering `Home` for it is still owed,
/// because the alternative would be an origin the rule does not have.
pub fn reader_origin(view: View) -> ReaderOrigin {
    if navbar_screen(view) == Screen::Library {
        ReaderOrigin::Library
    } else {
        ReaderOrigin::Home
    }
}

/// The name of one settings section, as the index and the sub-screen's own heading show it.
pub fn settings_section_title(section: SettingsSection, t: &Translate) -> String {
    t.get(&format!("settings.{}.title", section.as_str()))
}

/// The one sentence the index says under a section's name, saying what lives inside it (R43/S1).
///
/// It is a separate string from the sub-screen's purpose line on purpose: the index answers "what is in
/// there" for a reader choosing, and the sub-screen answers "what is this for" for a reader who has
/// already chosen.
pub fn settings_section_summary(section: SettingsSection, t: &Translate) -> String {
    t.get(&format!("settings.{}.summary", section.as_str()))
}

/// The one line a sub-screen states about itself, saying what it is for (R43/S4).
pub fn settings_section_purpose(section: SettingsSection, t: &Translate) -> String {
    t.get(&format!("settings.{}.purpose", section.as_str()))
}

/// The navbar label for a screen.
pub fn screen_label(screen: Screen, t: &Translate) -> String {
    t.get(&format!("nav.{}", screen.as_str()))
}

/// The heading Inicio's carousel for `category` shows (B4).
///
/// The carousels used to state each category's definition under this heading and the reader asked for
/// those three sentences to go: a heading that already says "En curso" or "Terminados" does not need a
/// line explaining what the words mean. The category's own screen still states its definition.
pub fn category_title(category: HomeCategory, t: &Translate) -> String {
    t.get(&format!("home.{}.title", category.as_str()))
}

/// The definition a category states about itself, threshold included for the stale category (B4).
pub fn category_definition(category: HomeCategory, t: &Translate) -> String {
    let days = STALE_AFTER_DAYS.to_string();
    t.with(
        &format!("home.{}.definition", category.as_str()),
        &[("days", &days)],
    )
}

/// A watched folder exactly as the store records it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WatchedFolder {
    pub id: i64,
    pub path: String,
    pub recursive: bool,
    pub enabled: bool,
}

/// What Configuración says about the watched folders, or `None` once there is a list to render.
///
/// `None` (still reading the store) and `Some([])` (nothing recorded) are **different facts**: a screen
/// that says "no folders" before the answer arrives is asserting something it does not know.
pub fn describe_watched_folders(
    folders: Option<&[WatchedFolder]>,
    t: &Translate,
) -> Option<String> {
    match folders {
        None => Some(t.get("settings.folders.loading")),
        Some(folders) if folders.is_empty() => Some(t.get("settings.folders.empty")),
        Some(_) => None,
    }
}

/// The path components of `path`, ignoring empty ones.
///
/// Two paths are compared component by component and never by the characters they spell:
/// `/library/pdfs-old` shares the whole string prefix `/library/pdfs` and is a different folder. Every
/// "is this inside that" question in the interface goes through this one function so there is one rule
/// rather than three.
pub fn path_segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|part| !part.is_empty()).collect()
}

/// The watched folder that already covers `candidate`, or `None` when none does (R22).
///
/// Adding a folder inside a watched one would watch the same files twice and split one library across two
/// records, so the interface refuses it — and it names the offender, because "it was blocked" with no
/// "by which one" is a half-answer. The comparison is by path SEGMENT and never by string prefix:
/// `/library/pdfs-old` is not inside `/library/pdfs`. A path equal to a watched one is covered, and so is
/// a deeper one; a shorter or unrelated path is not. When more than one watch covers the choice, the
/// TIGHTEST one is named — the same rule the Rust side applies, so the alert and the error speak about
/// the same folder.
pub fn covering_folder<'a>(
    folders: &'a [WatchedFolder],
    candidate: &str,
) -> Option<&'a WatchedFolder> {
    let wanted = path_segments(candidate);
    let mut tightest: Option<&'a WatchedFolder> = None;
    for folder in folders {
        let watched = path_segments(&folder.path);
        let covers =
            wanted.len() >= watched.len() && watched.iter().zip(&wanted).all(|(one, other)| one == other);
        if !covers {
            continue;
        }
        let tighter = match tightest {
            None => true,
            Some(current) => watched.len() > path_segments(&current.path).len(),
        };
        if tighter {
            tightest = Some(folder);
        }
    }
    tightest
}

/// The sentence that explains why a chosen folder was not added (R22, R26).
///
/// The covering folder can be the chosen path itself — `/lib` is inside `/lib` — and telling a person
/// that a folder is inside itself is true and useless: they learn nothing they did not already know. The
/// two cases get their own sentences, and the case is decided here rather than in the screen.
pub fn describe_covered_folder(
    covered: &WatchedFolder,
    candidate: &str,
    t: &Translate,
) -> String {
    if is_same_path(&covered.path, candidate) {
        t.get("settings.folders.coveredSelf")
    } else {
        t.with("settings.folders.covered", &[("folder", &covered.path)])
    }
}

/// Whether two paths name the same folder, compared component by component.
fn is_same_path(one: &str, other: &str) -> bool {
    path_segments(one) == path_segments(other)
}

/// What removing one watch would take with it, as the store computes it (R27).
///
/// This is the store's answer and not the interface's guess: the same computation the removal itself
/// carries out is read first, so the number the confirmation states and the number of documents that
/// actually leave cannot disagree.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FolderRemoval {
    pub folder: WatchedFolder,
    /// Paths of the documents that leave the library.
    pub documents: Vec<String>,
    /// Paths of the documents that stay because another remaining watch still covers them.
    pub kept: Vec<String>,
}

/// What the confirmation says about how much the removal takes (R27).
///
/// A destructive action states its size before it happens, and "0" is not a smaller number: when the
/// folder has no document in the library the sentence says so, because "0 documents leave your library"
/// reads as a failure rather than as the answer. Nothing leaving has TWO different reasons — a folder
/// empty of the library, or every document in it still covered by another remaining watch — and they
/// must not share a sentence: saying the first when the second is true would deny documents that are in
/// the library.
pub fn describe_removal(removal: &FolderRemoval, t: &Translate) -> String {
    let count = removal.documents.len();
    if count == 0 {
        return if removal.kept.is_empty() {
            t.get("settings.folders.removalNone")
        } else {
            t.get("settings.folders.removalAllKept")
        };
    }
    if count == 1 {
        t.get("settings.folders.removalOne")
    } else {
        t.with(
            "settings.folders.removalMany",
            &[("count", &count.to_string())],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::{catalog, Locale};

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn spanish() -> Translate {
        Locale::Es.translate()
    }

    /// How many sentences a value holds, by the rule the "one plain sentence" claim is read with.
    fn sentence_count(value: &str) -> usize {
        let chars: Vec<char> = value.chars().collect();
        let mut count = 0;
        let mut start = 0;
        let mut index = 0;
        while index < chars.len() {
            let ends = matches!(chars[index], '.' | '!' | '?' | '…');
            if ends && index + 1 < chars.len() && chars[index + 1].is_whitespace() {
                let part: String = chars[start..=index].iter().collect();
                if !part.trim().is_empty() {
                    count += 1;
                }
                let mut next = index + 1;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                start = next;
                index = next;
                continue;
            }
            index += 1;
        }
        let tail: String = chars[start..].iter().collect();
        if !tail.trim().is_empty() {
            count += 1;
        }
        count
    }

    fn watched(id: i64, path: &str) -> WatchedFolder {
        WatchedFolder {
            id,
            path: path.to_string(),
            recursive: true,
            enabled: true,
        }
    }

    #[test]
    fn resolves_each_screens_own_hash() {
        assert_eq!(screen_from_hash("#/home"), Screen::Home);
        assert_eq!(screen_from_hash("#/library"), Screen::Library);
        assert_eq!(screen_from_hash("#/settings"), Screen::Settings);
    }

    #[test]
    fn falls_back_to_inicio_for_an_empty_or_unknown_hash() {
        // A reload or a hand-typed URL must land somewhere honest rather than on a blank page.
        assert_eq!(screen_from_hash(""), Screen::Home);
        assert_eq!(screen_from_hash("#/"), Screen::Home);
        assert_eq!(screen_from_hash("#/nonsense"), Screen::Home);
        assert_eq!(screen_from_hash("#library"), Screen::Home);
    }

    #[test]
    fn round_trips_every_screen_through_its_hash() {
        for screen in SCREENS {
            assert_eq!(screen_from_hash(&hash_for_screen(screen)), screen);
        }
    }

    #[test]
    fn recognises_only_the_screens_it_has() {
        for screen in SCREENS {
            assert_eq!(Screen::parse(screen.as_str()), Some(screen));
        }
        assert_eq!(Screen::parse("home2"), None);
        assert_eq!(Screen::parse(""), None);
    }

    #[test]
    fn labels_every_screen_in_both_languages() {
        for screen in SCREENS {
            let label = screen_label(screen, &english());
            assert_ne!(label, screen.as_str());
            assert_ne!(screen_label(screen, &spanish()), label);
        }
    }

    #[test]
    fn resolves_the_navbar_screens_to_screen_views() {
        for screen in SCREENS {
            assert_eq!(view_from_hash(&hash_for_screen(screen)), View::Screen(screen));
        }
    }

    #[test]
    fn the_suggestions_screen_is_named_by_the_hash_and_comes_back_from_it() {
        assert_eq!(hash_for_view(View::Suggestions), "#/suggestions");
        assert_eq!(view_from_hash("#/suggestions"), View::Suggestions);
    }

    #[test]
    fn the_suggestions_screen_leaves_the_navbar_with_three_entries_and_biblioteca_marked() {
        assert_eq!(SCREENS.map(Screen::as_str), ["home", "library", "settings"]);
        assert_eq!(navbar_screen(View::Suggestions), Screen::Library);
        // A hash that merely resembles it is still not a destination: it falls back to Inicio.
        assert_eq!(view_from_hash("#/suggestion"), View::Screen(Screen::Home));
        assert_eq!(
            view_from_hash("#/suggestions/more"),
            View::Screen(Screen::Home)
        );
    }

    #[test]
    fn reader_origin_names_inicio_and_biblioteca_as_they_are() {
        assert_eq!(
            reader_origin(View::Screen(Screen::Home)),
            ReaderOrigin::Home
        );
        assert_eq!(
            reader_origin(View::Screen(Screen::Library)),
            ReaderOrigin::Library
        );
    }

    #[test]
    fn reader_origin_belongs_to_the_screen_that_holds_the_view() {
        assert_eq!(
            reader_origin(View::Category(HomeCategory::InProgress)),
            ReaderOrigin::Home
        );
        assert_eq!(reader_origin(View::Suggestions), ReaderOrigin::Library);
    }

    #[test]
    fn reader_origin_answers_with_one_of_its_two_screens_for_a_view_that_cannot_open_a_document() {
        assert_eq!(
            reader_origin(View::Settings(SettingsSection::App)),
            ReaderOrigin::Home
        );
        assert_eq!(
            reader_origin(View::Screen(Screen::Settings)),
            ReaderOrigin::Home
        );
    }

    #[test]
    fn settings_names_the_three_sections_in_the_order_the_board_draws_them() {
        assert_eq!(
            SETTINGS_SECTIONS.map(SettingsSection::as_str),
            ["library", "window", "app"]
        );
    }

    #[test]
    fn settings_is_reachable_at_the_three_addresses_the_spec_names() {
        assert_eq!(
            hash_for_view(View::Settings(SettingsSection::Library)),
            "#/settings/library"
        );
        assert_eq!(
            hash_for_view(View::Settings(SettingsSection::Window)),
            "#/settings/window"
        );
        assert_eq!(
            hash_for_view(View::Settings(SettingsSection::App)),
            "#/settings/app"
        );

        assert_eq!(
            view_from_hash("#/settings/library"),
            View::Settings(SettingsSection::Library)
        );
        assert_eq!(
            view_from_hash("#/settings/window"),
            View::Settings(SettingsSection::Window)
        );
        assert_eq!(
            view_from_hash("#/settings/app"),
            View::Settings(SettingsSection::App)
        );
    }

    #[test]
    fn settings_no_longer_routes_the_retired_lectura_section() {
        assert_eq!(
            view_from_hash("#/settings/reading"),
            View::Screen(Screen::Settings)
        );
    }

    #[test]
    fn settings_round_trips_every_sub_screen_through_its_hash_like_every_category() {
        for section in SETTINGS_SECTIONS {
            let view = View::Settings(section);
            assert_eq!(view_from_hash(&hash_for_view(view)), view);
        }
    }

    #[test]
    fn settings_falls_back_to_the_index_for_an_unknown_sub_screen() {
        assert_eq!(
            view_from_hash("#/settings/nonsense"),
            View::Screen(Screen::Settings)
        );
        assert_eq!(
            view_from_hash("#/settings/"),
            View::Screen(Screen::Settings)
        );
        // The index itself is still a plain screen, and still round-trips.
        assert_eq!(
            view_from_hash("#/settings"),
            View::Screen(Screen::Settings)
        );
        assert_eq!(
            hash_for_view(View::Screen(Screen::Settings)),
            "#/settings"
        );
    }

    #[test]
    fn settings_recognises_only_the_sub_screens_it_has() {
        for section in SETTINGS_SECTIONS {
            assert_eq!(SettingsSection::parse(section.as_str()), Some(section));
        }
        assert_eq!(SettingsSection::parse("library2"), None);
        assert_eq!(SettingsSection::parse(""), None);
        assert_eq!(SettingsSection::parse("category"), None);
    }

    #[test]
    fn names_every_section_and_says_what_lives_inside_it_in_one_sentence() {
        for section in SETTINGS_SECTIONS {
            let name = section.as_str();
            let title = settings_section_title(section, &english());
            let summary = settings_section_summary(section, &english());

            assert!(!title.trim().is_empty(), "{name}");
            assert!(!summary.trim().is_empty(), "{name}");
            assert_ne!(summary, title, "{name}");
            assert_eq!(sentence_count(&summary), 1, "{name}: \"{summary}\"");

            assert_ne!(settings_section_title(section, &spanish()), title, "{name}");
            assert_ne!(settings_section_summary(section, &spanish()), summary, "{name}");
        }
    }

    #[test]
    fn gives_every_sub_screen_a_line_saying_what_it_is_for() {
        for section in SETTINGS_SECTIONS {
            let name = section.as_str();
            let purpose = settings_section_purpose(section, &english());

            assert!(!purpose.trim().is_empty(), "{name}");
            assert_eq!(sentence_count(&purpose), 1, "{name}: \"{purpose}\"");
            assert_ne!(
                purpose,
                settings_section_summary(section, &english()),
                "{name}"
            );
            assert_ne!(settings_section_purpose(section, &spanish()), purpose, "{name}");
        }
    }

    #[test]
    fn a_section_says_its_own_thing_in_the_index_summary_and_in_the_sub_screens_purpose() {
        for section in SETTINGS_SECTIONS {
            let name = section.as_str();
            let words = [
                settings_section_title(section, &english()),
                settings_section_summary(section, &english()),
                settings_section_purpose(section, &english()),
            ];
            let mut distinct = words.to_vec();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), 3, "{name}");
        }
    }

    #[test]
    fn keeps_the_section_marked_in_the_navbar_while_a_sub_screen_is_open() {
        for section in SETTINGS_SECTIONS {
            assert_eq!(navbar_screen(View::Settings(section)), Screen::Settings);
        }
    }

    #[test]
    fn keeps_inicio_marked_for_a_category_and_names_every_screen_as_itself() {
        for category in HOME_CATEGORIES {
            assert_eq!(navbar_screen(View::Category(category)), Screen::Home);
        }
        for screen in SCREENS {
            assert_eq!(navbar_screen(View::Screen(screen)), screen);
        }
    }

    #[test]
    fn gives_every_category_a_screen_of_its_own_that_its_hash_round_trips() {
        for category in HOME_CATEGORIES {
            let view = View::Category(category);
            assert_eq!(view_from_hash(&hash_for_view(view)), view);
        }
    }

    #[test]
    fn falls_back_to_inicio_for_an_unknown_category_like_an_unknown_screen() {
        assert_eq!(
            view_from_hash("#/category/nonsense"),
            View::Screen(Screen::Home)
        );
    }

    #[test]
    fn states_every_categories_definition_and_the_stale_threshold_with_it() {
        for category in HOME_CATEGORIES {
            assert!(!category_definition(category, &english()).trim().is_empty());
            assert_ne!(
                category_definition(category, &spanish()),
                category_definition(category, &english())
            );
        }
        let days = STALE_AFTER_DAYS.to_string();
        assert!(category_definition(HomeCategory::Stale, &english()).contains(&days));
        assert!(category_definition(HomeCategory::Stale, &spanish()).contains(&days));
    }

    #[test]
    fn watched_folders_distinguishes_a_pending_load_from_a_genuinely_empty_list() {
        assert_eq!(
            describe_watched_folders(None, &english()),
            Some("Reading the folders the store has recorded…".to_string())
        );
        assert_eq!(
            describe_watched_folders(Some(&[]), &english()),
            Some("No folder has been recorded yet. A scan records one.".to_string())
        );
    }

    #[test]
    fn watched_folders_has_no_message_once_a_folder_exists() {
        let folders = [watched(1, "/library")];
        assert_eq!(describe_watched_folders(Some(&folders), &english()), None);
    }

    #[test]
    fn the_string_catalogue_holds_the_same_keys_in_both_languages_and_no_blank_value() {
        for key in catalog::KEYS {
            let en = catalog::en(key);
            let es = catalog::es(key);
            assert!(en.is_some(), "english misses {key}");
            assert!(es.is_some(), "spanish misses {key}");
            let en = en.unwrap_or_default();
            let es = es.unwrap_or_default();
            assert!(!en.trim().is_empty(), "English value for {key}");
            assert!(!es.trim().is_empty(), "Spanish value for {key}");
        }
    }

    #[test]
    fn names_the_folder_that_covers_a_subfolder_of_it() {
        let folders = [watched(1, "/lib/pdfs"), watched(2, "/other")];
        assert_eq!(
            covering_folder(&folders, "/lib/pdfs/novelas").map(|folder| folder.path.as_str()),
            Some("/lib/pdfs")
        );
    }

    #[test]
    fn treats_a_sibling_that_shares_a_prefix_as_unrelated() {
        let folders = [watched(1, "/lib/pdfs")];
        assert_eq!(covering_folder(&folders, "/lib/pdfs-old"), None);
    }

    #[test]
    fn covers_the_same_folder_deeper_ones_and_nothing_unrelated() {
        let folders = [watched(1, "/lib/pdfs")];
        assert_eq!(
            covering_folder(&folders, "/lib/pdfs").map(|folder| folder.id),
            Some(1)
        );
        assert_eq!(
            covering_folder(&folders, "/lib/pdfs/").map(|folder| folder.id),
            Some(1)
        );
        assert_eq!(
            covering_folder(&folders, "/lib/pdfs/2024/enero").map(|folder| folder.id),
            Some(1)
        );
        assert_eq!(covering_folder(&folders, "/music"), None);
        assert_eq!(covering_folder(&folders, "/lib"), None);
    }

    #[test]
    fn says_a_folder_is_already_watched_when_it_covers_itself() {
        let covered = watched(1, "/lib/pdfs");
        assert_eq!(
            describe_covered_folder(&covered, "/lib/pdfs", &english()),
            "That folder is already watched, so it was not added."
        );
        // A trailing separator is the same folder, not a different one.
        assert_eq!(
            describe_covered_folder(&covered, "/lib/pdfs/", &english()),
            "That folder is already watched, so it was not added."
        );
    }

    #[test]
    fn names_the_covering_folder_when_it_is_a_different_one() {
        let covered = watched(1, "/lib/pdfs");
        assert_eq!(
            describe_covered_folder(&covered, "/lib/pdfs/novelas", &english()),
            "That folder is inside /lib/pdfs, which is already watched, so it was not added."
        );
    }

    #[test]
    fn the_refusal_sentence_speaks_spanish_too() {
        let covered = watched(1, "/lib/pdfs");
        assert_eq!(
            describe_covered_folder(&covered, "/lib/pdfs", &spanish()),
            "Esa carpeta ya está vigilada, así que no se agregó."
        );
        assert!(describe_covered_folder(&covered, "/lib/pdfs/novelas", &spanish())
            .contains("está dentro de /lib/pdfs"));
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
    fn states_the_count_and_says_one_as_one() {
        assert_eq!(
            describe_removal(&removal(1, 0), &english()),
            "1 document of this folder leaves your library."
        );
        assert_eq!(
            describe_removal(&removal(7, 0), &english()),
            "7 documents of this folder leave your library."
        );
        assert_eq!(
            describe_removal(&removal(1, 0), &spanish()),
            "1 documento de esta carpeta sale de su biblioteca."
        );
    }

    #[test]
    fn distinguishes_an_empty_folder_from_one_whose_documents_another_watch_still_covers() {
        assert_eq!(
            describe_removal(&removal(0, 3), &english()),
            "Every document of this folder stays: another watched folder still covers it."
        );
        assert_eq!(
            describe_removal(&removal(0, 3), &spanish()),
            "Todos los documentos de esta carpeta se quedan: otra carpeta vigilada todavía los cubre."
        );
        assert!(!describe_removal(&removal(0, 3), &english()).contains("is in your library"));
    }

    #[test]
    fn says_so_when_no_document_is_involved() {
        assert_eq!(
            describe_removal(&removal(0, 0), &english()),
            "No document of this folder is in your library, so only the watch is removed."
        );
        assert_eq!(
            describe_removal(&removal(0, 0), &spanish()),
            "No hay ningún documento de esta carpeta en su biblioteca, así que solo se quita la vigilancia."
        );
    }
}
