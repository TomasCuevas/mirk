use mirk_i18n::{catalog, Locale, Translate, LOCALES, UNKNOWN_ERROR_CODE};
use mirk_library_model::library::*;

fn english() -> Translate {
    Locale::En.translate()
}

fn spanish() -> Translate {
    Locale::Es.translate()
}

fn progress(overrides: impl FnOnce(&mut Progress)) -> Progress {
    let mut value = Progress {
        page: 0,
        total: None,
        source: "native".to_string(),
        confidence: "exact".to_string(),
        recorded_at: None,
        read_at: None,
    };
    overrides(&mut value);
    value
}

fn entry(overrides: impl FnOnce(&mut LibraryEntry)) -> LibraryEntry {
    let mut value = LibraryEntry {
        id: 1,
        path: "/library/document.pdf".to_string(),
        title: "document".to_string(),
        user_title: None,
        authors: Vec::new(),
        reader_authors: Vec::new(),
        pages: None,
        progress: None,
        cover_page: None,
        cover_image: None,
        cover_source: None,
    };
    overrides(&mut value);
    value
}

fn close(left: f64, right: f64) {
    assert!(
        (left - right).abs() < 1e-9,
        "{left} is not close to {right}"
    );
}

#[test]
fn draws_the_fraction_it_read_and_puts_the_number_at_that_position() {
    let mut p = progress(|p| {
        p.page = 11;
        p.total = Some(80);
        p.source = "evince-gvfs".to_string();
    });
    p.confidence = "exact".to_string();
    let view = describe_progress_view(&entry(|entry| entry.progress = Some(p)), &english());

    close(view.fraction, 12.0 / 80.0);
    close(view.marker_at, 12.0 / 80.0);
    assert_eq!(view.marker, "15%");
}

#[test]
fn shows_0_percent_for_a_document_nobody_has_read_and_states_nothing_in_words() {
    let view = describe_progress_view(&entry(|entry| entry.progress = None), &english());

    assert_eq!(view.fraction, 0.0);
    assert_eq!(view.marker_at, 0.0);
    assert_eq!(view.marker, "0%");
    assert_eq!(view.provenance, None);
}

#[test]
fn states_a_percentage_for_every_card_and_never_a_page_number() {
    // No recorded position: 0 %.
    let unread = describe_progress_view(
        &entry(|entry| {
            entry.pages = Some(174);
        }),
        &english(),
    );
    assert_eq!(unread.percent, 0);
    assert_eq!(unread.marker, "0%");
    assert_eq!(unread.fraction, 0.0);
    assert!(!unread.marker.contains('p'));

    // A page-only position counts against the scanner's page count when it is known.
    let page_only = describe_progress_view(
        &entry(|entry| {
            entry.pages = Some(624);
            entry.progress = Some(progress(|p| {
                p.page = 255;
                p.total = None;
                p.source = "evince-gvfs".to_string();
            }));
        }),
        &spanish(),
    );
    assert_eq!(page_only.percent, 41);
    assert_eq!(page_only.marker, "41 %");
    assert!((page_only.fraction - 0.41).abs() < 1e-9);
    assert_eq!(
        page_only.provenance.as_deref(),
        Some("registrado por Evince")
    );

    // No denominator anywhere still states a percentage, never the current page.
    let denominator_unknown = describe_progress_view(
        &entry(|entry| {
            entry.pages = None;
            entry.progress = Some(progress(|p| {
                p.page = 62;
                p.total = None;
                p.source = "evince-gvfs".to_string();
            }));
        }),
        &spanish(),
    );
    assert_eq!(denominator_unknown.percent, 0);
    assert_eq!(denominator_unknown.marker, "0 %");
    assert!(!denominator_unknown.marker.contains("63"));
    assert!(!denominator_unknown.marker.contains("pág"));

    // The last page: 100 %.
    let finished = describe_progress_view(
        &entry(|entry| {
            entry.pages = Some(80);
            entry.progress = Some(with_progress(79, Some(80)));
        }),
        &english(),
    );
    assert_eq!(finished.percent, 100);
    assert_eq!(finished.marker, "100%");
    assert_eq!(finished.fraction, 1.0);
    assert!(finished.complete);
}

#[test]
fn rounds_the_percentage_from_the_stored_fraction() {
    let rounded = |page, total| {
        let value = entry(|entry| {
            entry.progress = Some(with_progress(page, Some(total)));
        });
        describe_progress_view(&value, &english())
    };
    assert_eq!(rounded(0, 3).percent, 33);
    assert_eq!(rounded(1, 3).percent, 67);
    assert_eq!(rounded(11, 80).percent, 15);
    assert_eq!(rounded(255, 624).percent, 41);
    assert_eq!(rounded(0, 200).percent, 1);
    assert_eq!(rounded(200, 80).percent, 100);
}

#[test]
fn percent_is_bounded_between_zero_and_a_hundred() {
    assert_eq!(progress_percent(&entry(|entry| entry.progress = None)), 0);
    let beyond = entry(|entry| {
        entry.progress = Some(with_progress(200, Some(80)));
    });
    assert_eq!(progress_percent(&beyond), 100);
}

#[test]
fn uses_one_implementation_of_the_fraction_so_card_and_sort_cannot_disagree() {
    let malformed = entry(|entry| {
        entry.progress = Some(progress(|p| {
            p.page = 90;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
        }))
    });

    assert_eq!(
        describe_progress_view(&malformed, &english()).fraction,
        progress_fraction(&malformed).unwrap_or_default()
    );
    assert_eq!(
        describe_progress_view(&malformed, &english()).marker,
        "100%"
    );
}

fn hue([r, g, b]: [i64; 3]) -> f64 {
    let red = r as f64 / 255.0;
    let green = g as f64 / 255.0;
    let blue = b as f64 / 255.0;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    if delta == 0.0 {
        return 0.0;
    }
    let sector = if max == red {
        ((green - blue) / delta) % 6.0
    } else if max == green {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    };
    (sector * 60.0 + 360.0) % 360.0
}

fn channels(colour: &str) -> [i64; 3] {
    let body = colour
        .strip_prefix("rgb(")
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or_else(|| panic!("an rgb() triple, got {colour}"));
    let parts: Vec<i64> = body
        .split(", ")
        .map(|part| {
            part.parse::<i64>()
                .unwrap_or_else(|_| panic!("a channel, got {part}"))
        })
        .collect();
    assert_eq!(parts.len(), 3, "an rgb() triple, got {colour}");
    [parts[0], parts[1], parts[2]]
}

#[test]
fn keeps_the_four_colours_the_user_named_as_the_ramps_landmarks() {
    assert_eq!(progress_color(0.0), "rgb(255, 90, 82)");
    assert_eq!(progress_color(0.28), "rgb(255, 138, 61)");
    assert_eq!(progress_color(0.5), "rgb(240, 180, 41)");
    assert_eq!(progress_color(0.7), "rgb(110, 231, 160)");
    assert_eq!(progress_color(1.0), "rgb(47, 191, 113)");
}

#[test]
fn reaches_green_at_70_percent_which_is_the_threshold_the_user_set() {
    let at_seventy = channels(&progress_color(0.7));
    assert_eq!(at_seventy, [110, 231, 160]);

    let above = channels(&progress_color(0.76));
    assert!(above[1] > above[0] + 40);
    assert!(above[1] > above[2] + 40);
}

#[test]
fn stays_green_from_70_percent_to_the_end_instead_of_flattening() {
    let mut previous = channels(&progress_color(0.7))[1];
    for step in 71..=100 {
        let [r, g, b] = channels(&progress_color(step as f64 / 100.0));
        assert!(g > r, "green dominates at {step}%");
        assert!(g > b, "green dominates at {step}%");
        assert!(g < previous, "the fill keeps darkening at {step}%");
        previous = g;
    }
}

#[test]
fn moves_the_colour_in_small_steps_instead_of_switching_between_states() {
    let mut previous = channels(&progress_color(0.0));
    let mut largest = 0;
    for step in 1..=100 {
        let current = channels(&progress_color(step as f64 / 100.0));
        for channel in 0..3 {
            largest = largest.max((current[channel] - previous[channel]).abs());
        }
        previous = current;
    }
    assert!(largest < 15, "largest step was {largest}");
}

#[test]
fn never_travels_backwards_the_hue_rotates_one_way_from_red_to_green() {
    let mut hues = Vec::new();
    for step in 0..=100 {
        hues.push(hue(channels(&progress_color(step as f64 / 100.0))));
    }
    for index in 1..hues.len() {
        assert!(
            hues[index] >= hues[index - 1] - 1.0,
            "hue at {index}% was {} after {}",
            hues[index],
            hues[index - 1]
        );
    }
    assert!(hues[0] < 10.0);
    assert!(*hues.last().unwrap_or(&0.0) > 110.0);
}

