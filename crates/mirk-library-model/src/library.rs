//! The library screen's decisions, as plain functions with no DOM and no framework.
//!
//! Everything here is a value the interface renders: a reading position turned into a sentence, an
//! empty library turned into a message, a provider turned into a capability statement. Keeping it out
//! of the view means it can be tested without mounting anything — and, more importantly, that the
//! honesty rules have one home instead of living in template markup.
//!
//! # The rule this module exists to enforce
//!
//! Progress is stated **with its provenance, in words**, and a card states it **always as a
//! percentage** from 0 % to 100 % (S7 of `odd/tasks/mirk-v2.md`): no card shows a current page
//! instead. The provenance sentence still names where the number came from, and the percentage never
//! invents a denominator: a position with no total of its own counts against the scanner's page count
//! when it has one, and otherwise says 0 %.
//!
//! # Zero-based pages
//!
//! The store is zero-based; people count pages from one. The conversion happens here, at the only
//! boundary that renders a page to a person.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use mirk_i18n::{Translate, UNKNOWN_ERROR_CODE};

use crate::text::locale_compare;

/// A reading position with its provenance, as returned by the `list_library` command.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Progress {
    /// Zero-based page index, exactly as stored.
    pub page: u32,
    /// Total pages when the position's own source knew one; never invented.
    pub total: Option<u32>,
    /// `"native"`, `"manual"`, or an external provider id such as `"evince-gvfs"`.
    pub source: String,
    /// `"exact"`, `"close-time"`, `"manual"` or `"unknown"`.
    pub confidence: String,
    /// Unix seconds when the app wrote the row — when we looked, not when the person read.
    pub recorded_at: Option<i64>,
    /// Unix seconds when a source that observed the reading says it happened.
    ///
    /// `None` is not "long ago": it is the honest answer for a document no source ever recorded, and
    /// the category rule and carousels' order read this field and never `recorded_at`.
    pub read_at: Option<i64>,
}

/// Which of the two cover sources is in force (R19).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverSource {
    Page,
    Image,
}

/// One document in the library view.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LibraryEntry {
    pub id: i64,
    pub path: String,
    /// The title to display, already resolved by the core (R31).
    pub title: String,
    /// The reader's own title, or `None` when they have not set one.
    pub user_title: Option<String>,
    /// The authors to display, already resolved by the core (R42/S4).
    pub authors: Vec<String>,
    /// The reader's own authors, in the order they gave them.
    pub reader_authors: Vec<String>,
    /// Page count from the scanner; `None` when it was never established.
    pub pages: Option<u32>,
    pub progress: Option<Progress>,
    /// The page the reader chose for the cover, zero-based, or `None` for the first page (R32).
    pub cover_page: Option<u32>,
    /// The file name of an image the reader supplied, inside the covers directory (R32).
    pub cover_image: Option<String>,
    /// Which cover source is in force; `None` is a library written before the choice existed.
    pub cover_source: Option<CoverSource>,
}

/// What the `open_containing_folder` command returns when the folder is opened.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OpenedFolder {
    pub folder: String,
    pub viewer: String,
}

/// What the `open_document` command returns when the document is opened.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OpenedDocument {
    /// The document that was opened, by path.
    pub path: String,
    /// The program that opened it.
    pub viewer: String,
    /// The zero-based page it resumed at, or `None` when opened at its beginning.
    pub page: Option<u32>,
}

/// What a card's "open the document" action produced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DocumentActionOutcome {
    Opened {
        path: String,
        viewer: String,
        page: Option<u32>,
    },
    Failed {
        message: String,
    },
}

/// What a card's "open containing folder" action produced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FolderActionOutcome {
    Opened { folder: String, viewer: String },
    Failed { message: String },
}

/// Decides the folder action's outcome from the command's settled answer, and nothing else.
///
/// A fulfilled answer is the folder that was opened and the viewer that opened it; a rejection is a
/// failure whose message the caller reports to the console. A failure is never dressed up as an opened
/// folder.
pub fn folder_action_outcome(settled: Result<OpenedFolder, String>) -> FolderActionOutcome {
    match settled {
        Ok(opened) => FolderActionOutcome::Opened {
            folder: opened.folder,
            viewer: opened.viewer,
        },
        Err(message) => FolderActionOutcome::Failed { message },
    }
}

/// Decides the open-document action's outcome from the command's settled answer, and nothing else.
///
/// A fulfilled answer is the document, the program and the resumed page; a rejection is a failure whose
/// message is logged. A failure is never dressed up as an opened document.
pub fn document_action_outcome(settled: Result<OpenedDocument, String>) -> DocumentActionOutcome {
    match settled {
        Ok(opened) => DocumentActionOutcome::Opened {
            path: opened.path,
            viewer: opened.viewer,
            page: opened.page,
        },
        Err(message) => DocumentActionOutcome::Failed { message },
    }
}

/// A progress provider and whether this machine can use it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Provider {
    pub id: String,
    pub capability: String,
    pub availability: String,
}

/// A document the scan counted and persisted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CountedDocument {
    pub path: String,
    pub pages: u32,
    pub title: Option<String>,
    pub author: Option<String>,
}

/// A path the scan could not turn into a counted document, and why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScanFailure {
    pub path: String,
    /// The raw cause the backend wrote, for the log; the interface never renders it.
    pub reason: String,
    /// The catalogue code the cause maps to; absent says `unknown`.
    pub reason_code: Option<String>,
}

