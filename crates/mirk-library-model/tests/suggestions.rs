use mirk_i18n::{catalog, Locale, Translate};
use mirk_library_model::library::{paginate, PAGE_SIZE};
use mirk_library_model::suggestions::*;

fn english() -> Translate {
    Locale::En.translate()
}

fn spanish() -> Translate {
    Locale::Es.translate()
}

fn suggestion(overrides: impl FnOnce(&mut Suggestion)) -> Suggestion {
    let mut value = Suggestion {
        id: 1,
        path: "~/Documentos/Cosmos - Carl Sagan.pdf".to_string(),
        seen_count: 3,
        first_seen_at: 1776000000,
        history_at: None,
    };
    overrides(&mut value);
    value
}

#[test]
fn says_it_is_still_checking_before_the_answer_arrives() {
    assert_eq!(
        describe_suggestions(None, &english(), DetectorBelief::Installed),
        Some(english().get("suggestion.loading"))
    );
}

#[test]
fn says_the_queue_is_empty_only_once_the_answer_says_so() {
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Installed),
        Some(english().get("suggestion.none"))
    );
    assert_ne!(
        describe_suggestions(Some(&[]), &spanish(), DetectorBelief::Installed),
        Some(english().get("suggestion.none"))
    );
}

#[test]
fn renders_the_list_rather_than_a_message_when_there_is_something_to_decide() {
    let list = [suggestion(|_| {})];
    assert_eq!(
        describe_suggestions(Some(&list), &english(), DetectorBelief::Installed),
        None
    );
    assert_eq!(
        describe_suggestions(Some(&list), &spanish(), DetectorBelief::Installed),
        None
    );
}

#[test]
fn names_the_machine_only_when_the_platform_does_not_implement_the_detector() {
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Unsupported),
        Some(english().get("suggestion.noDetector"))
    );
    assert_ne!(
        describe_suggestions(Some(&[]), &spanish(), DetectorBelief::Unsupported),
        Some(english().get("suggestion.noDetector"))
    );
}

#[test]
fn still_shows_the_items_it_has_whatever_the_capability_says() {
    let list = [suggestion(|_| {})];
    assert_eq!(
        describe_suggestions(Some(&list), &english(), DetectorBelief::Unsupported),
        None
    );
}

#[test]
fn a_temporary_failure_is_not_the_permanent_claim() {
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Unavailable),
        Some(english().get("suggestion.none"))
    );
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Unknown),
        Some(english().get("suggestion.none"))
    );
}

#[test]
fn recovers_a_failed_probe_is_retried_and_never_sticks() {
    let mut belief = detector_after_failure(detector_belief(None));
    assert_eq!(belief, DetectorBelief::Unknown);
    assert!(!detector_settled(belief));
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), belief),
        Some(english().get("suggestion.none"))
    );

    belief = detector_belief(Some("installed"));
    assert_eq!(belief, DetectorBelief::Installed);
    assert!(detector_settled(belief));
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), belief),
        Some(english().get("suggestion.none"))
    );

    assert!(!detector_settled(DetectorBelief::Unavailable));
    assert!(detector_settled(DetectorBelief::Unsupported));
    assert_eq!(
        detector_belief(Some("something-new")),
        DetectorBelief::Unknown
    );
    assert_eq!(
        detector_after_failure(DetectorBelief::Unsupported),
        DetectorBelief::Unsupported
    );
}

#[test]
fn takes_the_decided_item_out_and_leaves_the_rest_in_the_backends_order() {
    let list = [
        suggestion(|s| s.id = 1),
        suggestion(|s| s.id = 2),
        suggestion(|s| s.id = 3),
    ];
    let ids: Vec<i64> = without_suggestion(&list, 2)
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, [1, 3]);
}

#[test]
fn leaves_a_list_that_does_not_hold_the_id_untouched() {
    let list = [suggestion(|s| s.id = 1)];
    assert_eq!(without_suggestion(&list, 99), list);
}

#[test]
fn reads_a_recorded_decision_as_the_decision_and_never_as_anything_else() {
    assert_eq!(
        suggestion_outcome(Ok(()), 4),
        SuggestionOutcome::Decided { id: 4 }
    );
}

