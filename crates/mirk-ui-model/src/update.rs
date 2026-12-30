//! The state of the update check (S7 of `odd/tasks/ci-and-release.md`).
//!
//! The reader asked for the check to be **discreet**: the app asks GitHub for the release manifest when
//! it opens, and nothing happens on screen unless there is something to say. That makes the state machine
//! the whole of the feature's visible behaviour, so it lives here as data and pure functions instead of
//! inside the view that draws it.
//!
//! The one thing this module does NOT model is the network. Checking, downloading and relaunching are the
//! platform services' job; everything between an answer and a label is here.

use mirk_i18n::{Translate, UNKNOWN_ERROR_CODE};

/// A newer version the manifest offers.
///
/// `notes` is the release body as GitHub returns it, and it is optional because a release may
/// legitimately have no description. The screen shows the version always and the notes when there are
/// any — it never invents a summary.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UpdateOffer {
    pub version: String,
    pub notes: Option<String>,
}

/// What the check has to say, in the six shapes the screen draws.
///
/// `Installing` is a state and not a flag on `Available` because the two answer different questions: one
/// says a newer version exists, the other says it is being fetched. A reader who sees "0.2.0 is available"
/// after pressing install would think the press did nothing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UpdateState {
    Idle,
    Checking,
    Current,
    Available {
        offer: UpdateOffer,
    },
    Installing {
        offer: UpdateOffer,
        percent: Option<u32>,
    },
    Failed {
        /// The failure in the backend's own words: the log's, never the sentence's — the screen renders
        /// `reason_code` through the catalogue instead.
        reason: String,
        /// The catalogue code for the cause, when the channel could name one.
        ///
        /// Optional because it is allowed to be absent: an unmapped or missing code says
        /// `error.unknown`, which is what this state does today — the updater plugin serializes every
        /// failure as a string, and reading that string would be the text parsing S2 forbids.
        reason_code: Option<String>,
    },
}

/// The state after an answer: an offer, or the version already running.
pub fn checked(found: Option<UpdateOffer>) -> UpdateState {
    match found {
        None => UpdateState::Current,
        Some(offer) => UpdateState::Available { offer },
    }
}

/// The state after a check that could not answer.
///
/// The reason is kept, not swallowed: "no update" and "could not ask" are different facts, and reporting
/// the second as the first is how a copy that never updates stays quiet about it. An absent or empty
/// reason is reported as `unknown` rather than stringified — `"[object Object]"` names nothing.
pub fn failed(reason: Option<&str>) -> UpdateState {
    let reason = match reason {
        Some(text) if !text.is_empty() => text,
        _ => "unknown",
    };
    UpdateState::Failed {
        reason: reason.to_string(),
        reason_code: Some(UNKNOWN_ERROR_CODE.to_string()),
    }
}

/// The state while the offered version is being fetched and installed.
pub fn installing(offer: UpdateOffer, percent: Option<u32>) -> UpdateState {
    UpdateState::Installing { offer, percent }
}

/// Whether a newer version exists and nobody has claimed it yet.
///
/// This is what lights the discreet mark in Ajustes. An install in progress is NOT waiting — the reader
/// has already acted — and neither is a failed check, which offered no version at all.
pub fn is_update_waiting(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Available { .. })
}

/// The downloaded share of the announced total, as a whole percent.
///
/// Downloads report chunks and a manifest need not announce a total, so both "55%" and "unknown" are
/// legitimate answers here. `None` means the total is unknown — a 0% would read as "nothing has arrived"
/// forever. The result is clamped, because a server that lies about its length must not produce 104% or
/// a negative share, and rounded DOWN, so the number never claims bytes that have not arrived.
pub fn percent_of(downloaded: f64, total: Option<f64>) -> Option<u32> {
    let total = total?;
    if !total.is_finite() || total <= 0.0 || !downloaded.is_finite() {
        return None;
    }
    let share = (downloaded / total * 100.0).floor();
    Some(share.clamp(0.0, 100.0) as u32)
}

/// The one line the screen shows for a state.
pub fn update_line(state: &UpdateState, t: &Translate) -> String {
    match state {
        UpdateState::Idle => t.get("settings.update.idle"),
        UpdateState::Checking => t.get("settings.update.checking"),
        UpdateState::Current => t.get("settings.update.current"),
        UpdateState::Available { offer } => {
            t.with("settings.update.available", &[("version", &offer.version)])
        }
        UpdateState::Installing {
            percent: Some(percent),
            ..
        } => t.with(
            "settings.update.installing",
            &[("percent", &percent.to_string())],
        ),
        UpdateState::Installing { percent: None, .. } => t.get("settings.update.installingUnknown"),
        UpdateState::Failed { reason_code, .. } => {
            // The envelope keeps its shape and only `{reason}` changes its source: the code's sentence,
            // never the raw failure the channel handed over.
            let reason = t.error_sentence(reason_code.as_deref());
            t.with("settings.update.failed", &[("reason", &reason)])
        }
    }
}