/// A failure the desktop labelled with a cause.
///
/// `reason` is the raw text for the log, and `reason_code` is the stable name the interface translates.
/// A screen that renders `reason` is the defect the code exists to prevent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FailureReason {
    pub reason: String,
    pub reason_code: Option<String>,
}

/// Reads a rejection that carries a cause, degrading anything else to the unknown code.
///
/// `reason` is the labelled cause when the rejection carried one, or the plain string a command without
/// labels still throws; `reason_code` is its catalogue code when present. An absent or empty reason
/// becomes `"unknown"`, and an absent code says [`UNKNOWN_ERROR_CODE`] — the text is kept for the log
/// and the generic phrase is said on screen.
pub fn failure_reason(reason: Option<&str>, reason_code: Option<&str>) -> FailureReason {
    let reason = match reason {
        Some(text) if !text.is_empty() => text,
        _ => "unknown",
    };
    let code = reason_code.unwrap_or(UNKNOWN_ERROR_CODE);
    FailureReason {
        reason: reason.to_string(),
        reason_code: Some(code.to_string()),
    }
}

/// One line of the scan's failure list (S5 of `odd/tasks/error-phrases.md`).
///
/// The envelope is unchanged — `{path}: {reason}` — and only the substitution changed: the path stays
/// verbatim and `{reason}` is the catalogue's sentence for the code.
pub fn scan_failure_line(failure: &ScanFailure, t: &Translate) -> String {
    let reason = t.error_sentence(failure.reason_code.as_deref());
    t.with(
        "scan.failure",
        &[("path", &failure.path), ("reason", &reason)],
    )
}

/// The scan's own banner, translated the same way.
pub fn scan_error_line(error: &FailureReason, t: &Translate) -> String {
    let message = t.error_sentence(error.reason_code.as_deref());
    t.with("scan.error", &[("message", &message)])
}

/// Why a document could not be opened in the reader, from pdf.js's exception TYPE.
///
/// The name is matched rather than the message: a reworded message must not change which sentence the
/// person reads. A `ResponseException` is `document-missing` only when pdf.js marked it missing; anything
/// else is `unknown`.
pub fn reader_reason_code(name: Option<&str>, missing: bool) -> &'static str {
    match name {
        Some("PasswordException") => "document-encrypted",
        Some("InvalidPDFException") => "document-corrupt",
        Some("ResponseException") if missing => "document-missing",
        _ => UNKNOWN_ERROR_CODE,
    }
}

/// The reader's envelope with the code's sentence, never the raw failure.
pub fn reader_failure_line(name: Option<&str>, missing: bool, t: &Translate) -> String {
    let message = t.error_sentence(Some(reader_reason_code(name, missing)));
    t.with("reader.failed", &[("message", &message)])
}

/// What a scan of one folder returned.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScanReport {
    pub root: String,
    pub discovered: Vec<String>,
    pub counted: Vec<CountedDocument>,
    pub skipped: Vec<String>,
    pub failures: Vec<ScanFailure>,
}

/// The colours the progress fill travels through, at the fractions that anchor them (R38, L68).
///
/// Four user-named colours are landmarks of one continuous ramp: green is reached at 70 %, and a fifth
/// deepened green stop keeps the last stretch moving instead of flattening. The stops were lifted for
/// the dark canvas until every point clears 3:1 against the track.
const PROGRESS_STOPS: [(f64, &str); 5] = [
    (0.0, "#ff5a52"),
    (0.28, "#ff8a3d"),
    (0.5, "#f0b429"),
    (0.7, "#6ee7a0"),
    (1.0, "#2fbf71"),
];

/// A colour in OKLab: perceptual lightness, then the two opponent axes.
struct Oklab {
    l: f64,
    a: f64,
    b: f64,
}

/// The colour of the progress fill for a fraction read (R38).
///
/// One continuous ramp, interpolated in OKLab so intermediate colours keep their chroma and lightness.
/// The input is clamped to `0..1`, and `NaN` takes the floor (red at 0 %, which is also what an empty
/// fill draws). The output is a plain `rgb(r, g, b)` string.
pub fn progress_color(fraction: f64) -> String {
    let clamped = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };

    let mut index = 0;
    while index < PROGRESS_STOPS.len() - 2 && clamped > PROGRESS_STOPS[index + 1].0 {
        index += 1;
    }
    let (from_at, from_hex) = PROGRESS_STOPS[index];
    let (to_at, to_hex) = PROGRESS_STOPS[index + 1];
    let span = to_at - from_at;
    let position = if span == 0.0 {
        0.0
    } else {
        (clamped - from_at) / span
    };

    let start = hex_to_oklab(from_hex);
    let end = hex_to_oklab(to_hex);
    oklab_to_rgb(Oklab {
        l: start.l + (end.l - start.l) * position,
        a: start.a + (end.a - start.a) * position,
        b: start.b + (end.b - start.b) * position,
    })
}

/// `#rrggbb` to OKLab, through linear sRGB (Ottosson's published matrices).
fn hex_to_oklab(hex: &str) -> Oklab {
    let value = hex.trim_start_matches('#');
    let channel = |start: usize| -> f64 {
        value
            .get(start..start + 2)
            .and_then(|part| u8::from_str_radix(part, 16).ok())
            .map(|byte| srgb_to_linear(byte as f64 / 255.0))
            .unwrap_or(0.0)
    };
    let r = channel(0);
    let g = channel(2);
    let b = channel(4);

    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();

    Oklab {
        l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    }
}

