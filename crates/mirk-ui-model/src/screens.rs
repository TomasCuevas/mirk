//! Which screen is shown, and the wording the shell shows around it.
//!
//! The decisions live here as plain values and functions, so they can be tested without mounting a
//! component and so no screen can invent its own wording. `screens.rs` owns the shell — the
//! destinations and the hash that names one, the headings and definitions of the home categories, and
//! the text of the screens that do not list documents — while the honesty rule about reading progress
//! belongs to `library.ts` (T4).

use mirk_i18n::{Locale, Translate};
use mirk_store::HistoryBackupInfo;

use crate::history::{month_short, LocalDate, LocalZone, SystemZone};

/// The four destinations of the permanent left rail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Library,
    History,
    Settings,
}

/// Every screen, in navbar order.
pub const SCREENS: [Screen; 4] = [
    Screen::Home,
    Screen::Library,
    Screen::History,
    Screen::Settings,
];

impl Screen {
    /// The screen's own name, the word the hash and the catalogue key carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            Screen::Home => "home",
            Screen::Library => "library",
            Screen::History => "history",
            Screen::Settings => "settings",
        }
    }

    /// Whether a string names a screen. Anything else is not a destination.
    pub fn parse(value: &str) -> Option<Screen> {
        SCREENS
            .iter()
            .copied()
            .find(|screen| screen.as_str() == value)
    }
}

/// The home categories and the stale threshold have ONE home: `mirk-library-model` owns the
/// definitions `library.ts` gave them, and this module re-exports them so a screen and a hash never
/// disagree about a category's name or its order.
pub use mirk_library_model::library::{HomeCategory, HOME_CATEGORIES, STALE_AFTER_DAYS};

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

/// A hash-named view: one of the rail screens or one home category's list on a screen of its own
/// (B2). Ajustes is one merged screen, so every `#/settings...` alias lands on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Screen(Screen),
    Category(HomeCategory),
}

/// The view a hash names, defaulting to Inicio.
///
/// A category list is a screen of its own rather than a flag on Inicio, so a reload or a shared link
/// lands on the list the reader was looking at; an unknown category falls back to Inicio the same way
/// [`screen_from_hash`] falls back for an unknown screen. Every old `#/settings/...` alias lands on
/// the one merged Ajustes screen rather than on Inicio.
pub fn view_from_hash(hash: &str) -> View {
    let name = hash_name(hash);

    if let Some(category) = name.strip_prefix("category/") {
        if let Some(category) = HomeCategory::parse(category) {
            return View::Category(category);
        }
    }

    if name == Screen::Settings.as_str() || name.starts_with("settings/") {
        return View::Screen(Screen::Settings);
    }

    View::Screen(Screen::parse(name).unwrap_or(Screen::Home))
}

/// The hash that names a view. The inverse of [`view_from_hash`].
pub fn hash_for_view(view: View) -> String {
    match view {
        View::Category(category) => format!("#/category/{}", category.as_str()),
        View::Screen(screen) => hash_for_screen(screen),
    }
}