/// The top-bar chip while a newer version is offered, installing, or no update is available.
///
/// The chip speaks the same two facts as Ajustes, in the shortest words that fit a top row: the
/// version it would install, then the download's own percent. Without an offer it names the installed
/// version as neutral, non-interactive text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UpdateChip {
    /// The words the chip shows.
    pub label: String,
    /// Whether pressing it starts the install; an install in progress and the installed version only
    /// report status.
    pub installable: bool,
    /// Whether the chip draws the download glyph; the installed-version chip is text only.
    pub show_icon: bool,
    /// The accessible name, which for the installed version names the version as installed.
    pub accessible_label: String,
}

/// The top-bar chip for this state, showing the installed version when no update is offered.
pub fn update_chip(state: &UpdateState, version: &str, t: &Translate) -> Option<UpdateChip> {
    match state {
        UpdateState::Available { offer } => {
            let label = t.with("update.chip.available", &[("version", &offer.version)]);
            Some(UpdateChip {
                accessible_label: label.clone(),
                label,
                installable: true,
                show_icon: true,
            })
        }
        UpdateState::Installing {
            percent: Some(percent),
            ..
        } => {
            let label = t.with(
                "update.chip.installing",
                &[("percent", &percent.to_string())],
            );
            Some(UpdateChip {
                accessible_label: label.clone(),
                label,
                installable: false,
                show_icon: true,
            })
        }
        UpdateState::Installing { percent: None, .. } => {
            let label = t.get("update.chip.installingUnknown");
            Some(UpdateChip {
                accessible_label: label.clone(),
                label,
                installable: false,
                show_icon: true,
            })
        }
        UpdateState::Idle
        | UpdateState::Checking
        | UpdateState::Current
        | UpdateState::Failed { .. } => {
            let label = format!("v{version}");
            Some(UpdateChip {
                accessible_label: t.with("update.chip.installed", &[("version", &label)]),
                label,
                installable: false,
                show_icon: false,
            })
        }
    }
}

/// What the one control under the line does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateActionKind {
    Check,
    Install,
}

/// The one control under the line: what it does and the words it shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UpdateAction {
    pub kind: UpdateActionKind,
    pub label: String,
}