/// OKLab back to an `rgb()` string a stylesheet can use.
fn oklab_to_rgb(colour: Oklab) -> String {
    let l = (colour.l + 0.3963377774 * colour.a + 0.2158037573 * colour.b).powf(3.0);
    let m = (colour.l - 0.1055613458 * colour.a - 0.0638541728 * colour.b).powf(3.0);
    let s = (colour.l - 0.0894841775 * colour.a - 1.291485548 * colour.b).powf(3.0);

    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;

    format!("rgb({}, {}, {})", to_byte(r), to_byte(g), to_byte(b))
}

/// Linear sRGB to the sRGB transfer function the display expects.
fn linear_to_srgb(channel: f64) -> f64 {
    let clamped = channel.clamp(0.0, 1.0);
    if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    }
}

/// The sRGB transfer function to linear light.
fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear channel to the 0..255 byte an `rgb()` string carries.
fn to_byte(linear: f64) -> u8 {
    (linear_to_srgb(linear) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// What the card draws and says about reading progress (R7, S7).
#[derive(Clone, PartialEq, Debug)]
pub struct ProgressView {
    /// The bar's fill, `0..1`, aligned to the percentage the card states.
    pub fraction: f64,
    /// The whole percentage the card states, `0..=100`; every card states one.
    pub percent: u8,
    /// The percentage in the catalogue's words (`41 %`, `36%`).
    pub marker: String,
    /// Where the mark sits along the bar, `0..1`; it equals `fraction`.
    pub marker_at: f64,
    /// The fill's colour, as an `rgb()` string (R38).
    pub color: String,
    /// The provenance in words, or `None` when nothing is recorded.
    pub provenance: Option<String>,
    /// Whether the document is finished — the percentage reached 100.
    pub complete: bool,
}

/// The percentage a card states for a document, always `0..=100` (S7).
///
/// Round from the stored progress fraction: `progress_fraction` computes `(page + 1) / total` and
/// clamps it to `1.0`. A position with no total of its own counts against the scanner's page count
/// when that count is known; with no denominator anywhere it says `0`, because a card never shows the
/// current page instead of a percentage. Nothing recorded is `0`.
pub fn progress_percent(entry: &LibraryEntry) -> u8 {
    if let Some(fraction) = progress_fraction(entry) {
        return percent_from_fraction(fraction);
    }
    let Some(progress) = entry.progress.as_ref() else {
        return 0;
    };
    let Some(pages) = entry.pages.filter(|pages| *pages > 0) else {
        return 0;
    };
    percent_from_fraction(((progress.page as f64 + 1.0) / pages as f64).min(1.0))
}

/// A fraction to the whole percentage between 0 and 100.
fn percent_from_fraction(fraction: f64) -> u8 {
    let value = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };
    (value * 100.0).round().clamp(0.0, 100.0) as u8
}

/// The card's progress: a percentage to state, a bar aligned to it, and the provenance in words.
///
/// Every card states a percentage: nothing recorded is `0 %`, the last page is `100 %`, and a
/// position with no total of its own counts against the scanner's page count when there is one, else
/// `0 %`. The bar's fill is the stated percentage over 100, so the text and the bar always agree.
pub fn describe_progress_view(entry: &LibraryEntry, t: &Translate) -> ProgressView {
    let percent = progress_percent(entry);
    let fraction = percent as f64 / 100.0;
    ProgressView {
        fraction,
        percent,
        marker: t.with("card.progressPercent", &[("percent", &percent.to_string())]),
        marker_at: fraction,
        color: progress_color(fraction),
        provenance: entry
            .progress
            .as_ref()
            .map(|progress| describe_provenance(progress, t)),
        complete: percent == 100,
    }
}

/// The provenance half of the sentence, derived from `source` and `confidence` separately.
///
/// An `"unknown"` confidence wins over the source, a manual entry wins over an automatic one, and a
/// close-time viewer says so instead of claiming to be exact.
pub fn describe_provenance(progress: &Progress, t: &Translate) -> String {
    if progress.confidence == "unknown" {
        return t.get("progress.unknown");
    }
    if progress.source == "manual" {
        return t.get("progress.manual");
    }

    let viewer = source_label(&progress.source, t);
    if progress.confidence == "close-time" {
        t.with("progress.closed", &[("viewer", &viewer)])
    } else {
        t.with("progress.by", &[("viewer", &viewer)])
    }
}

/// The message an empty library shows, or `None` once there is something to list.
pub fn describe_library_message(entries: &[LibraryEntry], t: &Translate) -> Option<String> {
    if entries.is_empty() {
        Some(t.get("library.emptyTitle"))
    } else {
        None
    }
}

/// What a listing screen shows, once the listing and the work behind it are both taken into account.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryView {
    Loading,
    Empty,
    Content,
}

/// Decides what a listing screen shows (L47).
///
/// Content wins over a loader; an empty listing is `loading` while a read is in flight and `empty` only
/// once nothing is in flight.
pub fn library_view(entries: &[LibraryEntry], in_flight: bool) -> LibraryView {
    if !entries.is_empty() {
        return LibraryView::Content;
    }
    if in_flight {
        LibraryView::Loading
    } else {
        LibraryView::Empty
    }
}