#[test]
fn carries_the_failures_own_message_instead_of_pretending_the_decision_was_recorded() {
    assert_eq!(
        suggestion_outcome(Err("the file is gone".to_string()), 4),
        SuggestionOutcome::Failed {
            id: 4,
            message: "the file is gone".to_string(),
        }
    );
}

#[test]
fn the_sections_words_exist_in_both_catalogues() {
    let keys = [
        "suggestion.heading",
        "suggestion.loading",
        "suggestion.openFolder",
        "suggestion.none",
        "suggestion.noDetector",
        "suggestion.acceptLabel",
        "suggestion.discardLabel",
        "suggestion.error",
    ];
    for key in keys {
        assert!(
            catalog::en(key).is_some_and(|value| !value.trim().is_empty()),
            "{key}"
        );
        assert!(
            catalog::es(key).is_some_and(|value| !value.trim().is_empty()),
            "{key}"
        );
    }
}

#[test]
fn shows_the_page_that_came_back_as_the_suggestion_cover() {
    let src = "data:image/png;base64,AAA".to_string();
    assert_eq!(
        suggestion_cover(Ok(Some(src.clone()))),
        SuggestionCover::Shown { src }
    );
}

#[test]
fn keeps_the_placeholder_when_there_was_no_suggestion_cover() {
    assert_eq!(suggestion_cover(Ok(None)), SuggestionCover::None);
}

#[test]
fn keeps_the_placeholder_when_the_cover_call_failed() {
    assert_eq!(
        suggestion_cover(Err("no pdfium".to_string())),
        SuggestionCover::None
    );
}

#[test]
fn does_not_read_an_empty_string_as_a_cover() {
    assert_eq!(
        suggestion_cover(Ok(Some(String::new()))),
        SuggestionCover::None
    );
}

#[test]
fn uses_the_files_own_name_without_the_extension_as_the_suggestion_heading() {
    assert_eq!(
        suggestion_title("/elsewhere/Cosmos - Carl Sagan.pdf"),
        "Cosmos - Carl Sagan"
    );
    assert_eq!(suggestion_title("~/Documentos/Otro.PDF"), "Otro");
}

#[test]
fn keeps_the_whole_path_when_there_is_no_file_name_in_it() {
    assert_eq!(suggestion_title("/solo/carpeta/"), "/solo/carpeta/");
}

#[test]
fn never_invents_a_title_out_of_a_path_that_has_none_to_give() {
    assert_eq!(suggestion_title("/x/.pdf"), "/x/.pdf");
}

#[test]
fn fold_for_search_folds_case_and_accents_into_one_form() {
    assert_eq!(fold_for_search("Anónimo"), "anonimo");
    assert_eq!(fold_for_search("FÍSICA"), "fisica");
    assert_eq!(fold_for_search("Cosmos"), fold_for_search("COSMOS"));
}

#[test]
fn suggestion_search_finds_a_title_whatever_the_case_and_the_accents() {
    let anonimo = suggestion(|s| {
        s.id = 2;
        s.path = "/library/Física/Anónimo.pdf".to_string();
    });
    let cosmos = suggestion(|s| {
        s.id = 1;
        s.path = "~/Documentos/Cosmos - Carl Sagan.pdf".to_string();
    });
    assert!(suggestion_matches(&anonimo, "anonimo"));
    assert!(suggestion_matches(&anonimo, "ANÓNIMO"));
    assert!(suggestion_matches(&cosmos, "cosmos"));
}

#[test]
fn suggestion_search_finds_a_document_by_its_path_when_the_title_does_not_hold_the_query() {
    let contact = suggestion(|s| {
        s.id = 3;
        s.path = "~/Descargas/contact.pdf".to_string();
    });
    let anonimo = suggestion(|s| {
        s.id = 2;
        s.path = "/library/Física/Anónimo.pdf".to_string();
    });
    assert!(suggestion_matches(&contact, "descargas"));
    assert!(!suggestion_matches(&contact, "fisica"));
    assert!(suggestion_matches(&anonimo, "fisica"));
}

#[test]
fn suggestion_search_matches_everything_when_the_box_is_emptied() {
    let contact = suggestion(|s| {
        s.id = 3;
        s.path = "~/Descargas/contact.pdf".to_string();
    });
    assert!(suggestion_matches(&contact, ""));
    assert!(suggestion_matches(&contact, "   "));
}