#[test]
fn reads_against_the_dark_track_at_every_point() {
    let relative = |r: i64, g: i64, b: i64| -> f64 {
        let lin = |channel: i64| -> f64 {
            let value = channel as f64 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    };
    let track = relative(34, 35, 37);

    for step in 0..=100 {
        let [r, g, b] = channels(&progress_color(step as f64 / 100.0));
        let fill = relative(r, g, b);
        let contrast = (fill.max(track) + 0.05) / (fill.min(track) + 0.05);
        assert!(contrast >= 3.0, "contrast at {step}% was {contrast}");
    }
}

#[test]
fn clamps_a_fraction_it_cannot_trust_and_takes_the_floor_for_one_it_cannot_read() {
    assert_eq!(progress_color(1.4), progress_color(1.0));
    assert_eq!(progress_color(-0.2), progress_color(0.0));
    assert_eq!(progress_color(f64::NAN), progress_color(0.0));
}

#[test]
fn colours_the_fill_from_the_same_fraction_the_width_comes_from() {
    let half = entry(|entry| {
        entry.progress = Some(progress(|p| {
            p.page = 49;
            p.total = Some(100);
        }))
    });
    let view = describe_progress_view(&half, &english());

    assert_eq!(view.fraction, 0.5);
    assert_eq!(view.color, progress_color(view.fraction));
}

#[test]
fn gives_a_document_with_no_record_the_floor_colour_which_draws_nothing() {
    let view = describe_progress_view(&entry(|entry| entry.progress = None), &english());

    assert_eq!(view.color, progress_color(0.0));
    assert_eq!(view.fraction, 0.0);
}

#[test]
fn renders_every_provenance_combination_differently() {
    let rendered = [
        describe_provenance(&progress(|p| p.source = "native".to_string()), &english()),
        describe_provenance(
            &progress(|p| {
                p.source = "manual".to_string();
                p.confidence = "manual".to_string();
            }),
            &english(),
        ),
        describe_provenance(
            &progress(|p| p.source = "evince-gvfs".to_string()),
            &english(),
        ),
        describe_provenance(
            &progress(|p| {
                p.source = "evince-gvfs".to_string();
                p.confidence = "close-time".to_string();
            }),
            &english(),
        ),
        describe_provenance(
            &progress(|p| {
                p.source = "evince-gvfs".to_string();
                p.confidence = "unknown".to_string();
            }),
            &english(),
        ),
    ];
    let mut distinct = rendered.to_vec();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), rendered.len());
}

#[test]
fn names_the_known_sources_and_falls_back_to_the_raw_id_for_unknown_ones() {
    assert!(
        describe_provenance(&progress(|p| p.source = "native".to_string()), &english())
            .contains("Mirk")
    );
    assert!(describe_provenance(
        &progress(|p| {
            p.source = "manual".to_string();
            p.confidence = "manual".to_string();
        }),
        &english()
    )
    .contains("you"));
    assert!(describe_provenance(
        &progress(|p| p.source = "evince-gvfs".to_string()),
        &english()
    )
    .contains("Evince"));
    assert!(describe_provenance(
        &progress(|p| p.source = "zathura-history".to_string()),
        &english()
    )
    .contains("zathura-history"));
}

#[test]
fn says_the_library_is_empty_rather_than_rendering_nothing() {
    assert_eq!(
        describe_library_message(&[], &english()),
        Some("No documents yet".to_string())
    );
}

#[test]
fn has_no_message_once_the_library_holds_something() {
    assert_eq!(describe_library_message(&[entry(|_| {})], &english()), None);
}

#[test]
fn shows_the_loader_not_the_empty_state_while_a_reload_is_in_flight() {
    assert_eq!(library_view(&[], true), LibraryView::Loading);
}

#[test]
fn shows_the_empty_state_only_once_nothing_is_in_flight() {
    assert_eq!(library_view(&[], false), LibraryView::Empty);
}

#[test]
fn never_covers_content_with_a_loader_even_while_something_is_in_flight() {
    let entries = [entry(|_| {})];
    assert_eq!(library_view(&entries, true), LibraryView::Content);
    assert_eq!(library_view(&entries, false), LibraryView::Content);
}

#[test]
fn names_the_missing_capability_and_the_reason() {
    let sentence = describe_provider(
        &Provider {
            id: "evince-gvfs".to_string(),
            capability: "live".to_string(),
            availability: "missing".to_string(),
        },
        &english(),
    );
    assert!(sentence.contains("Evince"));
    assert!(sentence.contains("missing"));
    assert!(sentence.contains("gio"));
}

#[test]
fn describes_an_installed_provider_with_its_capability() {
    let sentence = describe_provider(
        &Provider {
            id: "evince-gvfs".to_string(),
            capability: "live".to_string(),
            availability: "installed".to_string(),
        },
        &english(),
    );
    assert!(sentence.contains("Evince"));
    assert!(sentence.contains("live"));
}

#[test]
fn says_clearly_when_the_platform_has_no_providers_at_all() {
    assert_eq!(
        describe_provider_registry(None, &english()),
        Some("Checking which progress providers are available…".to_string())
    );
    assert_eq!(
        describe_provider_registry(Some(&[]), &english()),
        Some("No progress providers are available on this platform.".to_string())
    );
}

#[test]
fn reports_what_scanning_happened_including_partial_failures() {
    let sentence = describe_scan_summary(
        &ScanReport {
            root: "/library".to_string(),
            discovered: vec!["/library/a.pdf".to_string(), "/library/b.pdf".to_string()],
            counted: vec![CountedDocument {
                path: "/library/a.pdf".to_string(),
                pages: 12,
                title: None,
                author: None,
            }],
            skipped: Vec::new(),
            failures: vec![ScanFailure {
                path: "/library/b.pdf".to_string(),
                reason: "cannot parse the PDF".to_string(),
                reason_code: None,
            }],
        },
        &english(),
    );
    assert!(sentence.contains("Counted 1 of 2"), "{sentence}");
    assert!(sentence.contains("/library"), "{sentence}");
}

#[test]
fn says_when_a_folder_held_no_pdfs() {
    let sentence = describe_scan_summary(
        &ScanReport {
            root: "/library".to_string(),
            discovered: Vec::new(),
            counted: Vec::new(),
            skipped: Vec::new(),
            failures: Vec::new(),
        },
        &english(),
    );
    assert!(sentence.contains("No PDFs"), "{sentence}");
}

#[test]
fn provides_spanish_as_a_real_alternative_to_english() {
    assert_ne!(
        spanish().get("library.heading"),
        english().get("library.heading")
    );
    let rendered = |t| {
        describe_progress_view(
            &entry(|entry| {
                entry.progress = Some(progress(|p| {
                    p.page = 11;
                    p.total = Some(80);
                    p.source = "evince-gvfs".to_string();
                }))
            }),
            &t,
        )
        .provenance
    };
    assert_ne!(rendered(spanish()), rendered(english()));
}

#[test]
fn prefills_the_title_editor_with_the_title_on_screen_whoever_it_belongs_to() {
    let own = title_editor(&entry(|entry| {
        entry.title = "The document's own".to_string();
        entry.user_title = None;
    }));
    assert_eq!(own.value, "The document's own");
    assert!(!own.yours);

    let mine = title_editor(&entry(|entry| {
        entry.title = "Mine".to_string();
        entry.user_title = Some("Mine".to_string());
    }));
    assert_eq!(mine.value, "Mine");
    assert!(mine.yours);
}

#[test]
fn offers_to_restore_the_documents_own_title_exactly_when_the_reader_set_a_real_one() {
    assert!(
        !title_editor(&entry(|entry| {
            entry.title = "A".to_string();
            entry.user_title = None;
        }))
        .yours
    );
    assert!(
        title_editor(&entry(|entry| {
            entry.title = "A".to_string();
            entry.user_title = Some("A".to_string());
        }))
        .yours
    );
    assert!(
        !title_editor(&entry(|entry| {
            entry.title = "A".to_string();
            entry.user_title = Some("   ".to_string());
        }))
        .yours
    );
}

#[test]
fn prefills_the_author_editor_with_the_whole_list_in_the_order_it_was_given() {
    let ordered = author_editor(&entry(|entry| {
        entry.authors = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];
        entry.reader_authors = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];
    }));
    assert_eq!(ordered.chips, ["Carl Sagan", "Ann Druyan"]);
    assert!(ordered.yours);

    let reversed = author_editor(&entry(|entry| {
        entry.authors = vec!["Ann Druyan".to_string(), "Carl Sagan".to_string()];
        entry.reader_authors = vec!["Ann Druyan".to_string(), "Carl Sagan".to_string()];
    }));
    assert_eq!(reversed.chips, ["Ann Druyan", "Carl Sagan"]);
}

#[test]
fn falls_back_to_the_displayed_authors_when_the_reader_has_none_of_their_own() {
    let editor = author_editor(&entry(|entry| {
        entry.authors = vec!["The document's own".to_string()];
        entry.reader_authors = Vec::new();
    }));
    assert_eq!(editor.chips, ["The document's own"]);
    assert!(!editor.yours);
}

#[test]
fn takes_an_embedded_author_string_as_one_entry_never_split_into_people() {
    let editor = author_editor(&entry(|entry| {
        entry.authors = vec!["Sagan, Carl; Druyan, Ann".to_string()];
        entry.reader_authors = Vec::new();
    }));
    assert_eq!(editor.chips, ["Sagan, Carl; Druyan, Ann"]);
}

#[test]
fn prefills_with_no_chip_when_neither_the_document_nor_the_reader_has_an_author() {
    let editor = author_editor(&entry(|_| {}));
    assert!(editor.chips.is_empty());
    assert!(!editor.yours);
}

#[test]
fn treats_a_blank_readers_author_as_no_author() {
    let editor = author_editor(&entry(|entry| {
        entry.authors = vec!["A".to_string()];
        entry.reader_authors = vec!["   ".to_string()];
    }));
    assert_eq!(editor.chips, ["A"]);
    assert!(!editor.yours);
}

#[test]
fn trims_a_name_before_it_becomes_a_chip_and_appends_it_at_the_end() {
    let first = add_author_chip(&[], "  Carl Sagan  ");
    assert_eq!(first.chips, ["Carl Sagan"]);
    assert!(first.added);

    let second = add_author_chip(&first.chips, "Ann Druyan");
    assert_eq!(second.chips, ["Carl Sagan", "Ann Druyan"]);
    assert!(second.added);
}

#[test]
fn refuses_a_blank_author_and_says_so() {
    let with_existing = add_author_chip(&["Carl Sagan".to_string()], "   ");
    assert_eq!(with_existing.chips, ["Carl Sagan"]);
    assert!(!with_existing.added);

    let empty = add_author_chip(&[], "");
    assert!(empty.chips.is_empty());
    assert!(!empty.added);
}