/// The navbar destination a view belongs to.
///
/// A category list belongs to Inicio, so the rail keeps that destination marked while the reader is
/// inside one rather than marking nothing. The rule lives here, once, because it is the same rule for
/// every kind of view.
pub fn navbar_screen(view: View) -> Screen {
    match view {
        View::Category(_) => Screen::Home,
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
/// A category list is a view OF a navbar screen — Inicio's — and that parent is the page the owner's
/// rule names, so it answers with it instead of inventing a third destination. A document cannot be
/// opened from Ajustes at all; answering `Home` for it is still owed, because the alternative would be
/// an origin the rule does not have.
pub fn reader_origin(view: View) -> ReaderOrigin {
    if navbar_screen(view) == Screen::Library {
        ReaderOrigin::Library
    } else {
        ReaderOrigin::Home
    }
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
        Some([]) => Some(t.get("settings.folders.empty")),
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
        let covers = wanted.len() >= watched.len()
            && watched.iter().zip(&wanted).all(|(one, other)| one == other);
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
pub fn describe_covered_folder(covered: &WatchedFolder, candidate: &str, t: &Translate) -> String {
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

/// The shell's own description of one history backup: its local date and time, and its counts.
///
/// The backup date is `27 dic 2026 · 10:14` in Spanish and `Dec 27, 2026 · 10:14` in English, using
/// the same short month names as the calendar and the host's local clock.
pub fn format_history_backup_date(unix_secs: i64, t: &Translate) -> String {
    let date = SystemZone.local_date(unix_secs);
    let (hour, minute) = local_clock(unix_secs).unwrap_or_else(|| utc_clock(unix_secs));
    format_history_backup_date_parts(date, hour, minute, t)
}

/// Formats an explicit local date and clock time; tests use this without depending on the host zone.
pub fn format_history_backup_date_parts(
    date: LocalDate,
    hour: u32,
    minute: u32,
    t: &Translate,
) -> String {
    let day = date.day.to_string();
    let year = date.year.to_string();
    let month = month_short(date.month, t);
    let month = if t.locale() == Locale::Es {
        lowercase_first(&month)
    } else {
        month
    };
    let time = format!("{hour:02}:{minute:02}");
    t.with(
        "history.backups.date",
        &[
            ("day", &day),
            ("month", &month),
            ("year", &year),
            ("time", &time),
        ],
    )
}

fn lowercase_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(unix)]
fn local_clock(unix_secs: i64) -> Option<(u32, u32)> {
    let time = libc::time_t::try_from(unix_secs).ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::localtime_r(&time, &mut tm) };
    if result.is_null() {
        return None;
    }
    Some((
        u32::try_from(tm.tm_hour).ok()?,
        u32::try_from(tm.tm_min).ok()?,
    ))
}

#[cfg(windows)]
fn local_clock(unix_secs: i64) -> Option<(u32, u32)> {
    let time = libc::time_t::try_from(unix_secs).ok()?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::localtime_s(&mut tm, &time) };
    if result != 0 {
        return None;
    }
    Some((
        u32::try_from(tm.tm_hour).ok()?,
        u32::try_from(tm.tm_min).ok()?,
    ))
}

#[cfg(not(any(unix, windows)))]
fn local_clock(_unix_secs: i64) -> Option<(u32, u32)> {
    None
}

fn utc_clock(unix_secs: i64) -> (u32, u32) {
    let seconds = unix_secs.rem_euclid(86_400);
    ((seconds / 3_600) as u32, ((seconds % 3_600) / 60) as u32)
}

/// The backup row's four counts: `4 documentos · 12 sesiones · 84 visitas · 3 lecturas externas`.
pub fn format_history_backup_counts(info: &HistoryBackupInfo, t: &Translate) -> String {
    let documents = count_label(
        info.document_count,
        "history.backups.documentsOne",
        "history.backups.documentsMany",
        t,
    );
    let sessions = count_label(
        info.session_count,
        "history.backups.sessionsOne",
        "history.backups.sessionsMany",
        t,
    );
    let visits = count_label(
        info.visit_count,
        "history.backups.visitsOne",
        "history.backups.visitsMany",
        t,
    );
    let external = count_label(
        info.external_reading_count,
        "history.backups.externalOne",
        "history.backups.externalMany",
        t,
    );
    t.with(
        "history.backups.counts",
        &[
            ("documents", &documents),
            ("sessions", &sessions),
            ("visits", &visits),
            ("external", &external),
        ],
    )
}

fn count_label(count: usize, one_key: &str, many_key: &str, t: &Translate) -> String {
    if count == 1 {
        t.get(one_key)
    } else {
        t.with(many_key, &[("count", &count.to_string())])
    }
}

/// One styled run of a confirmation dialog's body.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HistoryDialogSpan {
    Text(String),
    Strong(String),
}

/// The copy of one history confirmation dialog.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HistoryDialogParts {
    pub eyebrow: String,
    pub title: String,
    pub body: Vec<HistoryDialogSpan>,
    pub callout: String,
}

fn dialog_body_with_strong_date(
    key: &str,
    backup_date: &str,
    t: &Translate,
) -> Vec<HistoryDialogSpan> {
    let full = t.with(key, &[("date", backup_date)]);
    if backup_date.is_empty() {
        return vec![HistoryDialogSpan::Text(full)];
    }
    let Some((before, after)) = full.split_once(backup_date) else {
        return vec![HistoryDialogSpan::Text(full)];
    };
    let mut spans = Vec::new();
    if !before.is_empty() {
        spans.push(HistoryDialogSpan::Text(before.to_string()));
    }
    spans.push(HistoryDialogSpan::Strong(backup_date.to_string()));
    if !after.is_empty() {
        spans.push(HistoryDialogSpan::Text(after.to_string()));
    }
    spans
}