#[test]
fn suggestion_filter_keeps_the_queues_own_order_for_the_cards_it_keeps() {
    let cosmos = suggestion(|s| {
        s.id = 1;
        s.path = "~/Documentos/Cosmos - Carl Sagan.pdf".to_string();
    });
    let anonimo = suggestion(|s| {
        s.id = 2;
        s.path = "/library/Física/Anónimo.pdf".to_string();
    });
    let contact = suggestion(|s| {
        s.id = 3;
        s.path = "~/Descargas/contact.pdf".to_string();
    });
    let queue = [cosmos, anonimo, contact];
    let ids = |query| -> Vec<i64> {
        filter_suggestions(&queue, query)
            .into_iter()
            .map(|item| item.id)
            .collect()
    };
    assert_eq!(ids("o"), [1, 2, 3]);
    assert_eq!(ids("anonimo"), [2]);
    assert!(filter_suggestions(&queue, "nothing-here").is_empty());
}

#[test]
fn suggestion_sort_offers_the_default_first_then_its_inverse_then_by_title() {
    let sorts: Vec<&str> = SUGGESTION_SORTS.iter().map(|sort| sort.as_str()).collect();
    assert_eq!(sorts, ["recent", "oldest", "title"]);
}

#[test]
fn suggestion_sort_puts_the_most_recently_opened_first_by_default() {
    let older = suggestion(|s| {
        s.id = 1;
        s.path = "/b.pdf".to_string();
        s.history_at = Some(1_700_000_000);
    });
    let newer = suggestion(|s| {
        s.id = 2;
        s.path = "/a.pdf".to_string();
        s.history_at = Some(1_760_000_000);
    });
    let undated = suggestion(|s| {
        s.id = 3;
        s.path = "/c.pdf".to_string();
        s.history_at = None;
    });
    let ids: Vec<i64> = sort_suggestions(&[older, undated, newer], SuggestionSort::Recent, "en")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, [2, 1, 3]);
}

#[test]
fn suggestion_sort_reverses_the_dates_for_oldest_and_leaves_undated_ones_last() {
    let older = suggestion(|s| {
        s.id = 1;
        s.path = "/b.pdf".to_string();
        s.history_at = Some(1_700_000_000);
    });
    let newer = suggestion(|s| {
        s.id = 2;
        s.path = "/a.pdf".to_string();
        s.history_at = Some(1_760_000_000);
    });
    let undated = suggestion(|s| {
        s.id = 3;
        s.path = "/c.pdf".to_string();
        s.history_at = None;
    });
    let ids: Vec<i64> = sort_suggestions(&[older, undated, newer], SuggestionSort::Oldest, "en")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, [1, 2, 3]);
}

#[test]
fn suggestion_sort_treats_an_absent_date_as_no_date_at_all() {
    let missing = Suggestion {
        id: 4,
        path: "/d.pdf".to_string(),
        seen_count: 1,
        first_seen_at: 1,
        history_at: None,
    };
    let newer = suggestion(|s| {
        s.id = 2;
        s.path = "/a.pdf".to_string();
        s.history_at = Some(1_760_000_000);
    });
    let ids: Vec<i64> = sort_suggestions(&[missing, newer], SuggestionSort::Recent, "en")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, [2, 4]);
}

#[test]
fn suggestion_sort_orders_by_the_preset_title_in_the_readers_language() {
    let acero = suggestion(|s| {
        s.id = 1;
        s.path = "/z.pdf".to_string();
    });
    let anonimo = suggestion(|s| {
        s.id = 2;
        s.path = "/Anónimo.pdf".to_string();
    });
    let borges = suggestion(|s| {
        s.id = 3;
        s.path = "/Borges.pdf".to_string();
    });
    let ids: Vec<i64> = sort_suggestions(&[borges, acero, anonimo], SuggestionSort::Title, "es")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, [2, 3, 1]);
}

#[test]
fn suggestion_sort_breaks_every_tie_on_the_path_so_two_runs_over_one_queue_agree() {
    let first = suggestion(|s| {
        s.id = 7;
        s.path = "/same-date-b.pdf".to_string();
        s.history_at = Some(1_700_000_000);
    });
    let second = suggestion(|s| {
        s.id = 8;
        s.path = "/same-date-a.pdf".to_string();
        s.history_at = Some(1_700_000_000);
    });
    let one: Vec<i64> = sort_suggestions(
        &[first.clone(), second.clone()],
        SuggestionSort::Recent,
        "en",
    )
    .into_iter()
    .map(|item| item.id)
    .collect();
    let two: Vec<i64> = sort_suggestions(&[second, first], SuggestionSort::Recent, "en")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(one, [8, 7]);
    assert_eq!(two, one);
}