#[test]
fn refuses_a_duplicate_compared_trimmed_and_case_insensitively() {
    let chips = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];

    let lower = add_author_chip(&chips, "  carl sagan ");
    assert_eq!(lower.chips, ["Carl Sagan", "Ann Druyan"]);
    assert!(!lower.added);

    let upper = add_author_chip(&chips, "ANN DRUYAN");
    assert_eq!(upper.chips, ["Carl Sagan", "Ann Druyan"]);
    assert!(!upper.added);
}

#[test]
fn still_refuses_a_duplicate_when_the_existing_chip_carries_surrounding_spaces() {
    let result = add_author_chip(&[" Carl Sagan ".to_string()], "carl sagan");
    assert_eq!(result.chips, [" Carl Sagan "]);
    assert!(!result.added);
}

#[test]
fn removes_exactly_the_chip_it_names_and_keeps_the_rest_in_order() {
    let chips = vec![
        "Carl Sagan".to_string(),
        "Ann Druyan".to_string(),
        "Neil deGrasse Tyson".to_string(),
    ];

    assert_eq!(
        remove_author_chip(&chips, "Ann Druyan"),
        ["Carl Sagan", "Neil deGrasse Tyson"]
    );
    assert_eq!(
        remove_author_chip(&chips, "Carl Sagan"),
        ["Ann Druyan", "Neil deGrasse Tyson"]
    );
}

#[test]
fn compares_a_removal_the_same_way_it_compares_an_add() {
    let chips = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];
    assert_eq!(remove_author_chip(&chips, "  carl sagan "), ["Ann Druyan"]);
}

#[test]
fn leaves_the_author_list_untouched_when_the_name_is_not_on_it() {
    assert_eq!(
        remove_author_chip(&["Carl Sagan".to_string()], "Nobody"),
        ["Carl Sagan"]
    );
    assert!(remove_author_chip(&[], "Nobody").is_empty());
}

#[test]
fn offers_every_author_the_library_already_holds_without_duplicates() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["Ursula K. Le Guin".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec!["Jorge Luis Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 3;
            entry.authors = vec!["Ursula K. Le Guin".to_string()];
            entry.reader_authors = vec!["Ursula K. Le Guin".to_string()];
        }),
    ];

    assert_eq!(
        library_authors(&entries, "en"),
        ["Jorge Luis Borges", "Ursula K. Le Guin"]
    );
}

#[test]
fn keeps_the_readers_own_author_that_no_card_shows_which_is_where_it_differs_from_the_filter() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["Ursula K. Le Guin".to_string()];
            entry.reader_authors = vec!["Le Guin".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = Vec::new();
            entry.reader_authors = vec!["Only The Reader's".to_string()];
        }),
    ];

    assert_eq!(
        library_authors(&entries, "en"),
        ["Le Guin", "Only The Reader's", "Ursula K. Le Guin"]
    );
    assert_eq!(filter_authors(&entries, "en"), ["Ursula K. Le Guin"]);
}

#[test]
fn orders_the_author_suggestion_list_the_way_the_readers_locale_reads_it() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec!["Ávila".to_string()];
        }),
    ];

    assert_eq!(library_authors(&entries, "es"), ["Ávila", "Borges"]);
    let mut code_unit = vec!["Borges", "Ávila"];
    code_unit.sort();
    assert_eq!(code_unit, ["Borges", "Ávila"]);
}

#[test]
fn does_not_offer_the_same_author_twice_for_spellings_that_differ_only_by_spaces() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["  Jorge Luis Borges  ".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec!["Jorge Luis Borges".to_string()];
            entry.reader_authors = vec!["Jorge Luis Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 3;
            entry.reader_authors = vec![" Jorge Luis Borges ".to_string()];
        }),
    ];

    assert_eq!(library_authors(&entries, "en"), ["Jorge Luis Borges"]);
}

#[test]
fn offers_nothing_when_no_document_in_the_library_has_an_author() {
    let entries = vec![entry(|_| {}), entry(|entry| entry.id = 2)];
    assert!(library_authors(&entries, "en").is_empty());
}

#[test]
fn filter_offers_the_author_each_card_shows_never_the_readers_own_field() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.title = "A".to_string();
            entry.authors = vec!["Ursula K. Le Guin".to_string()];
            entry.reader_authors = vec!["Le Guin".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.title = "B".to_string();
            entry.authors = Vec::new();
            entry.reader_authors = vec!["Only The Reader's".to_string()];
        }),
    ];

    assert_eq!(filter_authors(&entries, "en"), ["Ursula K. Le Guin"]);
}

#[test]
fn filter_offers_each_author_once_trimmed_and_never_a_blank() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["  Jorge Luis Borges  ".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec!["Jorge Luis Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 3;
            entry.authors = Vec::new();
        }),
        entry(|entry| {
            entry.id = 4;
            entry.authors = vec!["   ".to_string()];
        }),
    ];

    assert_eq!(filter_authors(&entries, "en"), ["Jorge Luis Borges"]);
    let blanks = vec![
        entry(|entry| entry.authors = Vec::new()),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec![" ".to_string()];
        }),
    ];
    assert!(filter_authors(&blanks, "en").is_empty());
}

#[test]
fn filter_orders_the_list_the_way_the_readers_locale_reads_it() {
    let entries = vec![
        entry(|entry| {
            entry.id = 1;
            entry.authors = vec!["Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.authors = vec!["Ávila".to_string()];
        }),
    ];

    assert_eq!(filter_authors(&entries, "es"), ["Ávila", "Borges"]);
    let mut code_unit = vec!["Borges", "Ávila"];
    code_unit.sort();
    assert_eq!(code_unit, ["Borges", "Ávila"]);
}

fn author_entries() -> Vec<LibraryEntry> {
    vec![
        entry(|entry| {
            entry.id = 1;
            entry.title = "Cosmos".to_string();
            entry.authors = vec!["Carl Sagan".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.title = "Contact".to_string();
            entry.authors = vec!["Carl Sagan".to_string()];
        }),
        entry(|entry| {
            entry.id = 3;
            entry.title = "Ficciones".to_string();
            entry.authors = vec!["Jorge Luis Borges".to_string()];
        }),
        entry(|entry| {
            entry.id = 4;
            entry.title = "Anónimo".to_string();
            entry.authors = Vec::new();
        }),
    ]
}

#[test]
fn by_author_returns_the_whole_listing_for_all_which_is_where_the_selector_starts() {
    let entries = author_entries();
    assert_eq!(filter_by_author(&entries, ALL_AUTHORS), entries);
    assert_eq!(filter_by_author(&entries, ""), entries);
}

#[test]
fn by_author_narrows_to_the_documents_whose_card_shows_that_author() {
    let entries = author_entries();
    let titles = |list: Vec<LibraryEntry>| -> Vec<String> {
        list.into_iter().map(|entry| entry.title).collect()
    };
    assert_eq!(
        titles(filter_by_author(&entries, "Jorge Luis Borges")),
        ["Ficciones"]
    );
    assert_eq!(
        titles(filter_by_author(&entries, "Carl Sagan")),
        ["Cosmos", "Contact"]
    );
}

#[test]
fn by_author_matches_the_trimmed_name_so_a_stored_value_with_spaces_still_answers() {
    let spaced = vec![entry(|entry| {
        entry.id = 9;
        entry.authors = vec!["  Jorge Luis Borges  ".to_string()];
    })];
    let ids: Vec<i64> = filter_by_author(&spaced, "Jorge Luis Borges")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [9]);
}

#[test]
fn by_author_composes_with_the_text_filter_and_the_sort_in_that_order() {
    let entries = author_entries();
    let visible: Vec<String> = sort_entries(
        &filter_by_author(&filter_entries(&entries, "co"), "Carl Sagan"),
        SortKey::Title,
        "en",
    )
    .into_iter()
    .map(|entry| entry.title)
    .collect();
    assert_eq!(visible, ["Contact", "Cosmos"]);
    assert!(filter_by_author(&filter_entries(&entries, "ficciones"), "Carl Sagan").is_empty());
}

#[test]
fn by_author_clamps_the_page_when_the_narrowing_shrinks_the_listing_under_the_reader() {
    let mut docs: Vec<LibraryEntry> = (0..22)
        .map(|index| {
            entry(|entry| {
                entry.id = index + 1;
                entry.title = format!("Sagan {index}");
                entry.authors = vec!["Carl Sagan".to_string()];
            })
        })
        .collect();
    docs.push(entry(|entry| {
        entry.id = 90;
        entry.title = "Ficciones".to_string();
        entry.authors = vec!["Jorge Luis Borges".to_string()];
    }));
    docs.push(entry(|entry| {
        entry.id = 91;
        entry.title = "El Aleph".to_string();
        entry.authors = vec!["Jorge Luis Borges".to_string()];
    }));

    let whole = paginate(&sort_entries(&docs, SortKey::Title, "en"), 3, PAGE_SIZE);
    assert_eq!(whole.page, 3);

    let narrowed = paginate(
        &sort_entries(
            &filter_by_author(&docs, "Jorge Luis Borges"),
            SortKey::Title,
            "en",
        ),
        3,
        PAGE_SIZE,
    );
    assert_eq!(narrowed.page, 1);
    let titles: Vec<String> = narrowed
        .items
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(titles, ["El Aleph", "Ficciones"]);
}

#[test]
fn says_one_author_name_as_itself_in_both_languages() {
    let names = vec!["Carl Sagan".to_string()];
    assert_eq!(
        describe_authors(&names, &english()),
        Some("Carl Sagan".to_string())
    );
    assert_eq!(
        describe_authors(&names, &spanish()),
        Some("Carl Sagan".to_string())
    );
}

#[test]
fn joins_two_authors_with_the_catalogues_connector_never_a_hardcoded_one() {
    let names = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];
    assert_eq!(
        describe_authors(&names, &english()),
        Some("Carl Sagan and Ann Druyan".to_string())
    );
    assert_eq!(
        describe_authors(&names, &spanish()),
        Some("Carl Sagan y Ann Druyan".to_string())
    );
}