/// A provider's capability and availability, in words.
///
/// A missing provider names why rather than showing a disabled control with no explanation.
pub fn describe_provider(provider: &Provider, t: &Translate) -> String {
    let viewer = source_label(&provider.id, t);
    let capability = capability_label(&provider.capability, t);
    if provider.availability == "installed" {
        return t.with(
            "provider.installed",
            &[("viewer", &viewer), ("capability", &capability)],
        );
    }
    if provider.availability == "unsupported" {
        return t.with("provider.unsupported", &[("viewer", &viewer)]);
    }
    let reason = provider_reason(&provider.id, t);
    t.with(
        "provider.missing",
        &[
            ("viewer", &viewer),
            ("capability", &capability),
            ("reason", &reason),
        ],
    )
}

/// What to say about the provider registry.
///
/// `None` means the registry has not arrived yet, which is not the same as "there are none".
pub fn describe_provider_registry(providers: Option<&[Provider]>, t: &Translate) -> Option<String> {
    match providers {
        None => Some(t.get("provider.loading")),
        Some([]) => Some(t.get("provider.none")),
        Some(_) => None,
    }
}

/// What a scan did: how many PDFs it found, how many it counted, and where.
pub fn describe_scan_summary(report: &ScanReport, t: &Translate) -> String {
    if report.discovered.is_empty() {
        return t.with("scan.none", &[("root", &report.root)]);
    }
    t.with(
        "scan.summary",
        &[
            ("counted", &report.counted.len().to_string()),
            ("discovered", &report.discovered.len().to_string()),
            ("root", &report.root),
        ],
    )
}

/// What the title editor shows for one document (R31).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TitleEditor {
    pub value: String,
    pub yours: bool,
}

/// What the title editor shows: the title on screen, and whether the reader set it.
///
/// Blank is not a title, so restoring is offered only when there is a real reader's title to go back
/// from.
pub fn title_editor(entry: &LibraryEntry) -> TitleEditor {
    let yours = entry
        .user_title
        .as_deref()
        .is_some_and(|title| !title.trim().is_empty());
    TitleEditor {
        value: display_title(entry).to_string(),
        yours,
    }
}

/// What the author editor shows for one document: its chips, and whose they are.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AuthorEditor {
    pub chips: Vec<String>,
    pub yours: bool,
}

/// What the author editor shows: the reader's own list when they have one, otherwise the displayed list.
///
/// The list is never split into people: an embedded `"Sagan, Carl; Druyan, Ann"` is one chip. Chips are
/// trimmed, blank-free and unique case-insensitively.
pub fn author_editor(entry: &LibraryEntry) -> AuthorEditor {
    let reader = normalize_author_chips(&entry.reader_authors);
    if !reader.is_empty() {
        return AuthorEditor {
            chips: reader,
            yours: true,
        };
    }
    AuthorEditor {
        chips: normalize_author_chips(&entry.authors),
        yours: false,
    }
}

/// The result of adding one author chip.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AddAuthorChip {
    pub chips: Vec<String>,
    pub added: bool,
}

/// Adds one author to the editor's list of chips (R42/S2–S3, U30).
///
/// The name is trimmed; a blank is refused; a duplicate compared trimmed and case-insensitively is
/// refused so the existing chip keeps its spelling and place; a new name is appended at the end.
pub fn add_author_chip(chips: &[String], name: &str) -> AddAuthorChip {
    let trimmed = name.trim();
    if trimmed.is_empty() || chips.iter().any(|chip| same_author(chip, trimmed)) {
        return AddAuthorChip {
            chips: chips.to_vec(),
            added: false,
        };
    }
    let mut next = chips.to_vec();
    next.push(trimmed.to_string());
    AddAuthorChip {
        chips: next,
        added: true,
    }
}

/// Removes exactly the chip `name` identifies, keeping every other chip in its order (U30).
pub fn remove_author_chip(chips: &[String], name: &str) -> Vec<String> {
    chips
        .iter()
        .filter(|chip| !same_author(chip, name))
        .cloned()
        .collect()
}

/// The comparison both chip rules use: trimmed, then case-insensitive.
fn same_author(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

/// A stored author list as chips: trimmed, blank-free, unique case-insensitively in the given order.
fn normalize_author_chips(names: &[String]) -> Vec<String> {
    let mut chips: Vec<String> = Vec::new();
    for name in names {
        chips = add_author_chip(&chips, name).chips;
    }
    chips
}

/// The authors of one document as a sentence, or `None` when nobody is named (R42/S4).
///
/// One name is itself, two are joined by the catalogue's connector, and three or more take commas with
/// the connector before the last. Names are trimmed; blanks are not names.
pub fn describe_authors(names: &[String], t: &Translate) -> Option<String> {
    let stated: Vec<&str> = names
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    if stated.is_empty() {
        return None;
    }
    if stated.len() == 1 {
        return Some(stated[0].to_string());
    }
    let connector = t.get("library.authorsAnd");
    let last = stated[stated.len() - 1];
    let rest = stated[..stated.len() - 1].join(", ");
    Some(format!("{rest} {connector} {last}"))
}

/// The authors the editor offers, from the whole library (R40).
///
/// Both the displayed authors and the reader's own are offered, deduplicated by the trimmed value and
/// sorted with the reader's locale. Unlike [`filter_authors`], a reader's own author is useful even
/// before a card shows it.
pub fn library_authors(entries: &[LibraryEntry], locale: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for entry in entries {
        for candidate in entry.authors.iter().chain(entry.reader_authors.iter()) {
            let trimmed = candidate.trim();
            if !trimmed.is_empty() && !seen.iter().any(|known| known == trimmed) {
                seen.push(trimmed.to_string());
            }
        }
    }
    seen.sort_by(|left, right| locale_compare(left, right, locale));
    seen
}

/// The title a card shows (R31).
///
/// The core already resolved it; this helper exists so the card, filter and sort read that one value.
pub fn display_title(entry: &LibraryEntry) -> &str {
    &entry.title
}

/// The entry the document editor must show, from the listing the interface now holds (R32).
///
/// The opened entry is the fallback: a listing that no longer names the document cannot close an editor
/// the reader is using.
pub fn editor_entry<'a>(entries: &'a [LibraryEntry], opened: &'a LibraryEntry) -> &'a LibraryEntry {
    entries
        .iter()
        .find(|entry| entry.id == opened.id)
        .unwrap_or(opened)
}

/// The image source a card may display, or `None` when the placeholder must stand.
///
/// Only a non-empty string is an image, so a card cannot end up with `src=""` or `src="null"`.
pub fn cover_source(cover: Option<&str>) -> Option<&str> {
    cover.filter(|value| !value.is_empty())
}

/// What the cover editor holds for one document (R32).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CoverEditor {
    pub page: String,
    pub has_image: bool,
    pub source: CoverSource,
}