#[test]
fn suggestion_sort_never_reorders_the_queue_it_was_given() {
    let older = suggestion(|s| {
        s.id = 1;
        s.path = "/b.pdf".to_string();
        s.history_at = Some(1_700_000_000);
    });
    let newer = suggestion(|s| {
        s.id = 2;
        s.path = "/a.pdf".to_string();
        s.history_at = Some(1_760_000_000);
    });
    let undated = suggestion(|s| {
        s.id = 3;
        s.path = "/c.pdf".to_string();
        s.history_at = None;
    });
    let queue = vec![older, undated, newer];
    let _ = sort_suggestions(&queue, SuggestionSort::Title, "en");
    let ids: Vec<i64> = queue.into_iter().map(|item| item.id).collect();
    assert_eq!(ids, [1, 3, 2]);
}

#[test]
fn paging_the_queue_cuts_the_ordered_queue_into_the_pages_biblioteca_would_cut() {
    let queue: Vec<Suggestion> = (0..11)
        .map(|index| {
            suggestion(|s| {
                s.id = index + 1;
                s.path = format!("/doc-{}.pdf", index + 1);
                s.history_at = Some(index);
            })
        })
        .collect();
    let size = PAGE_SIZE;
    let ordered = sort_suggestions(&queue, SuggestionSort::Recent, "en");
    let second = paginate(&ordered, 2, size);
    assert_eq!(size, 10);
    assert_eq!(second.page_count, 2);
    let ids: Vec<i64> = second.items.into_iter().map(|item| item.id).collect();
    assert_eq!(ids, [1]);
}

#[test]
fn no_suggestion_matches_names_the_query() {
    assert_eq!(
        describe_no_suggestion_matches("borges", &english()),
        Some(english().with("suggestions.noMatches", &[("query", "borges")]))
    );
    assert_ne!(
        describe_no_suggestion_matches("borges", &spanish()),
        describe_no_suggestion_matches("borges", &english())
    );
}

#[test]
fn no_suggestion_matches_trims_it_and_says_nothing_when_there_was_nothing_to_search_for() {
    assert_eq!(
        describe_no_suggestion_matches("  borges  ", &english()),
        Some(english().with("suggestions.noMatches", &[("query", "borges")]))
    );
    assert_eq!(describe_no_suggestion_matches("", &english()), None);
    assert_eq!(describe_no_suggestion_matches("   ", &english()), None);
}

#[test]
fn history_failure_says_nothing_when_the_read_worked() {
    assert_eq!(
        describe_history_failure(None, DetectorBelief::Installed, &english()),
        None
    );
}

#[test]
fn history_failure_carries_the_failures_own_message_otherwise() {
    assert_eq!(
        describe_history_failure(
            Some("permission denied"),
            DetectorBelief::Installed,
            &english()
        ),
        Some(english().with(
            "suggestions.historyError",
            &[("message", "permission denied")]
        ))
    );
    assert_ne!(
        describe_history_failure(
            Some("permission denied"),
            DetectorBelief::Installed,
            &spanish()
        ),
        describe_history_failure(
            Some("permission denied"),
            DetectorBelief::Installed,
            &english()
        )
    );
}

#[test]
fn history_failure_leaves_the_platforms_own_sentence_alone_when_there_is_no_detector() {
    assert_eq!(
        describe_history_failure(
            Some("not supported"),
            DetectorBelief::Unsupported,
            &english()
        ),
        None
    );
    assert_eq!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Unsupported),
        Some(english().get("suggestion.noDetector"))
    );
    assert_ne!(
        describe_suggestions(Some(&[]), &english(), DetectorBelief::Unsupported),
        Some(english().get("suggestion.none"))
    );
}

#[test]
fn history_failure_still_speaks_when_the_queue_is_empty_but_the_machine_has_a_detector() {
    assert!(describe_history_failure(
        Some("permission denied"),
        DetectorBelief::Installed,
        &english()
    )
    .is_some());
    assert!(describe_history_failure(
        Some("permission denied"),
        DetectorBelief::Unknown,
        &english()
    )
    .is_some());
}