#[test]
fn joins_three_or_more_authors_with_commas_and_one_connector_before_the_last() {
    let three = vec!["A".to_string(), "B".to_string(), "C".to_string()];
    let four = vec![
        "A".to_string(),
        "B".to_string(),
        "C".to_string(),
        "D".to_string(),
    ];
    assert_eq!(
        describe_authors(&three, &english()),
        Some("A, B and C".to_string())
    );
    assert_eq!(
        describe_authors(&four, &english()),
        Some("A, B, C and D".to_string())
    );
    assert_eq!(
        describe_authors(&three, &spanish()),
        Some("A, B y C".to_string())
    );
}

#[test]
fn says_nothing_when_nobody_wrote_it_and_never_invents_a_name_from_a_blank() {
    assert_eq!(describe_authors(&[], &english()), None);
    assert_eq!(describe_authors(&["   ".to_string()], &spanish()), None);
}

#[test]
fn states_each_author_trimmed_because_surrounding_spaces_are_never_part_of_a_name() {
    let names = vec!["  Carl Sagan  ".to_string(), "Ann Druyan".to_string()];
    assert_eq!(
        describe_authors(&names, &english()),
        Some("Carl Sagan and Ann Druyan".to_string())
    );
}

fn coauthored() -> Vec<LibraryEntry> {
    vec![
        entry(|entry| {
            entry.id = 1;
            entry.title = "Cosmos".to_string();
            entry.authors = vec!["Carl Sagan".to_string(), "Ann Druyan".to_string()];
        }),
        entry(|entry| {
            entry.id = 2;
            entry.title = "Contact".to_string();
            entry.authors = vec!["Carl Sagan".to_string()];
        }),
        entry(|entry| {
            entry.id = 3;
            entry.title = "Ficciones".to_string();
            entry.authors = vec!["Jorge Luis Borges".to_string()];
        }),
    ]
}

#[test]
fn offers_every_displayed_author_of_a_co_authored_document() {
    assert_eq!(
        filter_authors(&coauthored(), "en"),
        ["Ann Druyan", "Carl Sagan", "Jorge Luis Borges"]
    );
}

#[test]
fn narrows_to_the_same_document_through_either_co_author() {
    let entries = coauthored();
    let titles = |list: Vec<LibraryEntry>| -> Vec<String> {
        list.into_iter().map(|entry| entry.title).collect()
    };
    assert_eq!(titles(filter_by_author(&entries, "Ann Druyan")), ["Cosmos"]);
    assert_eq!(
        titles(filter_by_author(&entries, "Carl Sagan")),
        ["Cosmos", "Contact"]
    );
}

#[test]
fn matches_a_co_author_in_the_free_text_search() {
    let titles: Vec<String> = filter_entries(&coauthored(), "druyan")
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(titles, ["Cosmos"]);
}

#[test]
fn author_filter_keeps_a_choice_the_listing_still_names_and_keeps_all_as_all() {
    let authors = vec!["Carl Sagan".to_string(), "Jorge Luis Borges".to_string()];
    assert_eq!(
        author_filter(&authors, "Jorge Luis Borges"),
        "Jorge Luis Borges"
    );
    assert_eq!(author_filter(&authors, ALL_AUTHORS), ALL_AUTHORS);
}

#[test]
fn author_filter_falls_back_to_all_when_the_listing_no_longer_names_it() {
    assert_eq!(
        author_filter(&["Carl Sagan".to_string()], "Jorge Luis Borges"),
        ALL_AUTHORS
    );
    assert_eq!(author_filter(&[], "Carl Sagan"), ALL_AUTHORS);
}

#[test]
fn author_filter_falls_back_silently_with_no_sentence_mentioning_a_filter() {
    let entries = author_entries();
    let chosen = author_filter(&["Carl Sagan".to_string()], "Jorge Luis Borges");
    assert_eq!(filter_by_author(&entries, &chosen), entries);
    assert_eq!(describe_no_matches("", &chosen, &english()), None);
}

#[test]
fn no_matches_names_the_author_when_an_author_is_what_was_filtered() {
    let sentence = describe_no_matches("", "Jorge Luis Borges", &english());
    assert_eq!(
        sentence,
        Some(english().with(
            "library.noMatchesAuthor",
            &[("author", "Jorge Luis Borges")]
        ))
    );
    assert!(sentence.unwrap_or_default().contains("Jorge Luis Borges"));
}

#[test]
fn no_matches_keeps_naming_the_query_when_there_is_text_even_with_an_author_chosen() {
    assert_eq!(
        describe_no_matches("cosmos", "Jorge Luis Borges", &english()),
        Some(english().with("library.noMatches", &[("query", "cosmos")]))
    );
}

#[test]
fn no_matches_says_nothing_at_all_when_nothing_was_filtered() {
    assert_eq!(describe_no_matches("", ALL_AUTHORS, &english()), None);
    assert_eq!(describe_no_matches("   ", ALL_AUTHORS, &english()), None);
}

#[test]
fn no_matches_says_it_in_spanish_too() {
    assert_eq!(
        describe_no_matches("", "Jorge Luis Borges", &spanish()),
        Some("Ningún documento de Jorge Luis Borges.".to_string())
    );
}

#[test]
fn card_title_shows_the_title_the_core_already_resolved() {
    let card = entry(|entry| entry.title = "Cosmos".to_string());
    assert_eq!(display_title(&card), "Cosmos");
}

#[test]
fn card_title_never_falls_back_to_the_path() {
    let card = entry(|entry| {
        entry.path = "/home/u/libros/Cosmos - Carl Sagan.pdf".to_string();
        entry.title = "Cosmos".to_string();
    });
    let title = display_title(&card);
    assert_eq!(title, "Cosmos");
    assert!(!title.contains('/'));
}

#[test]
fn card_title_carries_the_readers_title_as_a_separate_fact_from_the_displayed_one() {
    let named = entry(|entry| {
        entry.title = "What the reader called it".to_string();
        entry.user_title = Some("What the reader called it".to_string());
    });
    assert_eq!(display_title(&named), "What the reader called it");
    assert_eq!(
        named.user_title.as_deref(),
        Some("What the reader called it")
    );

    let unnamed = entry(|entry| {
        entry.title = "The document's own title".to_string();
        entry.user_title = None;
    });
    assert_eq!(display_title(&unnamed), "The document's own title");
    assert_eq!(unnamed.user_title, None);
}

fn filter_entries_fixture() -> Vec<LibraryEntry> {
    vec![
        entry(|entry| {
            entry.id = 1;
            entry.path = "/library/Cosmos.pdf".to_string();
            entry.title = "Cosmos".to_string();
        }),
        entry(|entry| {
            entry.id = 2;
            entry.path = "/library/Deep Work.pdf".to_string();
            entry.title = "Deep Work".to_string();
        }),
        entry(|entry| {
            entry.id = 3;
            entry.path = "/library/Programación/SICP.pdf".to_string();
            entry.title = "Structures".to_string();
        }),
    ]
}

#[test]
fn filter_entries_returns_the_whole_listing_for_an_empty_query() {
    let entries = filter_entries_fixture();
    assert_eq!(filter_entries(&entries, ""), entries);
    assert_eq!(filter_entries(&entries, "   "), entries);
}

#[test]
fn filter_entries_matches_a_title_without_caring_about_case() {
    let entries = filter_entries_fixture();
    let ids = |query| -> Vec<i64> {
        filter_entries(&entries, query)
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    };
    assert_eq!(ids("cosmos"), [1]);
    assert_eq!(ids("COSMOS"), [1]);
}

#[test]
fn filter_entries_matches_the_files_own_name_when_the_document_has_no_embedded_title() {
    let entries = filter_entries_fixture();
    let ids: Vec<i64> = filter_entries(&entries, "deep work")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [2]);
}

#[test]
fn filter_entries_matches_anywhere_in_the_path_including_a_directory() {
    let entries = filter_entries_fixture();
    let ids: Vec<i64> = filter_entries(&entries, "programación")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [3]);
}

#[test]
fn filter_entries_returns_nothing_when_nothing_matches() {
    assert!(filter_entries(&filter_entries_fixture(), "nothing like this").is_empty());
}

fn with_progress(page: u32, total: Option<u32>) -> Progress {
    progress(|p| {
        p.page = page;
        p.total = total;
        p.source = "evince-gvfs".to_string();
    })
}

fn sorting_fixture() -> Vec<LibraryEntry> {
    vec![
        entry(|entry| {
            entry.id = 3;
            entry.title = "Charlie".to_string();
            entry.pages = Some(10);
            entry.progress = Some(with_progress(0, Some(10)));
        }),
        entry(|entry| {
            entry.id = 1;
            entry.title = "Alpha".to_string();
            entry.pages = Some(300);
            entry.progress = None;
        }),
        entry(|entry| {
            entry.id = 2;
            entry.title = "Bravo".to_string();
            entry.pages = None;
            entry.progress = Some(with_progress(4, Some(5)));
        }),
    ]
}

#[test]
fn sorts_by_title() {
    let titles: Vec<String> = sort_entries(&sorting_fixture(), SortKey::Title, "en")
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(titles, ["Alpha", "Bravo", "Charlie"]);
}

#[test]
fn sorts_by_page_count_and_puts_an_unknown_count_last() {
    let ids: Vec<i64> = sort_entries(&sorting_fixture(), SortKey::Pages, "en")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [3, 1, 2]);
}

#[test]
fn sorts_by_reading_progress_most_complete_first_with_unread_last() {
    let ids: Vec<i64> = sort_entries(&sorting_fixture(), SortKey::Progress, "en")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [2, 3, 1]);
}

#[test]
fn treats_a_position_without_a_total_as_unknown_and_sorts_it_last() {
    let unknown_total = entry(|entry| {
        entry.id = 9;
        entry.title = "Zulu".to_string();
        entry.progress = Some(with_progress(3, None));
    });
    let known = entry(|entry| {
        entry.id = 8;
        entry.title = "Yankee".to_string();
        entry.progress = Some(with_progress(1, Some(4)));
    });
    let ids: Vec<i64> = sort_entries(&[unknown_total, known], SortKey::Progress, "en")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [8, 9]);
}