/// What the cover editor holds: the one-based page field, whether there is an image, and the source.
pub fn cover_editor(entry: &LibraryEntry) -> CoverEditor {
    let has_image = entry
        .cover_image
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty());
    let source = entry.cover_source.unwrap_or(if has_image {
        CoverSource::Image
    } else {
        CoverSource::Page
    });
    CoverEditor {
        page: cover_page_input(entry),
        has_image,
        source,
    }
}

/// The one-based page the cover editor shows for a document (R32).
///
/// The store keeps pages zero-based and `None` means the first page, so the field shows `1`.
pub fn cover_page_input(entry: &LibraryEntry) -> String {
    ((entry.cover_page.unwrap_or(0) as u64) + 1).to_string()
}

/// What the cover editor's page field means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverPageChoice {
    /// A valid choice; `None` is the default (first page).
    Page(Option<u32>),
    /// Anything that is not a positive whole number is refused rather than guessed at.
    Invalid,
}

/// The zero-based page to store for what the reader typed (R32).
///
/// Empty is the default and stores `None`; a positive whole number becomes zero-based; anything else is
/// refused.
pub fn cover_page_from_input(input: Option<&str>) -> CoverPageChoice {
    let trimmed = input.unwrap_or("").trim();
    if trimmed.is_empty() {
        return CoverPageChoice::Page(None);
    }
    if !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return CoverPageChoice::Invalid;
    }
    let Ok(one_based) = trimmed.parse::<u64>() else {
        return CoverPageChoice::Invalid;
    };
    if one_based < 1 {
        return CoverPageChoice::Invalid;
    }
    let zero_based = one_based - 1;
    if zero_based > u32::MAX as u64 {
        return CoverPageChoice::Invalid;
    }
    CoverPageChoice::Page(Some(zero_based as u32))
}

/// The text the cover page field should show for a stored page (R20).
///
/// One-based, canonical, and empty for the first page.
pub fn cover_page_text(page: Option<u32>) -> String {
    match page {
        None => String::new(),
        Some(page) => (page as u64 + 1).to_string(),
    }
}

/// Whether two page-field values mean the same cover (R20).
///
/// `"03"` is `"3"`, and an empty field is the first page — the same cover as `"1"`. An invalid draft is a
/// change unless it is textually identical to what was saved.
pub fn same_cover_page(draft: Option<&str>, saved: Option<&str>) -> bool {
    let left = cover_page_from_input(draft);
    let right = cover_page_from_input(saved);
    match (left, right) {
        (CoverPageChoice::Page(left), CoverPageChoice::Page(right)) => {
            left.unwrap_or(0) == right.unwrap_or(0)
        }
        _ => draft.unwrap_or("").trim() == saved.unwrap_or("").trim(),
    }
}

/// What a successful commit in the document editor changed (R31/R32).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditorCommit {
    Title,
    Cover,
}

/// Whether a successful commit asks the owner of the listing to re-read it (R32).
pub fn editor_refreshes_library(commit: EditorCommit) -> bool {
    matches!(commit, EditorCommit::Title | EditorCommit::Cover)
}

/// Whether a document matches a free-text query.
///
/// Case-insensitive over title, path and every displayed author. An empty or whitespace-only query
/// matches everything.
pub fn matches_query(entry: &LibraryEntry, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    display_title(entry).to_lowercase().contains(&needle)
        || entry.path.to_lowercase().contains(&needle)
        || entry
            .authors
            .iter()
            .any(|author| author.to_lowercase().contains(&needle))
}

/// The names the author field offers while the reader types (R16).
///
/// The caller's order is kept; a name already chosen or duplicated is not offered; a blank query offers
/// everything left.
pub fn author_choices(authors: &[String], query: &str, chosen: &[String]) -> Vec<String> {
    let needle = query.trim().to_lowercase();
    let taken: BTreeSet<&str> = chosen.iter().map(String::as_str).collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut choices = Vec::new();

    for author in authors {
        let name = author.trim();
        if name.is_empty() || taken.contains(name) || seen.contains(name) {
            continue;
        }
        if !needle.is_empty() && !name.to_lowercase().contains(&needle) {
            continue;
        }
        seen.insert(name.to_string());
        choices.push(name.to_string());
    }
    choices
}