pub fn clear_dialog_parts(t: &Translate) -> HistoryDialogParts {
    HistoryDialogParts {
        eyebrow: t.get("history.heading"),
        title: t.get("history.clear.title"),
        body: vec![HistoryDialogSpan::Text(t.get("history.clear.body"))],
        callout: t.get("history.clear.callout"),
    }
}

pub fn restore_dialog_parts(backup_date: &str, t: &Translate) -> HistoryDialogParts {
    HistoryDialogParts {
        eyebrow: t.get("history.heading"),
        title: t.get("history.restore.title"),
        body: dialog_body_with_strong_date("history.restore.body", backup_date, t),
        callout: t.get("history.restore.callout"),
    }
}

pub fn delete_dialog_parts(backup_date: &str, t: &Translate) -> HistoryDialogParts {
    HistoryDialogParts {
        eyebrow: t.get("history.eyebrow.copies"),
        title: t.get("history.delete.title"),
        body: dialog_body_with_strong_date("history.delete.body", backup_date, t),
        callout: t.get("history.delete.callout"),
    }
}

/// The inline notice left on Historial after an action.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HistoryNotice {
    Cleared,
    Restored { skipped_documents: usize },
    Deleted,
    ClearFailed,
    RestoreFailed,
    DeleteFailed,
    BackupsUnavailable(String),
    StoreUnavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistoryNoticeTone {
    Success,
    Danger,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HistoryNoticeText {
    pub text: String,
    pub tone: HistoryNoticeTone,
}

/// The localized sentence and tone of one history notice.
pub fn history_notice_text(notice: &HistoryNotice, t: &Translate) -> HistoryNoticeText {
    match notice {
        HistoryNotice::Cleared => HistoryNoticeText {
            text: t.get("history.notice.cleared"),
            tone: HistoryNoticeTone::Success,
        },
        HistoryNotice::Restored { skipped_documents } => HistoryNoticeText {
            text: if *skipped_documents == 0 {
                t.get("history.notice.restored")
            } else if *skipped_documents == 1 {
                t.get("history.notice.restoredSkippedOne")
            } else {
                t.with(
                    "history.notice.restoredSkippedMany",
                    &[("count", &skipped_documents.to_string())],
                )
            },
            tone: HistoryNoticeTone::Success,
        },
        HistoryNotice::Deleted => HistoryNoticeText {
            text: t.get("history.notice.deleted"),
            tone: HistoryNoticeTone::Success,
        },
        HistoryNotice::ClearFailed => HistoryNoticeText {
            text: t.get("history.error.clear"),
            tone: HistoryNoticeTone::Danger,
        },
        HistoryNotice::RestoreFailed => HistoryNoticeText {
            text: t.get("history.error.restore"),
            tone: HistoryNoticeTone::Danger,
        },
        HistoryNotice::DeleteFailed => HistoryNoticeText {
            text: t.get("history.error.delete"),
            tone: HistoryNoticeTone::Danger,
        },
        HistoryNotice::BackupsUnavailable(message) => HistoryNoticeText {
            text: t.with("history.error.backups", &[("message", message)]),
            tone: HistoryNoticeTone::Danger,
        },
        HistoryNotice::StoreUnavailable => HistoryNoticeText {
            text: t.get("history.error.store"),
            tone: HistoryNoticeTone::Danger,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::{catalog, Locale};

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn backup_info() -> HistoryBackupInfo {
        HistoryBackupInfo {
            id: "history-1-0.json".to_string(),
            created_at: 1_798_000_000,
            document_count: 4,
            session_count: 12,
            visit_count: 84,
            external_reading_count: 3,
        }
    }

    #[test]
    fn backup_rows_state_the_local_date_and_counts_in_both_languages() {
        let date = LocalDate {
            year: 2026,
            month: 12,
            day: 27,
        };
        assert_eq!(
            format_history_backup_date_parts(date, 10, 14, &spanish()),
            "27 dic 2026 · 10:14"
        );
        assert_eq!(
            format_history_backup_date_parts(date, 10, 14, &english()),
            "Dec 27, 2026 · 10:14"
        );
        assert_eq!(
            format_history_backup_counts(&backup_info(), &spanish()),
            "4 documentos · 12 sesiones · 84 visitas · 3 lecturas externas"
        );
        assert_eq!(
            format_history_backup_counts(&backup_info(), &english()),
            "4 documents · 12 sessions · 84 visits · 3 external readings"
        );
        let one = HistoryBackupInfo {
            id: "history-1-0.json".to_string(),
            created_at: 1_798_000_000,
            document_count: 1,
            session_count: 1,
            visit_count: 1,
            external_reading_count: 1,
        };
        assert_eq!(
            format_history_backup_counts(&one, &spanish()),
            "1 documento · 1 sesión · 1 visita · 1 lectura externa"
        );
    }

    fn text(value: &str) -> HistoryDialogSpan {
        HistoryDialogSpan::Text(value.to_string())
    }

    fn strong(value: &str) -> HistoryDialogSpan {
        HistoryDialogSpan::Strong(value.to_string())
    }

    #[test]
    fn confirmation_copy_matches_the_approved_boards() {
        let es = spanish();
        let en = english();
        let clear = clear_dialog_parts(&es);
        assert_eq!(clear.eyebrow, "Historial");
        assert_eq!(clear.title, "¿Limpiar el historial?");
        assert_eq!(
            clear.body,
            vec![text(
                "Se borran las páginas, el tiempo y las lecturas externas de todos los años. Las posiciones de lectura, la biblioteca y los ajustes no cambian."
            )]
        );
        assert_eq!(
            clear.callout,
            "Antes de limpiar se guarda una copia automática. Queda disponible en Copias."
        );

        let restore = restore_dialog_parts("21 dic 2026 · 18:02", &es);
        assert_eq!(restore.eyebrow, "Historial");
        assert_eq!(restore.title, "¿Restaurar esta copia?");
        assert_eq!(
            restore.body,
            vec![
                text("Las lecturas de la copia del "),
                strong("21 dic 2026 · 18:02"),
                text(" se suman al historial actual. No se borra ninguna lectura existente."),
            ]
        );
        assert_eq!(
            restore.callout,
            "Los documentos que ya no estén en la biblioteca se omiten. La copia queda disponible en Copias."
        );
        let restore_en = restore_dialog_parts("Dec 21, 2026 · 18:02", &en);
        assert_eq!(
            restore_en.body,
            vec![
                text("The readings in the backup from "),
                strong("Dec 21, 2026 · 18:02"),
                text(" are added to the current history. No existing reading is deleted."),
            ]
        );
        assert_eq!(
            restore_en.callout,
            "Documents that are no longer in the library are skipped. The backup stays available in Backups."
        );

        let delete = delete_dialog_parts("14 dic 2026 · 09:30", &en);
        assert_eq!(delete.eyebrow, "Backups");
        assert_eq!(delete.title, "Delete this backup?");
        assert_eq!(
            delete.body,
            vec![
                text("Only the backup from "),
                strong("14 dic 2026 · 09:30"),
                text(" is removed."),
            ]
        );
        assert_eq!(
            delete.callout,
            "The current history does not change and the other backups remain available."
        );
    }

    #[test]
    fn backup_manager_copy_only_promises_clear_backups() {
        let es = spanish();
        let en = english();
        assert_eq!(
            es.get("history.backups.subtitle"),
            "Se crean automáticamente al limpiar el historial."
        );
        assert_eq!(
            en.get("history.backups.subtitle"),
            "They are created automatically when clearing history."
        );
        assert_eq!(
            es.get("history.backups.emptyBody"),
            "Al limpiar el historial se guardará una copia automática acá."
        );
        assert_eq!(
            en.get("history.backups.emptyBody"),
            "Clearing history will save an automatic backup here."
        );
    }

    #[test]
    fn history_notices_report_successes_and_failures_honestly() {
        let es = spanish();
        let en = english();
        assert_eq!(
            history_notice_text(&HistoryNotice::Cleared, &en),
            HistoryNoticeText {
                text: "History cleared. An automatic backup was saved.".to_string(),
                tone: HistoryNoticeTone::Success,
            }
        );
        assert_eq!(
            history_notice_text(
                &HistoryNotice::Restored {
                    skipped_documents: 0
                },
                &es
            )
            .text,
            "Historial combinado."
        );
        assert_eq!(
            history_notice_text(
                &HistoryNotice::Restored {
                    skipped_documents: 0
                },
                &en
            )
            .text,
            "Backup readings merged into the current history."
        );
        assert_eq!(
            history_notice_text(
                &HistoryNotice::Restored {
                    skipped_documents: 1
                },
                &es
            )
            .text,
            "Historial combinado. 1 documento ya no está en la biblioteca y se omitió."
        );
        let skipped = history_notice_text(
            &HistoryNotice::Restored {
                skipped_documents: 2,
            },
            &es,
        );
        assert_eq!(
            skipped.text,
            "Historial combinado. 2 documentos ya no están en la biblioteca y se omitieron."
        );
        assert_eq!(skipped.tone, HistoryNoticeTone::Success);

        for (notice, expected) in [
            (
                HistoryNotice::ClearFailed,
                "No se pudo guardar la copia. El historial no se modificó.",
            ),
            (
                HistoryNotice::RestoreFailed,
                "No se pudo restaurar la copia. El historial actual y las copias quedan como estaban.",
            ),
            (
                HistoryNotice::DeleteFailed,
                "No se pudo borrar la copia. El historial actual y las copias quedan como estaban.",
            ),
            (
                HistoryNotice::StoreUnavailable,
                "El almacén del historial no está disponible.",
            ),
        ] {
            let text = history_notice_text(&notice, &es);
            assert_eq!(text.text, expected);
            assert_eq!(text.tone, HistoryNoticeTone::Danger);
            assert!(!text.text.contains("Historial combinado"));
            assert!(!text.text.contains("Historial limpiado"));
        }
        assert_eq!(
            history_notice_text(&HistoryNotice::BackupsUnavailable("disk".to_string()), &en).text,
            "Could not read the backups: disk"
        );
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

    #[test]
    fn resolves_each_screens_own_hash() {
        assert_eq!(screen_from_hash("#/home"), Screen::Home);
        assert_eq!(screen_from_hash("#/library"), Screen::Library);
        assert_eq!(screen_from_hash("#/history"), Screen::History);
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
            assert_eq!(
                view_from_hash(&hash_for_screen(screen)),
                View::Screen(screen)
            );
        }
    }

    #[test]
    fn the_retired_suggestions_address_falls_back_to_inicio() {
        assert_eq!(view_from_hash("#/suggestions"), View::Screen(Screen::Home));
        assert_eq!(
            view_from_hash("#/suggestions/more"),
            View::Screen(Screen::Home)
        );
        assert_eq!(view_from_hash("#/suggestion"), View::Screen(Screen::Home));
    }

    #[test]
    fn the_navbar_has_four_entries_and_biblioteca_stays_marked_for_its_views() {
        assert_eq!(
            SCREENS.map(Screen::as_str),
            ["home", "library", "history", "settings"]
        );
        assert_eq!(
            navbar_screen(View::Screen(Screen::Library)),
            Screen::Library
        );
        assert_eq!(navbar_screen(View::Screen(Screen::Home)), Screen::Home);
        assert_eq!(
            navbar_screen(View::Screen(Screen::History)),
            Screen::History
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
        assert_eq!(
            reader_origin(View::Screen(Screen::Library)),
            ReaderOrigin::Library
        );
    }

    #[test]
    fn reader_origin_answers_with_one_of_its_two_screens_for_a_view_that_cannot_open_a_document() {
        assert_eq!(
            reader_origin(View::Screen(Screen::Settings)),
            ReaderOrigin::Home
        );
        assert_eq!(
            reader_origin(View::Screen(Screen::History)),
            ReaderOrigin::Home
        );
    }

    #[test]
    fn every_settings_alias_opens_the_one_merged_ajustes_screen() {
        for hash in [
            "#/settings",
            "#/settings/library",
            "#/settings/app",
            "#/settings/window",
            "#/settings/nonsense",
            "#/settings/",
        ] {
            assert_eq!(
                view_from_hash(hash),
                View::Screen(Screen::Settings),
                "{hash}"
            );
        }
        assert_eq!(hash_for_view(View::Screen(Screen::Settings)), "#/settings");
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
        assert!(
            describe_covered_folder(&covered, "/lib/pdfs/novelas", &spanish())
                .contains("está dentro de /lib/pdfs")
        );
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