#[test]
fn breaks_sort_ties_on_the_title_and_then_on_the_id() {
    let ties = vec![
        entry(|entry| {
            entry.id = 5;
            entry.title = "Same".to_string();
            entry.pages = Some(100);
        }),
        entry(|entry| {
            entry.id = 2;
            entry.title = "Same".to_string();
            entry.pages = Some(100);
        }),
        entry(|entry| {
            entry.id = 9;
            entry.title = "Aaa".to_string();
            entry.pages = Some(100);
        }),
    ];
    let ids: Vec<i64> = sort_entries(&ties, SortKey::Pages, "en")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, [9, 2, 5]);
}

#[test]
fn sort_never_mutates_the_listing_it_was_given() {
    let entries = sorting_fixture();
    let original = entries.clone();
    let _ = sort_entries(&entries, SortKey::Title, "en");
    assert_eq!(entries, original);
}

#[test]
fn offers_every_sort_the_screen_can_choose_from() {
    let entries = sorting_fixture();
    for key in [SortKey::Title, SortKey::Pages, SortKey::Progress] {
        assert_eq!(sort_entries(&entries, key, "en").len(), entries.len());
    }
    let names: Vec<&str> = SORT_KEYS.iter().map(|key| key.as_str()).collect();
    assert_eq!(names, ["title", "pages", "progress"]);
}

#[test]
fn computes_a_fraction_that_agrees_with_the_sentence_the_card_shows() {
    let entry = entry(|entry| entry.progress = Some(with_progress(11, Some(80))));
    close(progress_fraction(&entry).unwrap_or_default(), 12.0 / 80.0);
    assert_eq!(
        progress_fraction(&entry_with_progress(Some(with_progress(11, Some(80))))),
        progress_fraction(&entry)
    );
    assert_eq!(progress_fraction(&entry_with_progress(None)), None);
    let no_total = entry_with_progress(Some(with_progress(3, None)));
    assert_eq!(progress_fraction(&no_total), None);
}

fn entry_with_progress(progress: Option<Progress>) -> LibraryEntry {
    entry(|entry| entry.progress = progress)
}

#[test]
fn progress_fraction_clamps_a_position_beyond_its_total_agreeing_with_the_domain() {
    let malformed = entry(|entry| {
        entry.progress = Some(progress(|p| {
            p.page = 90;
            p.total = Some(80);
        }))
    });
    assert_eq!(progress_fraction(&malformed), Some(1.0));
}

#[test]
fn progress_fraction_is_null_without_a_position_or_without_a_total_never_a_guess() {
    assert_eq!(
        progress_fraction(&entry(|entry| entry.progress = None)),
        None
    );
    assert_eq!(
        progress_fraction(&entry(|entry| entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = None;
        })))),
        None
    );
    assert_eq!(
        progress_fraction(&entry(|entry| entry.progress = Some(progress(|p| {
            p.page = 0;
            p.total = Some(0);
        })))),
        None
    );
}

#[test]
fn title_fallback_is_the_cores_job_so_the_interface_keeps_a_documents_own_title() {
    let resolved = "gentleman-programming-book-es";
    let shown = entry(|entry| {
        entry.title = resolved.to_string();
        entry.path = "/home/u/Programación/x.pdf".to_string();
    });
    assert_eq!(display_title(&shown), resolved);
    assert!(!display_title(&entry(|entry| entry.title = resolved.to_string())).contains('/'));
}

const NOW: i64 = 1_700_000_000;

fn recorded(page: u32, total: Option<u32>, read_at: Option<i64>) -> Progress {
    progress(|p| {
        p.page = page;
        p.total = total;
        p.source = "evince-gvfs".to_string();
        p.recorded_at = Some(NOW);
        p.read_at = read_at;
    })
}

fn ids(entries: Vec<LibraryEntry>) -> Vec<i64> {
    entries.into_iter().map(|entry| entry.id).collect()
}

#[test]
fn category_counts_a_recorded_position_that_is_not_at_the_end_as_in_progress() {
    let reading = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(recorded(11, Some(80), Some(NOW)));
    });
    let last_page = entry(|entry| {
        entry.id = 2;
        entry.progress = Some(recorded(79, Some(80), Some(NOW)));
    });
    assert_eq!(
        ids(category_entries(
            &[reading, last_page],
            HomeCategory::InProgress,
            NOW
        )),
        [1]
    );
}

#[test]
fn category_counts_a_recorded_position_at_the_end_as_finished() {
    let reading = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(recorded(11, Some(80), Some(NOW)));
    });
    let done = entry(|entry| {
        entry.id = 2;
        entry.progress = Some(recorded(79, Some(80), Some(NOW)));
    });
    assert_eq!(
        ids(category_entries(
            &[reading, done],
            HomeCategory::Finished,
            NOW
        )),
        [2]
    );
}

#[test]
fn category_counts_a_stale_record_from_when_it_was_read_and_not_without_that() {
    let stale = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(recorded(11, Some(80), Some(NOW - STALE_AFTER_SECONDS)));
    });
    let fresh = entry(|entry| {
        entry.id = 2;
        entry.progress = Some(recorded(11, Some(80), Some(NOW - 60)));
    });
    let never = entry(|entry| {
        entry.id = 3;
        entry.progress = None;
    });
    assert_eq!(
        ids(category_entries(
            &[stale, fresh, never],
            HomeCategory::Stale,
            NOW
        )),
        [1]
    );
}

#[test]
fn category_pulls_the_two_times_apart_in_both_directions() {
    let read_recently = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 365 * 86_400);
            p.read_at = Some(NOW - 60);
        }));
    });
    let read_long_ago = entry(|entry| {
        entry.id = 2;
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 60);
            p.read_at = Some(NOW - STALE_AFTER_SECONDS);
        }));
    });

    assert!(category_entries(
        std::slice::from_ref(&read_recently),
        HomeCategory::Stale,
        NOW
    )
    .is_empty());
    assert_eq!(
        ids(category_entries(
            std::slice::from_ref(&read_long_ago),
            HomeCategory::Stale,
            NOW
        )),
        [2]
    );
    assert_eq!(
        ids(category_entries(
            &[read_recently, read_long_ago],
            HomeCategory::InProgress,
            NOW
        )),
        [1, 2]
    );
}

#[test]
fn category_leaves_a_document_whose_reading_time_no_source_recorded_out_of_stale() {
    let never_recorded = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 5 * 365 * 86_400);
            p.read_at = None;
        }));
    });
    assert!(category_entries(&[never_recorded], HomeCategory::Stale, NOW).is_empty());
}

#[test]
fn category_re_evaluates_as_the_clock_advances_which_is_what_the_tick_drives() {
    let just_inside = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(recorded(11, Some(80), Some(NOW - STALE_AFTER_SECONDS + 1)));
    });
    assert!(
        category_entries(std::slice::from_ref(&just_inside), HomeCategory::Stale, NOW).is_empty()
    );
    assert_eq!(
        ids(category_entries(
            &[just_inside],
            HomeCategory::Stale,
            NOW + 1
        )),
        [1]
    );
}

#[test]
fn clock_reads_unix_seconds_the_unit_recorded_at_and_the_threshold_share() {
    let before = current_unix_seconds();
    let value = current_unix_seconds();
    let after = current_unix_seconds();
    assert!(value >= before);
    assert!(value <= after);
    assert!((after - before).abs() < 5);
}

#[test]
fn category_refresh_interval_is_cheap_enough_to_run_but_short_enough_to_notice() {
    const {
        assert!(CATEGORY_REFRESH_MS >= 1_000);
        assert!(CATEGORY_REFRESH_MS <= 5 * 60 * 1000);
    }
}

#[test]
fn paginating_the_listing_cuts_it_into_pages_of_ten_and_reports_where_the_reader_is() {
    let many: Vec<LibraryEntry> = (0..23)
        .map(|index| {
            entry(|entry| {
                entry.id = index + 1;
                entry.title = format!("Doc {}", index + 1);
            })
        })
        .collect();
    let first = paginate(&many, 1, PAGE_SIZE);
    assert_eq!(ids(first.items), (1..=10).collect::<Vec<i64>>());
    assert_eq!(first.page, 1);
    assert_eq!(first.page_count, 3);
    assert_eq!(first.total, many.len());
}

#[test]
fn paginating_cuts_the_filtered_sorted_listing_so_turning_the_page_keeps_the_filters() {
    let docs: Vec<LibraryEntry> = (0..25)
        .map(|index| {
            entry(|entry| {
                entry.id = index + 1;
                entry.title = if index % 2 == 0 {
                    format!("Even {index}")
                } else {
                    format!("Odd {index}")
                };
            })
        })
        .collect();
    let visible = sort_entries(&filter_entries(&docs, "Even"), SortKey::Title, "en");
    let first = paginate(&visible, 1, PAGE_SIZE);
    let second = paginate(&visible, 2, PAGE_SIZE);
    assert!(first
        .items
        .iter()
        .all(|item| display_title(item).contains("Even")));
    assert!(second
        .items
        .iter()
        .all(|item| display_title(item).contains("Even")));
    let mut combined = first.items.clone();
    combined.extend(second.items.clone());
    assert_eq!(combined, visible);
    assert_eq!(paginate(&visible, 9, PAGE_SIZE).page, second.page);
}

#[test]
fn paginating_reports_one_page_for_an_empty_listing_so_the_controls_never_say_page_1_of_0() {
    let empty: Vec<LibraryEntry> = Vec::new();
    let page = paginate(&empty, 1, PAGE_SIZE);
    assert!(page.items.is_empty());
    assert_eq!(page.page, 1);
    assert_eq!(page.page_count, 1);
    assert_eq!(page.total, 0);
}