/// The documents matching `query`, in the order they arrived.
pub fn filter_entries(entries: &[LibraryEntry], query: &str) -> Vec<LibraryEntry> {
    entries
        .iter()
        .filter(|entry| matches_query(entry, query))
        .cloned()
        .collect()
}

/// The authors the library's author selector offers (R39 / S2, R42/S7).
///
/// The list is the authors the cards show (`entry.authors`), every displayed author offered, trimmed,
/// unique and sorted with the reader's locale.
pub fn filter_authors(entries: &[LibraryEntry], locale: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for entry in entries {
        for candidate in &entry.authors {
            let trimmed = candidate.trim();
            if !trimmed.is_empty() && !seen.iter().any(|known| known == trimmed) {
                seen.push(trimmed.to_string());
            }
        }
    }
    seen.sort_by(|left, right| locale_compare(left, right, locale));
    seen
}

/// The selector's "all authors" choice (R39 / S1): the empty string.
pub const ALL_AUTHORS: &str = "";

/// The documents with `author` among their displayed authors, in the order they arrived (R39 / S3).
pub fn filter_by_author(entries: &[LibraryEntry], author: &str) -> Vec<LibraryEntry> {
    let chosen = author.trim();
    if chosen.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|entry| {
            entry
                .authors
                .iter()
                .any(|candidate| candidate.trim() == chosen)
        })
        .cloned()
        .collect()
}

/// What the selector shows and the listing filters by, from the choice the screen holds (R39 / S4).
///
/// A chosen author who left the library resolves to [`ALL_AUTHORS`] silently.
pub fn author_filter(authors: &[String], chosen: &str) -> String {
    let wanted = chosen.trim();
    if authors.iter().any(|author| author == wanted) {
        wanted.to_string()
    } else {
        ALL_AUTHORS.to_string()
    }
}

/// The sentence for a listing that was filtered into nothing, or `None` when nothing was filtered.
pub fn describe_no_matches(query: &str, author: &str, t: &Translate) -> Option<String> {
    let typed = query.trim();
    if !typed.is_empty() {
        return Some(t.with("library.noMatches", &[("query", typed)]));
    }
    let chosen = author.trim();
    if !chosen.is_empty() {
        return Some(t.with("library.noMatchesAuthor", &[("author", chosen)]));
    }
    None
}

/// The orders the screen offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Title,
    Pages,
    Progress,
}

impl SortKey {
    /// The key's own name, the literal the screen's selector carries.
    pub const fn as_str(self) -> &'static str {
        match self {
            SortKey::Title => "title",
            SortKey::Pages => "pages",
            SortKey::Progress => "progress",
        }
    }
}

/// Every sort key, in the order the screen lists them.
pub const SORT_KEYS: [SortKey; 3] = [SortKey::Title, SortKey::Pages, SortKey::Progress];

/// How far through a document the reader is, as pages read divided by the total, or `None` when that
/// cannot be known.
///
/// It counts pages read: page `11` is `12` pages read. A position beyond the stored total is clamped to
/// `1.0`, agreeing with the domain. `None` covers no recorded position, no total, and a total of zero.
pub fn progress_fraction(entry: &LibraryEntry) -> Option<f64> {
    let progress = entry.progress.as_ref()?;
    let total = progress.total?;
    if total == 0 {
        return None;
    }
    let fraction = (progress.page as f64 + 1.0) / total as f64;
    Some(fraction.min(1.0))
}

/// The listing in the requested order, as a new vector.
///
/// Title ascends with the reader's locale; pages ascends with unknown last; progress descends with
/// unknown last. Every order falls back to the title and then the row id, and the input is never
/// reordered.
pub fn sort_entries(entries: &[LibraryEntry], key: SortKey, locale: &str) -> Vec<LibraryEntry> {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|left, right| {
        let primary = match key {
            SortKey::Title => locale_compare(display_title(left), display_title(right), locale),
            SortKey::Pages => compare_optional_number(left.pages, right.pages),
            SortKey::Progress => match (progress_fraction(left), progress_fraction(right)) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left), Some(right)) => right.partial_cmp(&left).unwrap_or(Ordering::Equal),
            },
        };
        primary
            .then_with(|| locale_compare(display_title(left), display_title(right), locale))
            .then_with(|| left.id.cmp(&right.id))
    });
    sorted
}

/// Ascending numeric comparison with `None` sorting last, because unknown is not zero.
fn compare_optional_number(left: Option<u32>, right: Option<u32>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(left), Some(right)) => left.cmp(&right),
    }
}

/// Documents per page. Ten is the user's number (R10).
pub const PAGE_SIZE: usize = 10;

/// One page of a listing, with everything the controls need to state where the reader is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LibraryPage<T> {
    /// The documents on this page, in the order they arrived.
    pub items: Vec<T>,
    /// The page actually shown, 1-based and clamped into range.
    pub page: usize,
    /// How many pages the listing fills; never less than one.
    pub page_count: usize,
    /// How many documents the listing holds in total.
    pub total: usize,
}

