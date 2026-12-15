//! The suggestion queue, as the interface sees it (L56 in `odd/tasks/pdf-progress-tracker.md`).
//!
//! # The rule this module exists to enforce
//!
//! Nothing enters the library because the application saw a document open. The queue records what was
//! observed; only the reader's own decision turns a suggestion into a library document. That is why
//! nothing here adds anything, and why the screen offers exactly the two explicit decisions and no
//! third way in.
//!
//! # Three states, never two
//!
//! `None` is "the answer has not arrived", an empty list is "there is genuinely nothing waiting", and
//! a list with items is a queue to decide. A screen that says "nothing to decide" before the answer
//! arrives is claiming something it does not know.

use std::cmp::Ordering;

use mirk_i18n::Translate;

use crate::text::locale_compare;

/// A document the application observed open that the reader has not decided about.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Suggestion {
    pub id: i64,
    /// The path as the backend displays it, with the home directory abbreviated.
    pub path: String,
    /// How many times it has been observed open since the reader last acted.
    pub seen_count: u32,
    /// Unix seconds of the first observation, which is what the backend orders by.
    pub first_seen_at: i64,
    /// Unix seconds of the date the desktop's history recorded for this document.
    ///
    /// `None` and absent are one fact — "no date was recorded" — and never "long ago"; the order puts
    /// an undated suggestion after every dated one.
    pub history_at: Option<i64>,
}

/// What a finished preview request means for a card (L60).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SuggestionCover {
    Shown { src: String },
    None,
}

/// What the queue believes about this machine's ability to report open documents (L61, L63).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DetectorBelief {
    Unknown,
    Installed,
    Unsupported,
    Unavailable,
}

/// Reads the command's answer; anything unrecognised is `unknown`, never a claim (L63).
pub fn detector_belief(answer: Option<&str>) -> DetectorBelief {
    match answer {
        Some("installed") => DetectorBelief::Installed,
        Some("unsupported") => DetectorBelief::Unsupported,
        Some("unavailable") => DetectorBelief::Unavailable,
        _ => DetectorBelief::Unknown,
    }
}

/// Only a definitive answer ends the asking: `unknown` and `unavailable` are worth another try (L63).
pub fn detector_settled(belief: DetectorBelief) -> bool {
    matches!(
        belief,
        DetectorBelief::Installed | DetectorBelief::Unsupported
    )
}

/// A failed ask never downgrades a definitive answer, and never upgrades a failure into one (L63).
pub fn detector_after_failure(previous: DetectorBelief) -> DetectorBelief {
    if detector_settled(previous) {
        previous
    } else {
        DetectorBelief::Unknown
    }
}

/// Reads the answer to the only question the cover asks: what is this document's first page?
///
/// A rejected call and a fulfilled `None` are one outcome: the placeholder stands, and an empty string
/// is never an image source.
pub fn suggestion_cover(settled: Result<Option<String>, String>) -> SuggestionCover {
    match settled {
        Ok(Some(src)) if !src.is_empty() => SuggestionCover::Shown { src },
        _ => SuggestionCover::None,
    }
}

/// What a decision did, or why it did not.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SuggestionOutcome {
    Decided { id: i64 },
    Failed { id: i64, message: String },
}

/// The document's own file name, for a card's heading.
///
/// Deliberately not presented as the document's title: a suggestion is a file mirk saw open, not a
/// document it read. A path with no usable file name stays whole rather than becoming an empty heading.
pub fn suggestion_title(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let without_extension = match name.len().checked_sub(4) {
        Some(index) => match name.get(index..) {
            Some(tail) if tail.eq_ignore_ascii_case(".pdf") => &name[..index],
            _ => name,
        },
        None => name,
    };
    if without_extension.is_empty() {
        path.to_string()
    } else {
        without_extension.to_string()
    }
}

/// The section's own state: the sentence to show, or `None` when there is a list to render instead.
///
/// The three inputs are three different facts: `None` is still checking, an empty list is genuinely
/// empty, and items always win over the detector's context.
pub fn describe_suggestions(
    suggestions: Option<&[Suggestion]>,
    t: &Translate,
    detector: DetectorBelief,
) -> Option<String> {
    let suggestions = match suggestions {
        None => return Some(t.get("suggestion.loading")),
        Some(list) => list,
    };
    if suggestions.is_empty() && detector == DetectorBelief::Unsupported {
        return Some(t.get("suggestion.noDetector"));
    }
    if suggestions.is_empty() {
        return Some(t.get("suggestion.none"));
    }
    None
}

/// What the command answered, as a value rather than as control flow.
///
/// A rejection is never dressed up as a recorded decision.
pub fn suggestion_outcome(settled: Result<(), String>, id: i64) -> SuggestionOutcome {
    match settled {
        Ok(()) => SuggestionOutcome::Decided { id },
        Err(message) => SuggestionOutcome::Failed { id, message },
    }
}