#[test]
fn library_refresh_interval_is_fast_enough_to_look_alive_and_slow_enough_to_be_free() {
    const {
        assert!(LIBRARY_REFRESH_MS >= 5_000);
        assert!(LIBRARY_REFRESH_MS <= 60_000);
    }
}

#[test]
fn library_refresh_keeps_its_own_number_rather_than_reusing_the_category_clock() {
    assert_ne!(LIBRARY_REFRESH_MS, CATEGORY_REFRESH_MS);
}

fn read_entry(id: i64, read_at: Option<i64>, title: &str) -> LibraryEntry {
    entry(|entry| {
        entry.id = id;
        entry.title = title.to_string();
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.read_at = read_at;
            p.recorded_at = read_at.map(|_| 1_600_000_000);
        }));
    })
}

#[test]
fn carousel_order_puts_the_most_recently_read_document_first() {
    let oldest = read_entry(1, Some(NOW - 1000), "document");
    let newest = read_entry(2, Some(NOW - 10), "document");
    let middle = read_entry(3, Some(NOW - 100), "document");
    assert_eq!(
        ids(category_entries(
            &[oldest, newest, middle],
            HomeCategory::InProgress,
            NOW
        )),
        [2, 3, 1]
    );
}

#[test]
fn carousel_order_keeps_documents_with_no_recorded_time_after_every_document_that_has_one() {
    let pre_epoch = read_entry(1, Some(-86_400), "Aaa primera");
    let unknown = read_entry(2, None, "Zzz ultima");
    let unknown_too = read_entry(3, None, "Aaa tambien desconocida");
    let known = read_entry(4, Some(NOW - 10), "Mmm conocida");
    assert_eq!(
        ids(category_entries(
            &[unknown, unknown_too, pre_epoch, known],
            HomeCategory::InProgress,
            NOW
        )),
        [4, 1, 3, 2]
    );
}

#[test]
fn carousel_order_orders_every_category_by_its_own_records_not_only_the_one_looked_at() {
    let finished_older = entry(|entry| {
        entry.id = 1;
        entry.progress = Some(progress(|p| {
            p.page = 79;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 10);
            p.read_at = Some(NOW - 1000);
        }));
    });
    let finished_newer = entry(|entry| {
        entry.id = 2;
        entry.progress = Some(progress(|p| {
            p.page = 79;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 1000);
            p.read_at = Some(NOW - 10);
        }));
    });
    let stale = entry(|entry| {
        entry.id = 3;
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 60);
            p.read_at = Some(NOW - STALE_AFTER_SECONDS - 500);
        }));
    });
    let staler = entry(|entry| {
        entry.id = 4;
        entry.progress = Some(progress(|p| {
            p.page = 3;
            p.total = Some(80);
            p.source = "evince-gvfs".to_string();
            p.recorded_at = Some(NOW - 60);
            p.read_at = Some(NOW - STALE_AFTER_SECONDS - 90_000);
        }));
    });

    assert_eq!(
        ids(category_entries(
            &[finished_older, finished_newer],
            HomeCategory::Finished,
            NOW
        )),
        [2, 1]
    );
    assert_eq!(
        ids(category_entries(&[staler, stale], HomeCategory::Stale, NOW)),
        [3, 4]
    );
}

#[test]
fn carousel_order_keeps_a_stable_order_when_a_whole_sweep_lands_in_the_same_second() {
    let zebra = read_entry(1, Some(NOW - 5), "Zebra");
    let apple = read_entry(2, Some(NOW - 5), "apple");
    assert_eq!(
        ids(category_entries(
            &[zebra.clone(), apple.clone()],
            HomeCategory::InProgress,
            NOW
        )),
        [2, 1]
    );
    assert_eq!(
        ids(category_entries(
            &[apple, zebra],
            HomeCategory::InProgress,
            NOW
        )),
        [2, 1]
    );
}

#[test]
fn carousel_order_sorts_a_record_with_no_timestamp_last_where_it_claims_nothing() {
    let unknown = read_entry(1, None, "document");
    let known = read_entry(2, Some(NOW - 100_000), "document");
    assert_eq!(
        ids(category_entries(
            &[unknown, known],
            HomeCategory::InProgress,
            NOW
        )),
        [2, 1]
    );
}

#[test]
fn cover_source_treats_anything_that_is_not_a_non_empty_string_as_no_cover() {
    assert_eq!(
        cover_source(Some("data:image/png;base64,AAAA")),
        Some("data:image/png;base64,AAAA")
    );
    assert_eq!(cover_source(None), None);
    assert_eq!(cover_source(Some("")), None);
}

#[test]
fn folder_action_outcome_names_the_folder_and_viewer_when_the_command_opened_the_folder() {
    assert_eq!(
        folder_action_outcome(Ok(OpenedFolder {
            folder: "/library/documents".to_string(),
            viewer: "Files".to_string(),
        })),
        FolderActionOutcome::Opened {
            folder: "/library/documents".to_string(),
            viewer: "Files".to_string(),
        }
    );
}

#[test]
fn folder_action_outcome_reports_a_failure_rather_than_inventing_an_opened_folder() {
    assert_eq!(
        folder_action_outcome(Err("Error: no such folder".to_string())),
        FolderActionOutcome::Failed {
            message: "Error: no such folder".to_string(),
        }
    );
}

#[test]
fn document_action_outcome_names_the_document_the_viewer_and_the_page_when_opened() {
    assert_eq!(
        document_action_outcome(Ok(OpenedDocument {
            path: "/library/cosmos.pdf".to_string(),
            viewer: "evince".to_string(),
            page: Some(11),
        })),
        DocumentActionOutcome::Opened {
            path: "/library/cosmos.pdf".to_string(),
            viewer: "evince".to_string(),
            page: Some(11),
        }
    );
}

#[test]
fn document_action_outcome_keeps_opened_at_beginning_distinct_from_resumed_at_a_page() {
    assert_eq!(
        document_action_outcome(Ok(OpenedDocument {
            path: "/library/cosmos.pdf".to_string(),
            viewer: "xdg-open".to_string(),
            page: None,
        })),
        DocumentActionOutcome::Opened {
            path: "/library/cosmos.pdf".to_string(),
            viewer: "xdg-open".to_string(),
            page: None,
        }
    );
}

#[test]
fn document_action_outcome_reports_a_failure_rather_than_inventing_an_opened_document() {
    assert_eq!(
        document_action_outcome(Err("Error: the file is gone".to_string())),
        DocumentActionOutcome::Failed {
            message: "Error: the file is gone".to_string(),
        }
    );
}

#[test]
fn cover_editor_shows_the_first_page_when_the_reader_has_not_chosen_one() {
    assert_eq!(cover_page_input(&entry(|_| {})), "1");
    assert_eq!(cover_editor(&entry(|_| {})).page, "1");
}

#[test]
fn cover_editor_shows_the_chosen_page_one_based_the_way_a_person_counts_pages() {
    let chosen = entry(|entry| entry.cover_page = Some(12));
    assert_eq!(cover_page_input(&chosen), "13");
}

#[test]
fn cover_page_input_turns_what_the_reader_typed_back_into_a_zero_based_page_or_the_default() {
    assert_eq!(
        cover_page_from_input(Some("13")),
        CoverPageChoice::Page(Some(12))
    );
    assert_eq!(
        cover_page_from_input(Some("1")),
        CoverPageChoice::Page(Some(0))
    );
    assert_eq!(
        cover_page_from_input(Some("   ")),
        CoverPageChoice::Page(None)
    );
    assert_eq!(cover_page_from_input(Some("")), CoverPageChoice::Page(None));
    assert_eq!(cover_page_from_input(None), CoverPageChoice::Page(None));
}

#[test]
fn cover_page_input_refuses_a_page_that_is_not_a_positive_whole_number() {
    for refused in ["abc", "0", "-3", "1.5", "12px"] {
        assert_eq!(
            cover_page_from_input(Some(refused)),
            CoverPageChoice::Invalid,
            "{refused}"
        );
    }
}

#[test]
fn cover_editor_offers_to_remove_the_image_only_when_the_reader_actually_supplied_one() {
    assert!(!cover_editor(&entry(|entry| entry.cover_image = None)).has_image);
    assert!(
        cover_editor(&entry(
            |entry| entry.cover_image = Some("12-cover.png".to_string())
        ))
        .has_image
    );
    assert!(!cover_editor(&entry(|entry| entry.cover_image = Some("   ".to_string()))).has_image);
}

#[test]
fn editor_keeps_the_readers_title_after_a_cover_change() {
    let opened = entry(|entry| {
        entry.title = "Microsoft Word - Completo.rtf".to_string();
    });
    let current = entry(|entry| {
        entry.title = "Padre Rico, Padre Pobre".to_string();
        entry.user_title = Some("Padre Rico, Padre Pobre".to_string());
        entry.cover_page = Some(4);
        entry.cover_image = Some("1-cover.png".to_string());
    });
    let listing = [current];
    let shown = editor_entry(&listing, &opened);
    assert_eq!(display_title(shown), "Padre Rico, Padre Pobre");
    let editor = title_editor(shown);
    assert_eq!(editor.value, "Padre Rico, Padre Pobre");
    assert!(editor.yours);
}

#[test]
fn editor_carries_the_chosen_page_back_so_reopening_is_not_empty() {
    let opened = entry(|_| {});
    let current = entry(|entry| {
        entry.cover_page = Some(4);
    });
    assert_eq!(cover_editor(editor_entry(&[current], &opened)).page, "5");
}

#[test]
fn editor_keeps_the_opened_entry_when_the_listing_no_longer_names_the_document() {
    let opened = entry(|_| {});
    let other = entry(|entry| entry.id = 99);
    assert_eq!(editor_entry(&[other], &opened), &opened);
}

#[test]
fn editor_refreshes_the_listing_after_a_cover_change_exactly_as_after_a_title_change() {
    assert!(editor_refreshes_library(EditorCommit::Cover));
    assert!(editor_refreshes_library(EditorCommit::Title));
}