/// Cuts a whole listing into pages of `page_size` (R10).
///
/// Called after filtering and sorting, the requested page is clamped into `1..page_count`; an empty
/// listing still reports one page.
pub fn paginate<T: Clone>(items: &[T], page: i64, page_size: usize) -> LibraryPage<T> {
    let total = items.len();
    let size = page_size.max(1);
    let page_count = total.div_ceil(size).max(1);
    let requested = page.max(1);
    let current = if requested > page_count as i64 {
        page_count
    } else {
        requested as usize
    };
    let start = (current - 1) * size;
    let slice = if start < total {
        let end = (start + size).min(total);
        items[start..end].to_vec()
    } else {
        Vec::new()
    };
    LibraryPage {
        items: slice,
        page: current,
        page_count,
        total,
    }
}

/// One slot of a paginator: a page number, or the gap that stands for the pages left out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageSlot {
    Page(usize),
    Gap,
}

/// The pages a paginator shows: the first, the last, and a window around the current one.
///
/// Small listings up to seven pages are listed whole; a gap is emitted only when more than one page is
/// missing.
pub fn page_window(page: i64, page_count: i64, span: i64) -> Vec<PageSlot> {
    let total = page_count.max(1) as usize;
    let requested = page.max(1);
    let current = if requested > total as i64 {
        total
    } else {
        requested as usize
    };
    let reach = span.max(0) as usize;

    if total <= 7 {
        return (1..=total).map(PageSlot::Page).collect();
    }

    let mut shown: BTreeSet<usize> = BTreeSet::new();
    shown.insert(1);
    shown.insert(total);
    let start = current.saturating_sub(reach).max(1);
    let end = current.saturating_add(reach).min(total);
    for candidate in start..=end {
        shown.insert(candidate);
    }

    let mut slots = Vec::new();
    let mut previous: Option<usize> = None;
    for number in shown {
        if let Some(previous) = previous {
            if number > previous + 1 {
                slots.push(PageSlot::Gap);
            }
        }
        slots.push(PageSlot::Page(number));
        previous = Some(number);
    }
    slots
}

/// The three summary categories on Inicio.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HomeCategory {
    InProgress,
    Finished,
    Stale,
}

/// Every category, in the order Inicio shows them.
pub const HOME_CATEGORIES: [HomeCategory; 3] = [
    HomeCategory::InProgress,
    HomeCategory::Finished,
    HomeCategory::Stale,
];

impl HomeCategory {
    /// The category's own name, the word the hash and the catalogue key carry.
    pub const fn as_str(self) -> &'static str {
        match self {
            HomeCategory::InProgress => "inProgress",
            HomeCategory::Finished => "finished",
            HomeCategory::Stale => "stale",
        }
    }

    /// Whether a string names a home category.
    pub fn parse(value: &str) -> Option<HomeCategory> {
        HOME_CATEGORIES
            .iter()
            .copied()
            .find(|category| category.as_str() == value)
    }
}

/// How old a reading record must be to count as "not opened for a long time", in days.
pub const STALE_AFTER_DAYS: u32 = 30;

/// The same threshold in Unix seconds, the unit `Progress.read_at` is stored in.
pub const STALE_AFTER_SECONDS: i64 = (STALE_AFTER_DAYS as i64) * 24 * 60 * 60;

/// How often an open screen re-reads the clock, in milliseconds.
///
/// One minute: the threshold is measured in days, so the recomputation is imperceptible and the lag is
/// bounded to a minute. The timer itself is a platform service and lives with the shell.
pub const CATEGORY_REFRESH_MS: u64 = 60_000;

/// The current time as Unix seconds — the unit `Progress.read_at` and the category rule share.
pub fn current_unix_seconds() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    }
}

/// How often the running application re-reads the library listing, in milliseconds.
///
/// Fifteen seconds: four small local reads a minute, with a lag shorter than reading a page. The timer
/// itself is a platform service and lives with the shell.
pub const LIBRARY_REFRESH_MS: u64 = 15_000;

/// The event that asks whoever owns the listing to re-read it (R31).
///
/// The dispatch itself belongs to the shell; the literal lives here so both halves agree on it.
pub const LIBRARY_CHANGED_EVENT: &str = "mirk:library-changed";

/// The documents in one home category (R4 / B3).
///
/// `now` is passed in so every carousel on one render is measured against the same instant.
///
/// - `inProgress`: a position is recorded, its total is known, and it is not at the end.
/// - `finished`: a position is recorded and it is at the end.
/// - `stale`: a position is recorded and the observed reading time is at least `staleAfterSeconds` old.
///   A record whose reading time is unknown is not stale.
///
/// The order is most recently read first, then by displayed name and row id.
pub fn category_entries(
    entries: &[LibraryEntry],
    category: HomeCategory,
    now: i64,
) -> Vec<LibraryEntry> {
    category_entries_with_stale_after(entries, category, now, STALE_AFTER_SECONDS)
}

/// [`category_entries`] with an explicit stale threshold, for callers that measure a different age.
pub fn category_entries_with_stale_after(
    entries: &[LibraryEntry],
    category: HomeCategory,
    now: i64,
    stale_after_seconds: i64,
) -> Vec<LibraryEntry> {
    let mut selected: Vec<LibraryEntry> = entries
        .iter()
        .filter(|entry| match category {
            HomeCategory::InProgress => {
                progress_fraction(entry).is_some_and(|fraction| fraction < 1.0)
            }
            HomeCategory::Finished => progress_fraction(entry) == Some(1.0),
            HomeCategory::Stale => entry
                .progress
                .as_ref()
                .and_then(|progress| progress.read_at)
                .is_some_and(|read_at| now.saturating_sub(read_at) >= stale_after_seconds),
        })
        .cloned()
        .collect();
    selected.sort_by(by_most_recently_read);
    selected
}