/// The one control under the line, or `None` while a check or an install is already running.
pub fn update_action(state: &UpdateState, t: &Translate) -> Option<UpdateAction> {
    match state {
        UpdateState::Checking | UpdateState::Installing { .. } => None,
        UpdateState::Available { .. } => Some(UpdateAction {
            kind: UpdateActionKind::Install,
            label: t.get("settings.update.install"),
        }),
        UpdateState::Idle | UpdateState::Current | UpdateState::Failed { .. } => {
            Some(UpdateAction {
                kind: UpdateActionKind::Check,
                label: t.get("settings.update.check"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirk_i18n::Locale;

    fn english() -> Translate {
        Locale::En.translate()
    }

    fn spanish() -> Translate {
        Locale::Es.translate()
    }

    fn offer() -> UpdateOffer {
        UpdateOffer {
            version: "0.2.0".to_string(),
            notes: Some("Faster covers.".to_string()),
        }
    }

    /// Every state the screen can be in, so a message or an action cannot be forgotten for one of them.
    fn states() -> Vec<UpdateState> {
        vec![
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Current,
            UpdateState::Available { offer: offer() },
            UpdateState::Installing {
                offer: offer(),
                percent: Some(42),
            },
            UpdateState::Installing {
                offer: offer(),
                percent: None,
            },
            UpdateState::Failed {
                reason: "the endpoint answered 404".to_string(),
                reason_code: None,
            },
        ]
    }

    #[test]
    fn counts_as_waiting_only_while_a_newer_version_sits_unclaimed() {
        assert!(is_update_waiting(&UpdateState::Available {
            offer: offer()
        }));
        assert!(!is_update_waiting(&UpdateState::Installing {
            offer: offer(),
            percent: Some(10),
        }));
        assert!(!is_update_waiting(&UpdateState::Current));
        assert!(!is_update_waiting(&UpdateState::Idle));
        assert!(!is_update_waiting(&UpdateState::Checking));
        // A failed check is NOT waiting: nothing was offered, and claiming otherwise would ask the reader
        // to act on a version that was never named.
        assert!(!is_update_waiting(&UpdateState::Failed {
            reason: "offline".to_string(),
            reason_code: None,
        }));
    }

    #[test]
    fn turns_the_checks_answer_into_an_offer_or_a_current_version() {
        assert_eq!(checked(None), UpdateState::Current);
        assert_eq!(
            checked(Some(offer())),
            UpdateState::Available { offer: offer() }
        );
    }

    #[test]
    fn keeps_the_reason_a_check_failed_whatever_it_was_thrown_as() {
        assert_eq!(
            failed(Some("the endpoint answered 404")),
            UpdateState::Failed {
                reason: "the endpoint answered 404".to_string(),
                reason_code: Some("unknown".to_string()),
            }
        );
        assert_eq!(
            failed(Some("offline")),
            UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: Some("unknown".to_string()),
            }
        );
        // Anything else is named as unknown rather than stringified into "[object Object]".
        assert_eq!(
            failed(None),
            UpdateState::Failed {
                reason: "unknown".to_string(),
                reason_code: Some("unknown".to_string()),
            }
        );
        assert_eq!(
            failed(Some("")),
            UpdateState::Failed {
                reason: "unknown".to_string(),
                reason_code: Some("unknown".to_string()),
            }
        );
    }

    #[test]
    fn labels_a_failed_check_with_no_cause_because_the_channel_exposes_none() {
        assert_eq!(
            failed(Some("could not fetch a valid release JSON from the remote")),
            UpdateState::Failed {
                reason: "could not fetch a valid release JSON from the remote".to_string(),
                reason_code: Some("unknown".to_string()),
            }
        );
    }

    #[test]
    fn gives_the_install_its_own_state_carrying_the_percentage_when_it_is_known() {
        assert_eq!(
            installing(offer(), Some(42)),
            UpdateState::Installing {
                offer: offer(),
                percent: Some(42),
            }
        );
        assert_eq!(
            installing(offer(), None),
            UpdateState::Installing {
                offer: offer(),
                percent: None,
            }
        );
    }

    #[test]
    fn the_percentage_is_a_whole_share_of_the_announced_total() {
        assert_eq!(percent_of(0.0, Some(1000.0)), Some(0));
        assert_eq!(percent_of(500.0, Some(1000.0)), Some(50));
        assert_eq!(percent_of(1000.0, Some(1000.0)), Some(100));
        // Rounding down never claims a share that has not arrived; 999/1000 is 99%, not "done".
        assert_eq!(percent_of(999.0, Some(1000.0)), Some(99));
        assert_eq!(percent_of(1.0, Some(3.0)), Some(33));
    }

    #[test]
    fn the_percentage_is_unknown_when_the_total_is_unknown_or_zero() {
        assert_eq!(percent_of(500.0, None), None);
        assert_eq!(percent_of(500.0, Some(0.0)), None);
    }

    #[test]
    fn the_percentage_stays_inside_0_and_100() {
        assert_eq!(percent_of(1200.0, Some(1000.0)), Some(100));
        assert_eq!(percent_of(-10.0, Some(1000.0)), Some(0));
    }

    #[test]
    fn says_one_line_per_state_with_the_version_and_the_reason_inside_it() {
        let en = english();
        assert_eq!(
            update_line(&UpdateState::Idle, &en),
            en.get("settings.update.idle")
        );
        assert_eq!(
            update_line(&UpdateState::Checking, &en),
            en.get("settings.update.checking")
        );
        assert_eq!(
            update_line(&UpdateState::Current, &en),
            en.get("settings.update.current")
        );
        assert_eq!(
            update_line(&UpdateState::Available { offer: offer() }, &en),
            en.with("settings.update.available", &[("version", "0.2.0")])
        );
        assert_eq!(
            update_line(
                &UpdateState::Installing {
                    offer: offer(),
                    percent: Some(42),
                },
                &en
            ),
            en.with("settings.update.installing", &[("percent", "42")])
        );
        assert_eq!(
            update_line(
                &UpdateState::Installing {
                    offer: offer(),
                    percent: None,
                },
                &en
            ),
            en.get("settings.update.installingUnknown")
        );
        assert_eq!(
            update_line(
                &UpdateState::Failed {
                    reason: "offline".to_string(),
                    reason_code: None,
                },
                &en
            ),
            en.with(
                "settings.update.failed",
                &[("reason", &en.get("error.unknown"))]
            )
        );
        // The raw text is the log's, never the sentence's. S1: the interface declines to show it.
        assert!(!update_line(
            &UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: None,
            },
            &en
        )
        .contains("offline"));
    }

    #[test]
    fn names_the_version_and_the_failure_in_spanish_too_instead_of_leaking_the_key() {
        let es = spanish();
        let available = update_line(&UpdateState::Available { offer: offer() }, &es);
        let failure = update_line(
            &UpdateState::Failed {
                reason: "sin conexión".to_string(),
                reason_code: None,
            },
            &es,
        );

        assert!(available.contains("0.2.0"));
        assert!(failure.contains(&es.get("error.unknown")));
        assert!(!failure.contains("sin conexión"));
        for line in [available, failure] {
            assert!(!line.starts_with("settings."), "{line}");
        }
    }

    #[test]
    fn translates_a_failure_that_does_carry_a_code_and_degrades_one_that_does_not() {
        let en = english();
        assert_eq!(
            update_line(
                &UpdateState::Failed {
                    reason: "raw".to_string(),
                    reason_code: Some("update-refused".to_string()),
                },
                &en
            ),
            en.with(
                "settings.update.failed",
                &[("reason", &en.get("error.update-refused"))]
            )
        );
        assert_eq!(
            update_line(
                &UpdateState::Failed {
                    reason: "raw".to_string(),
                    reason_code: Some("update-invented".to_string()),
                },
                &en
            ),
            en.with(
                "settings.update.failed",
                &[("reason", &en.get("error.unknown"))]
            )
        );
        assert!(!update_line(
            &UpdateState::Failed {
                reason: "raw".to_string(),
                reason_code: None,
            },
            &en
        )
        .contains("raw"));
    }

    #[test]
    fn has_words_for_every_state_in_both_languages() {
        for state in states() {
            for t in [english(), spanish()] {
                let line = update_line(&state, &t);
                assert!(!line.starts_with("settings."), "{line}");
            }
        }
    }

    #[test]
    fn starts_no_action_while_a_check_or_an_install_is_running() {
        assert_eq!(update_action(&UpdateState::Checking, &english()), None);
        assert_eq!(
            update_action(
                &UpdateState::Installing {
                    offer: offer(),
                    percent: Some(5),
                },
                &english()
            ),
            None
        );
    }

    #[test]
    fn asks_for_a_check_from_rest_and_from_a_previous_answer() {
        let en = english();
        for state in [
            UpdateState::Idle,
            UpdateState::Current,
            UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: None,
            },
        ] {
            assert_eq!(
                update_action(&state, &en),
                Some(UpdateAction {
                    kind: UpdateActionKind::Check,
                    label: en.get("settings.update.check"),
                })
            );
        }
    }

    #[test]
    fn offers_to_install_the_version_it_named() {
        let en = english();
        assert_eq!(
            update_action(&UpdateState::Available { offer: offer() }, &en),
            Some(UpdateAction {
                kind: UpdateActionKind::Install,
                label: en.get("settings.update.install"),
            })
        );
    }

    #[test]
    fn the_top_bar_chip_names_the_offer_then_the_installs_progress() {
        let en = english();
        let es = spanish();
        let available = update_chip(
            &UpdateState::Available { offer: offer() },
            "0.8.1",
            &en,
        )
        .unwrap();
        assert_eq!(
            available.label,
            en.with("update.chip.available", &[("version", "0.2.0")])
        );
        assert!(available.label.contains("0.2.0"));
        assert!(available.installable);
        assert!(available.show_icon);
        assert_eq!(available.accessible_label, available.label);

        let installing = update_chip(
            &UpdateState::Installing {
                offer: offer(),
                percent: Some(42),
            },
            "0.8.1",
            &en,
        )
        .unwrap();
        assert_eq!(
            installing.label,
            en.with("update.chip.installing", &[("percent", "42")])
        );
        assert!(!installing.installable);
        assert!(installing.show_icon);
        assert_eq!(installing.accessible_label, installing.label);

        let unknown = update_chip(
            &UpdateState::Installing {
                offer: offer(),
                percent: None,
            },
            "0.8.1",
            &es,
        )
        .unwrap();
        assert_eq!(unknown.label, es.get("update.chip.installingUnknown"));
        assert!(unknown.show_icon);
        assert_eq!(unknown.accessible_label, unknown.label);
        let spanish_available =
            update_chip(&UpdateState::Available { offer: offer() }, "0.8.1", &es).unwrap();
        assert!(spanish_available.label.contains("0.2.0"));
        assert!(!spanish_available.label.starts_with("update."));
        assert!(spanish_available.show_icon);
    }

    #[test]
    fn the_top_bar_chip_shows_the_installed_version_when_no_update_is_offered() {
        let en = english();
        let es = spanish();
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Current,
            UpdateState::Failed {
                reason: "offline".to_string(),
                reason_code: None,
            },
        ] {
            for (t, visible, accessible) in [
                (&en, "v0.8.1", "Installed version v0.8.1"),
                (&es, "v0.8.1", "Versión instalada v0.8.1"),
            ] {
                let chip = update_chip(&state, "0.8.1", t).expect("a chip for every state");
                assert_eq!(chip.label, visible);
                assert_eq!(chip.accessible_label, accessible);
                assert!(!chip.installable);
                assert!(!chip.show_icon);
            }
        }
    }
}