/// The list without the decided item, keeping the order the remaining items arrived in.
pub fn without_suggestion(suggestions: &[Suggestion], id: i64) -> Vec<Suggestion> {
    suggestions
        .iter()
        .filter(|suggestion| suggestion.id != id)
        .cloned()
        .collect()
}

/// The orders the suggestions screen offers (S3 of `odd/tasks/suggestions-screen.md`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SuggestionSort {
    Recent,
    Oldest,
    Title,
}

impl SuggestionSort {
    /// The order's own name, the literal the selector carries.
    pub const fn as_str(self) -> &'static str {
        match self {
            SuggestionSort::Recent => "recent",
            SuggestionSort::Oldest => "oldest",
            SuggestionSort::Title => "title",
        }
    }
}

/// Every order the selector offers, the default first.
pub const SUGGESTION_SORTS: [SuggestionSort; 3] = [
    SuggestionSort::Recent,
    SuggestionSort::Oldest,
    SuggestionSort::Title,
];

/// The form two strings are compared in: case folded, then stripped of its accents.
///
/// The search goes one step beyond Biblioteca's own: a suggestion's title comes from a file name, and
/// `Anónimo.pdf` has to answer to `anonimo`. It never invents letters for display — nothing is ever
/// displayed folded.
pub fn fold_for_search(value: &str) -> String {
    crate::text::fold_for_search(value)
}

fn folded(value: &str) -> String {
    crate::text::fold_for_search(value)
}

/// Whether a suggestion answers `query`: its preset title first, and the path when the title does not.
///
/// Both are compared folded; an empty or whitespace-only query matches everything.
pub fn suggestion_matches(suggestion: &Suggestion, query: &str) -> bool {
    let needle = folded(query.trim());
    if needle.is_empty() {
        return true;
    }
    folded(&suggestion_title(&suggestion.path)).contains(&needle)
        || folded(&suggestion.path).contains(&needle)
}

/// The suggestions matching `query`, in the order they arrived.
pub fn filter_suggestions(suggestions: &[Suggestion], query: &str) -> Vec<Suggestion> {
    suggestions
        .iter()
        .filter(|suggestion| suggestion_matches(suggestion, query))
        .cloned()
        .collect()
}

/// The queue in `sort` order, as a new vector (S3, S4).
///
/// The default is the history's own date, newest first. An undated suggestion goes after every dated
/// one in both directions. Every order breaks ties on the path and then row id, and the input array is
/// never reordered in place.
pub fn sort_suggestions(
    suggestions: &[Suggestion],
    sort: SuggestionSort,
    locale: &str,
) -> Vec<Suggestion> {
    let by_path = |left: &Suggestion, right: &Suggestion| -> Ordering {
        locale_compare(&left.path, &right.path, locale).then_with(|| left.id.cmp(&right.id))
    };

    let by_history = |left: &Suggestion, right: &Suggestion| -> Ordering {
        match (left.history_at, right.history_at) {
            (None, None) => Ordering::Equal,
            // The absence of a date is the one fact that does not flip with the direction.
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(left), Some(right)) => {
                if sort == SuggestionSort::Oldest {
                    left.cmp(&right)
                } else {
                    right.cmp(&left)
                }
            }
        }
    };

    let by_key = |left: &Suggestion, right: &Suggestion| -> Ordering {
        if sort == SuggestionSort::Title {
            locale_compare(
                &suggestion_title(&left.path),
                &suggestion_title(&right.path),
                locale,
            )
        } else {
            by_history(left, right)
        }
    };

    let mut sorted = suggestions.to_vec();
    sorted.sort_by(|left, right| by_key(left, right).then_with(|| by_path(left, right)));
    sorted
}

/// The sentence for a search that emptied the grid, or `None` when no search was made (S3).
///
/// It names the query trimmed; a blank query is `None` and never a sentence.
pub fn describe_no_suggestion_matches(query: &str, t: &Translate) -> Option<String> {
    let needle = query.trim();
    if needle.is_empty() {
        None
    } else {
        Some(t.with("suggestions.noMatches", &[("query", needle)]))
    }
}

/// The sentence for a desktop history that could not be read, or `None` when there is nothing to add.
///
/// No failure and an unsupported detector both stay silent: the platform's own sentence already explains
/// the absence of a detector.
pub fn describe_history_failure(
    history_error: Option<&str>,
    detector: DetectorBelief,
    t: &Translate,
) -> Option<String> {
    let history_error = history_error?;
    if detector == DetectorBelief::Unsupported {
        return None;
    }
    Some(t.with("suggestions.historyError", &[("message", history_error)]))
}