/// Most recently read first, then by lowercased displayed name, then spelling, then row id (R29).
///
/// A missing timestamp sorts to the far end rather than to 1970; the name comparison is deliberately
/// not locale-aware so the order is a function of the data alone.
fn by_most_recently_read(left: &LibraryEntry, right: &LibraryEntry) -> Ordering {
    let left_at = left.progress.as_ref().and_then(|progress| progress.read_at);
    let right_at = right
        .progress
        .as_ref()
        .and_then(|progress| progress.read_at);
    match (left_at, right_at) {
        (Some(left_at), Some(right_at)) => {
            if left_at != right_at {
                return right_at.cmp(&left_at);
            }
        }
        (Some(_), None) => return Ordering::Less,
        (None, Some(_)) => return Ordering::Greater,
        (None, None) => {}
    }

    let left_title = display_title(left);
    let right_title = display_title(right);
    let left_key = left_title.to_lowercase();
    let right_key = right_title.to_lowercase();
    if left_key != right_key {
        return left_key.cmp(&right_key);
    }
    if left_title != right_title {
        return left_title.cmp(right_title);
    }
    left.id.cmp(&right.id)
}

/// What Inicio's "Seguir leyendo" hero shows for its one in-progress document (S7).
#[derive(Clone, PartialEq, Debug)]
pub struct HomeHero {
    /// The document the hero continues.
    pub entry: LibraryEntry,
    /// Its progress as a percentage, in the catalogue's words (`41 %`).
    pub percent: String,
    /// Its total pages in the catalogue's words (`624 págs.`), or `None` when unknown.
    pub pages: Option<String>,
    /// The bar's fill, `0..1`, aligned to `percent`.
    pub fraction: f64,
}

/// The work Inicio's hero offers, or `None` when nothing is in progress (S7).
///
/// It is the most recently read document of the `En curso` category, so the hero and the section
/// below it are chosen by one rule measured against the same instant. A finished, unread, or
/// fraction-less document is never put forward as something to continue.
pub fn home_hero(entries: &[LibraryEntry], now: i64, t: &Translate) -> Option<HomeHero> {
    let entry = category_entries(entries, HomeCategory::InProgress, now)
        .into_iter()
        .next()?;
    let view = describe_progress_view(&entry, t);
    let pages = entry
        .pages
        .map(|count| t.with("library.pages", &[("count", &count.to_string())]));
    Some(HomeHero {
        entry,
        percent: view.marker,
        pages,
        fraction: view.fraction,
    })
}

/// Whole days between the reading a source observed and `now`, or `None` when no source recorded it.
///
/// A reading time in the future counts as today rather than as a negative age.
pub fn days_since_read(entry: &LibraryEntry, now: i64) -> Option<u32> {
    let read_at = entry.progress.as_ref()?.read_at?;
    Some((now.saturating_sub(read_at).max(0) / 86_400) as u32)
}

/// The words beside a stale document: `hace 41 días`, `41 days ago` (S7).
pub fn describe_stale_when(entry: &LibraryEntry, now: i64, t: &Translate) -> Option<String> {
    let days = days_since_read(entry, now)?;
    let key = if days == 1 {
        "home.stale.dayAgo"
    } else {
        "home.stale.daysAgo"
    };
    Some(t.with(key, &[("days", &days.to_string())]))
}

/// The counts under the Biblioteca heading: documents, in progress and finished (S7).
///
pub fn library_lede(entries: &[LibraryEntry], now: i64, t: &Translate) -> String {
    let in_progress = category_entries(entries, HomeCategory::InProgress, now).len();
    let finished = category_entries(entries, HomeCategory::Finished, now).len();
    t.with(
        "library.lede",
        &[
            ("documents", &entries.len().to_string()),
            ("inProgress", &in_progress.to_string()),
            ("finished", &finished.to_string()),
        ],
    )
}

/// The range of documents a page shows and the listing's total (`1–9 de 26`), or `None` when empty.
pub fn describe_page_range<T>(
    page: &LibraryPage<T>,
    page_size: usize,
    t: &Translate,
) -> Option<String> {
    if page.items.is_empty() {
        return None;
    }
    let size = page_size.max(1);
    let from = (page.page.saturating_sub(1)) * size + 1;
    let to = from + page.items.len() - 1;
    Some(t.with(
        "library.pageRange",
        &[
            ("from", &from.to_string()),
            ("to", &to.to_string()),
            ("total", &page.total.to_string()),
        ],
    ))
}

/// A human name for a source or provider id, falling back to the id when none is catalogued.
fn source_label(source: &str, t: &Translate) -> String {
    let key = format!("source.{source}");
    let label = t.get(&key);
    if label == key {
        source.to_string()
    } else {
        label
    }
}

/// A human description of a capability id, falling back to the id itself.
fn capability_label(capability: &str, t: &Translate) -> String {
    let key = format!("capability.{capability}");
    let label = t.get(&key);
    if label == key {
        capability.to_string()
    } else {
        label
    }
}

/// Why a provider is missing, from the catalogue, or a generic reason.
fn provider_reason(id: &str, t: &Translate) -> String {
    let key = format!("provider.reason.{id}");
    let reason = t.get(&key);
    if reason == key {
        t.get("provider.reason.unknown")
    } else {
        reason
    }
}