#[test]
fn page_window_lists_a_small_listing_whole_without_an_ellipsis() {
    let mut expected: Vec<PageSlot> = (1..=5).map(PageSlot::Page).collect();
    assert_eq!(page_window(1, 5, 1), expected);
    assert_eq!(page_window(1, 7, 1).len(), 7);
    expected.clear();
}

#[test]
fn page_window_always_keeps_the_first_and_last_page_reachable() {
    assert_eq!(
        page_window(1, 20, 1),
        vec![
            PageSlot::Page(1),
            PageSlot::Page(2),
            PageSlot::Gap,
            PageSlot::Page(20),
        ]
    );
    assert_eq!(
        page_window(20, 20, 1),
        vec![
            PageSlot::Page(1),
            PageSlot::Gap,
            PageSlot::Page(19),
            PageSlot::Page(20),
        ]
    );
}

#[test]
fn page_window_puts_the_current_page_in_a_window_with_its_neighbours() {
    assert_eq!(
        page_window(10, 20, 1),
        vec![
            PageSlot::Page(1),
            PageSlot::Gap,
            PageSlot::Page(9),
            PageSlot::Page(10),
            PageSlot::Page(11),
            PageSlot::Gap,
            PageSlot::Page(20),
        ]
    );
}

#[test]
fn page_window_clamps_a_page_it_cannot_trust_into_the_listing() {
    assert_eq!(page_window(0, 20, 1).first(), Some(&PageSlot::Page(1)));
    assert_eq!(page_window(99, 20, 1).last(), Some(&PageSlot::Page(20)));
    assert_eq!(page_window(1, 1, 1), vec![PageSlot::Page(1)]);
    assert_eq!(page_window(1, 0, 1), vec![PageSlot::Page(1)]);
}

#[test]
fn page_window_never_emits_two_gaps_or_a_gap_at_either_end() {
    for page in [1, 2, 5, 10, 19, 20] {
        let slots = page_window(page, 20, 1);
        assert_eq!(slots.first(), Some(&PageSlot::Page(1)));
        assert_eq!(slots.last(), Some(&PageSlot::Page(20)));
        for index in 1..slots.len() {
            assert!(!(slots[index] == PageSlot::Gap && slots[index - 1] == PageSlot::Gap));
        }
    }
}

#[test]
fn finished_state_marks_a_document_complete_only_when_the_fraction_reached_the_end() {
    let complete = describe_progress_view(
        &entry(|entry| {
            entry.pages = Some(100);
            entry.progress = Some(with_progress(99, Some(100)));
        }),
        &english(),
    );
    assert!(complete.complete);

    let partial = describe_progress_view(
        &entry(|entry| {
            entry.pages = Some(100);
            entry.progress = Some(with_progress(50, Some(100)));
        }),
        &english(),
    );
    assert!(!partial.complete);

    assert!(!describe_progress_view(&entry(|entry| entry.progress = None), &english()).complete);

    let no_total = describe_progress_view(
        &entry(|entry| entry.progress = Some(with_progress(3, None))),
        &english(),
    );
    assert!(!no_total.complete);
}

#[test]
fn author_choices_offers_every_name_when_nothing_has_been_typed() {
    let library: Vec<String> = [
        "Ann Druyan",
        "Carl Sagan",
        "Jorge Luis Borges",
        "Roberto Arlt",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(author_choices(&library, "", &[]), library);
}

#[test]
fn author_choices_narrows_as_the_reader_types_ignoring_case_and_surrounding_space() {
    let library: Vec<String> = [
        "Ann Druyan",
        "Carl Sagan",
        "Jorge Luis Borges",
        "Roberto Arlt",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(
        author_choices(&library, "ar", &[]),
        ["Carl Sagan", "Roberto Arlt"]
    );
    assert_eq!(
        author_choices(&library, "  BORGES ", &[]),
        ["Jorge Luis Borges"]
    );
}

#[test]
fn author_choices_never_offers_a_name_that_is_already_on_the_list() {
    let library: Vec<String> = [
        "Ann Druyan",
        "Carl Sagan",
        "Jorge Luis Borges",
        "Roberto Arlt",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(
        author_choices(&library, "", &["Carl Sagan".to_string()]),
        ["Ann Druyan", "Jorge Luis Borges", "Roberto Arlt"]
    );
}

#[test]
fn author_choices_keeps_the_callers_order_because_the_screen_already_sorted_it() {
    let ordered: Vec<String> = ["Ávila", "Borges", "Cortázar"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    assert_eq!(author_choices(&ordered, "", &[]), ordered);
}

#[test]
fn author_choices_drops_blanks_and_duplicates_rather_than_offering_an_empty_row() {
    let noisy: Vec<String> = ["", "  ", "Borges", "Borges"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    assert_eq!(author_choices(&noisy, "", &[]), ["Borges"]);
}

#[test]
fn author_choices_offers_nothing_when_nothing_matches() {
    let library: Vec<String> = [
        "Ann Druyan",
        "Carl Sagan",
        "Jorge Luis Borges",
        "Roberto Arlt",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert!(author_choices(&library, "zzz", &[]).is_empty());
}

#[test]
fn cover_source_reports_the_stored_source_and_falls_back_to_the_old_rule_when_absent() {
    assert_eq!(
        cover_editor(&entry(|entry| {
            entry.cover_image = Some("a.png".to_string());
            entry.cover_source = Some(CoverSource::Page);
        }))
        .source,
        CoverSource::Page
    );
    assert_eq!(
        cover_editor(&entry(|entry| {
            entry.cover_image = Some("a.png".to_string());
            entry.cover_source = Some(CoverSource::Image);
        }))
        .source,
        CoverSource::Image
    );
    assert_eq!(
        cover_editor(&entry(|entry| entry.cover_image = Some("a.png".to_string()))).source,
        CoverSource::Image
    );
    assert_eq!(
        cover_editor(&entry(|entry| entry.cover_image = None)).source,
        CoverSource::Page
    );
    assert_eq!(
        cover_editor(&entry(|entry| {
            entry.cover_image = None;
            entry.cover_source = None;
        }))
        .source,
        CoverSource::Page
    );
}

#[test]
fn cover_source_keeps_the_page_field_filled_even_when_the_image_is_the_cover() {
    let entry_ = entry(|entry| {
        entry.cover_page = Some(4);
        entry.cover_image = Some("a.png".to_string());
        entry.cover_source = Some(CoverSource::Image);
    });
    let editor = cover_editor(&entry_);
    assert_eq!(editor.page, "5");
    assert!(editor.has_image);
    assert_eq!(editor.source, CoverSource::Image);
}

#[test]
fn cover_page_text_writes_the_canonical_one_based_text_for_a_stored_page() {
    assert_eq!(cover_page_text(None), "");
    assert_eq!(cover_page_text(Some(0)), "1");
    assert_eq!(cover_page_text(Some(4)), "5");
}

#[test]
fn same_cover_page_treats_the_same_page_written_differently_as_the_same_page() {
    assert!(same_cover_page(Some("3"), Some("3")));
    assert!(same_cover_page(Some("03"), Some("3")));
    assert!(same_cover_page(Some(""), Some("")));
    assert!(same_cover_page(Some(""), Some("1")));
    assert!(same_cover_page(Some("1"), Some("")));
    assert!(same_cover_page(None, Some("1")));
}

#[test]
fn same_cover_page_treats_a_different_page_as_a_change() {
    assert!(!same_cover_page(Some("3"), Some("2")));
    assert!(!same_cover_page(Some(""), Some("2")));
    assert!(!same_cover_page(Some("10"), Some("1")));
}

#[test]
fn same_cover_page_treats_an_invalid_draft_as_a_change_but_not_as_a_phantom_one() {
    assert!(!same_cover_page(Some("0"), Some("3")));
    assert!(!same_cover_page(Some("abc"), Some("3")));
    assert!(same_cover_page(Some("abc"), Some("abc")));
}

fn reading_entry(
    id: i64,
    page: u32,
    total: Option<u32>,
    read_at: Option<i64>,
    title: &str,
) -> LibraryEntry {
    entry(|entry| {
        entry.id = id;
        entry.title = title.to_string();
        entry.progress = Some(progress(|p| {
            p.page = page;
            p.total = total;
            p.source = "evince-gvfs".to_string();
            p.read_at = read_at;
            p.recorded_at = read_at.map(|_| 1_600_000_000);
        }));
    })
}

fn hero_entry(id: i64, page: u32, total: u32, read_at: i64, title: &str) -> LibraryEntry {
    entry(|entry| {
        entry.id = id;
        entry.title = title.to_string();
        entry.pages = Some(total);
        entry.progress = Some(progress(|p| {
            p.page = page;
            p.total = Some(total);
            p.source = "native".to_string();
            p.read_at = Some(read_at);
        }));
    })
}

#[test]
fn home_hero_picks_the_most_recently_read_work_in_progress() {
    let current = hero_entry(1, 255, 624, NOW - 60, "Rayuela");
    let older = hero_entry(2, 11, 80, NOW - 900, "Bestiario");
    let finished = hero_entry(3, 79, 80, NOW - 10, "El Aleph");
    let chosen =
        home_hero(&[older, finished, current], NOW, &english()).unwrap_or_else(|| panic!("a hero"));
    assert_eq!(chosen.entry.id, 1);
}

#[test]
fn home_hero_states_the_percentage_and_the_total_pages_the_document_has() {
    let current = hero_entry(1, 255, 624, NOW, "Rayuela");
    let hero = home_hero(&[current], NOW, &spanish()).unwrap_or_else(|| panic!("a hero"));
    assert_eq!(hero.percent, "41 %");
    assert_eq!(hero.pages.as_deref(), Some("624 págs."));
    close(hero.fraction, 0.41);

    // No page count recorded: the hero still states the percentage and invents no pages.
    let mut bare = hero_entry(2, 255, 624, NOW, "Rayuela");
    bare.pages = None;
    let hero = home_hero(&[bare], NOW, &english()).unwrap_or_else(|| panic!("a hero"));
    assert_eq!(hero.percent, "41%");
    assert_eq!(hero.pages, None);
}

#[test]
fn home_hero_is_omitted_when_nothing_is_in_progress() {
    assert_eq!(home_hero(&[], NOW, &english()), None);
    let finished = hero_entry(1, 79, 80, NOW, "El Aleph");
    assert_eq!(home_hero(&[finished], NOW, &english()), None);
    // A document nobody has read and one with no known fraction are not invented into the hero.
    let unread = entry(|entry| entry.id = 2);
    let no_total = entry(|entry| {
        entry.id = 3;
        entry.pages = None;
        entry.progress = Some(progress(|p| {
            p.page = 4;
            p.total = None;
            p.read_at = Some(NOW);
        }));
    });
    assert_eq!(home_hero(&[unread, no_total], NOW, &english()), None);
}

#[test]
fn states_how_long_ago_a_document_was_last_read_in_both_languages() {
    let old = reading_entry(
        1,
        3,
        Some(80),
        Some(NOW - 41 * 86_400),
        "Los detectives salvajes",
    );
    assert_eq!(
        describe_stale_when(&old, NOW, &spanish()).as_deref(),
        Some("hace 41 días")
    );
    assert_eq!(
        describe_stale_when(&old, NOW, &english()).as_deref(),
        Some("41 days ago")
    );

    let one = reading_entry(2, 3, Some(80), Some(NOW - 86_400), "Uno");
    assert_eq!(
        describe_stale_when(&one, NOW, &spanish()).as_deref(),
        Some("hace 1 día")
    );
    assert_eq!(
        describe_stale_when(&one, NOW, &english()).as_deref(),
        Some("1 day ago")
    );

    let untimed = reading_entry(3, 3, Some(80), None, "Sin fecha");
    assert_eq!(describe_stale_when(&untimed, NOW, &spanish()), None);
}

#[test]
fn home_hero_keeps_a_stable_choice_when_several_records_share_a_timestamp() {
    let zebra = hero_entry(1, 3, 80, NOW, "Zebra");
    let apple = hero_entry(2, 3, 80, NOW, "apple");
    assert_eq!(
        home_hero(&[zebra.clone(), apple.clone()], NOW, &english()).map(|hero| hero.entry.id),
        Some(2)
    );
    assert_eq!(
        home_hero(&[apple, zebra], NOW, &english()).map(|hero| hero.entry.id),
        Some(2)
    );
}

#[test]
fn states_the_library_lede_with_its_composition_counts() {
    let listing = vec![
        hero_entry(1, 10, 80, NOW, "En curso"),
        hero_entry(2, 20, 80, NOW, "También en curso"),
        hero_entry(3, 79, 80, NOW, "Terminado"),
        hero_entry(4, 79, 80, NOW, "También terminado"),
        entry(|entry| {
            entry.id = 5;
            entry.title = "Sin leer".to_string();
        }),
    ];
    assert_eq!(
        library_lede(&listing, NOW, &spanish()),
        "5 documentos · 2 en curso · 2 terminados"
    );
    assert_eq!(
        library_lede(&listing, NOW, &english()),
        "5 documents · 2 in progress · 2 finished"
    );
}

#[test]
fn states_the_page_range_the_pager_shows() {
    let listing: Vec<i32> = (0..26).collect();
    assert_eq!(
        describe_page_range(&paginate(&listing, 1, 9), 9, &spanish()).as_deref(),
        Some("1–9 de 26")
    );
    assert_eq!(
        describe_page_range(&paginate(&listing, 2, 9), 9, &english()).as_deref(),
        Some("10–18 of 26")
    );
    assert_eq!(
        describe_page_range(&paginate(&listing, 3, 9), 9, &spanish()).as_deref(),
        Some("19–26 de 26")
    );
    assert_eq!(
        describe_page_range(&paginate::<i32>(&[], 1, 9), 9, &english()),
        None
    );
}

fn error_codes() -> Vec<String> {
    catalog::KEYS
        .iter()
        .filter_map(|key| key.strip_prefix("error."))
        .map(str::to_string)
        .collect()
}

#[test]
fn translates_every_error_code_in_the_catalogue_to_its_own_sentence_in_both_languages() {
    let codes = error_codes();
    assert_eq!(codes.len(), 24);
    for locale in LOCALES {
        let t = locale.translate();
        for code in &codes {
            assert_eq!(
                t.error_sentence(Some(code)),
                t.get(&format!("error.{code}"))
            );
            if code != UNKNOWN_ERROR_CODE {
                assert_ne!(
                    t.error_sentence(Some(code)),
                    t.get("error.unknown"),
                    "{locale:?} {code}"
                );
            }
        }
    }
}

#[test]
fn says_the_unknown_sentence_for_a_code_the_catalogue_does_not_hold() {
    for locale in LOCALES {
        let t = locale.translate();
        let unknown = t.get("error.unknown");
        assert_eq!(t.error_sentence(Some("folder-imaginary")), unknown);
        assert_eq!(t.error_sentence(Some("")), unknown);
        assert_eq!(t.error_sentence(None), unknown);
        assert!(!t
            .error_sentence(Some("folder-imaginary"))
            .contains("folder-imaginary"));
    }
}

#[test]
fn names_the_fallback_the_backend_and_the_desk_agree_on() {
    assert_eq!(UNKNOWN_ERROR_CODE, "unknown");
}

#[test]
fn failure_reason_reads_a_labelled_failure_and_degrades_anything_else_to_the_unknown_code() {
    assert_eq!(
        failure_reason(
            Some("storage error: database is locked"),
            Some("store-locked")
        ),
        FailureReason {
            reason: "storage error: database is locked".to_string(),
            reason_code: Some("store-locked".to_string()),
        }
    );
    assert_eq!(
        failure_reason(Some("i/o error: permission denied (os error 13)"), None),
        FailureReason {
            reason: "i/o error: permission denied (os error 13)".to_string(),
            reason_code: Some("unknown".to_string()),
        }
    );
    assert_eq!(
        failure_reason(Some("the command is not available"), None),
        FailureReason {
            reason: "the command is not available".to_string(),
            reason_code: Some("unknown".to_string()),
        }
    );
    assert_eq!(
        failure_reason(None, None),
        FailureReason {
            reason: "unknown".to_string(),
            reason_code: Some("unknown".to_string()),
        }
    );
    assert_eq!(
        failure_reason(Some(""), Some("")),
        FailureReason {
            reason: "unknown".to_string(),
            reason_code: Some("".to_string()),
        }
    );
}

#[test]
fn builds_the_scan_failure_line_from_the_code_never_from_the_reason() {
    let failure = ScanFailure {
        path: "/library/pdfs/c.pdf".to_string(),
        reason: "cannot parse the PDF: encryption is not supported".to_string(),
        reason_code: Some("document-encrypted".to_string()),
    };
    assert_eq!(
        scan_failure_line(&failure, &english()),
        english().with(
            "scan.failure",
            &[
                ("path", "/library/pdfs/c.pdf"),
                ("reason", &english().get("error.document-encrypted")),
            ]
        )
    );
    assert!(scan_failure_line(&failure, &spanish())
        .contains(&spanish().get("error.document-encrypted")));
    assert!(!scan_failure_line(&failure, &english()).contains("cannot parse"));
}

#[test]
fn says_the_unknown_sentence_in_a_scan_failure_whose_code_never_arrived() {
    let failure = ScanFailure {
        path: "/library/pdfs/c.pdf".to_string(),
        reason: "cannot read the directory: EACCES".to_string(),
        reason_code: None,
    };
    assert_eq!(
        scan_failure_line(&failure, &english()),
        english().with(
            "scan.failure",
            &[
                ("path", "/library/pdfs/c.pdf"),
                ("reason", &english().get("error.unknown")),
            ]
        )
    );
    assert!(!scan_failure_line(&failure, &english()).contains("EACCES"));
}

#[test]
fn builds_the_scan_error_banner_from_the_code_never_from_the_reason() {
    let failure = FailureReason {
        reason: "i/o error: permission denied (os error 13)".to_string(),
        reason_code: Some("folder-permission".to_string()),
    };
    assert_eq!(
        scan_error_line(&failure, &spanish()),
        spanish().with(
            "scan.error",
            &[("message", &spanish().get("error.folder-permission"))]
        )
    );
    assert!(!scan_error_line(&failure, &spanish()).contains("permission denied"));
    let invented = FailureReason {
        reason: "x".to_string(),
        reason_code: Some("folder-invented".to_string()),
    };
    assert!(scan_error_line(&invented, &english()).contains(&english().get("error.unknown")));
}

#[test]
fn names_the_readers_causes_by_pdf_js_exception_type() {
    assert_eq!(
        reader_reason_code(Some("PasswordException"), false),
        "document-encrypted"
    );
    assert_eq!(
        reader_reason_code(Some("InvalidPDFException"), false),
        "document-corrupt"
    );
    assert_eq!(
        reader_reason_code(Some("ResponseException"), true),
        "document-missing"
    );
    assert_eq!(reader_reason_code(Some("Error"), false), "unknown");
    assert_eq!(reader_reason_code(None, false), "unknown");
}

#[test]
fn keeps_the_raw_reader_failure_out_of_the_sentence() {
    assert_eq!(
        reader_failure_line(Some("InvalidPDFException"), false, &english()),
        english().with(
            "reader.failed",
            &[("message", &english().get("error.document-corrupt"))]
        )
    );
    assert!(
        !reader_failure_line(Some("InvalidPDFException"), false, &english())
            .contains("Invalid PDF structure")
    );
    assert_eq!(
        reader_failure_line(Some("Error"), false, &english()),
        english().with(
            "reader.failed",
            &[("message", &english().get("error.unknown"))]
        )
    );
}
