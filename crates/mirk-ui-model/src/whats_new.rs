//! The "What's new" catalogue: released versions, their approved change keys, and the pure
//! selection rules that decide which releases a reader sees after an update.

/// One published release and the i18n keys that word it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Release {
    pub version: &'static str,
    pub date_key: &'static str,
    pub change_keys: &'static [&'static str],
}

pub const RELEASES: &[Release] = &[
    Release {
        version: "0.8.2",
        date_key: "whatsNew.v0_8_2.date",
        change_keys: &[
            "whatsNew.v0_8_2.c1",
            "whatsNew.v0_8_2.c2",
            "whatsNew.v0_8_2.c3",
        ],
    },
    Release {
        version: "0.8.1",
        date_key: "whatsNew.v0_8_1.date",
        change_keys: &["whatsNew.v0_8_1.c1", "whatsNew.v0_8_1.c2"],
    },
    Release {
        version: "0.8.0",
        date_key: "whatsNew.v0_8_0.date",
        change_keys: &["whatsNew.v0_8_0.c1", "whatsNew.v0_8_0.c2"],
    },
    Release {
        version: "0.7.0",
        date_key: "whatsNew.v0_7_0.date",
        change_keys: &[
            "whatsNew.v0_7_0.c1",
            "whatsNew.v0_7_0.c2",
            "whatsNew.v0_7_0.c3",
            "whatsNew.v0_7_0.c4",
            "whatsNew.v0_7_0.c5",
            "whatsNew.v0_7_0.c6",
        ],
    },
    Release {
        version: "0.6.1",
        date_key: "whatsNew.v0_6_1.date",
        change_keys: &["whatsNew.v0_6_1.c1", "whatsNew.v0_6_1.c2"],
    },
    Release {
        version: "0.6.0",
        date_key: "whatsNew.v0_6_0.date",
        change_keys: &[
            "whatsNew.v0_6_0.c1",
            "whatsNew.v0_6_0.c2",
            "whatsNew.v0_6_0.c3",
            "whatsNew.v0_6_0.c4",
        ],
    },
    Release {
        version: "0.5.0",
        date_key: "whatsNew.v0_5_0.date",
        change_keys: &[
            "whatsNew.v0_5_0.c1",
            "whatsNew.v0_5_0.c2",
            "whatsNew.v0_5_0.c3",
        ],
    },
    Release {
        version: "0.4.0",
        date_key: "whatsNew.v0_4_0.date",
        change_keys: &[
            "whatsNew.v0_4_0.c1",
            "whatsNew.v0_4_0.c2",
            "whatsNew.v0_4_0.c3",
            "whatsNew.v0_4_0.c4",
            "whatsNew.v0_4_0.c5",
        ],
    },
    Release {
        version: "0.3.0",
        date_key: "whatsNew.v0_3_0.date",
        change_keys: &[
            "whatsNew.v0_3_0.c1",
            "whatsNew.v0_3_0.c2",
            "whatsNew.v0_3_0.c3",
            "whatsNew.v0_3_0.c4",
        ],
    },
    Release {
        version: "0.1.0",
        date_key: "whatsNew.v0_1_0.date",
        change_keys: &[
            "whatsNew.v0_1_0.c1",
            "whatsNew.v0_1_0.c2",
            "whatsNew.v0_1_0.c3",
            "whatsNew.v0_1_0.c4",
            "whatsNew.v0_1_0.c5",
        ],
    },
];

fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn releases_after(previous: &str, current: &str) -> Vec<&'static Release> {
    let Some(previous) = parse_version(previous) else {
        return Vec::new();
    };
    let Some(current) = parse_version(current) else {
        return Vec::new();
    };
    RELEASES
        .iter()
        .filter(|release| {
            parse_version(release.version)
                .is_some_and(|version| version > previous && version <= current)
        })
        .collect()
}

pub fn all_up_to(current: &str) -> Vec<&'static Release> {
    let Some(current) = parse_version(current) else {
        return Vec::new();
    };
    RELEASES
        .iter()
        .filter(|release| parse_version(release.version).is_some_and(|version| version <= current))
        .collect()
}

pub fn should_show(
    previous: Option<&str>,
    current: &str,
    has_existing_data: bool,
) -> Option<Vec<&'static Release>> {
    parse_version(current)?;
    let releases = match previous {
        Some(previous) => releases_after(previous, current),
        None if has_existing_data => all_up_to(current),
        None => return None,
    };
    if releases.is_empty() {
        None
    } else {
        Some(releases)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(releases: &[&'static Release]) -> Vec<&'static str> {
        releases.iter().map(|release| release.version).collect()
    }

    #[test]
    fn multi_hop_update_lists_every_intermediate_release_newest_first() {
        let selected = should_show(Some("0.2.0"), "0.6.0", false).expect("an upgrade shows");
        assert_eq!(
            versions(&selected),
            vec!["0.6.0", "0.5.0", "0.4.0", "0.3.0"]
        );
        assert_eq!(
            versions(&releases_after("0.2.0", "0.6.0")),
            vec!["0.6.0", "0.5.0", "0.4.0", "0.3.0"]
        );
    }

    #[test]
    fn single_patch_update_shows_only_the_new_release() {
        let selected = should_show(Some("0.6.1"), "0.7.0", false).expect("an upgrade shows");
        assert_eq!(versions(&selected), vec!["0.7.0"]);
        assert_eq!(versions(&releases_after("0.6.1", "0.7.0")), vec!["0.7.0"]);
    }

    #[test]
    fn same_or_older_current_version_shows_nothing() {
        assert_eq!(should_show(Some("0.7.0"), "0.7.0", true), None);
        assert_eq!(should_show(Some("0.7.0"), "0.6.1", true), None);
        assert_eq!(should_show(Some("0.8.0"), "0.7.0", true), None);
    }

    #[test]
    fn legacy_existing_data_without_previous_version_shows_everything() {
        let selected = should_show(None, "0.8.2", true).expect("existing data shows all");
        assert_eq!(
            versions(&selected),
            vec![
                "0.8.2", "0.8.1", "0.8.0", "0.7.0", "0.6.1", "0.6.0", "0.5.0", "0.4.0", "0.3.0",
                "0.1.0"
            ]
        );
        assert_eq!(selected, all_up_to("0.8.2"));
    }

    #[test]
    fn fresh_install_without_data_shows_nothing() {
        assert_eq!(should_show(None, "0.7.0", false), None);
    }

    #[test]
    fn unknown_previous_version_between_entries_returns_the_newer_ones() {
        let selected = should_show(Some("0.5.5"), "0.7.0", false).expect("an upgrade shows");
        assert_eq!(versions(&selected), vec!["0.7.0", "0.6.1", "0.6.0"]);
    }

    #[test]
    fn invalid_current_or_previous_version_shows_nothing() {
        assert_eq!(should_show(Some("0.6.0"), "not-a-version", true), None);
        assert_eq!(should_show(None, "", true), None);
        assert_eq!(should_show(Some("v0.6.0"), "0.7.0", true), None);
        assert_eq!(should_show(Some("0.6"), "0.7.0", true), None);
    }

    #[test]
    fn the_running_version_has_an_entry_for_the_update_modal() {
        let current = env!("CARGO_PKG_VERSION");
        assert!(
            RELEASES.iter().any(|release| release.version == current),
            "releasing {current} requires an entry in RELEASES and its whatsNew.* keys so the update modal explains what changed"
        );
    }

    #[test]
    fn catalog_covers_published_versions_in_strict_descending_semver_order() {
        assert_eq!(
            versions(&RELEASES.iter().collect::<Vec<_>>()),
            vec![
                "0.8.2", "0.8.1", "0.8.0", "0.7.0", "0.6.1", "0.6.0", "0.5.0", "0.4.0", "0.3.0",
                "0.1.0"
            ]
        );
        let parsed: Vec<_> = RELEASES
            .iter()
            .map(|release| parse_version(release.version).expect("valid semver"))
            .collect();
        for pair in parsed.windows(2) {
            assert!(
                pair[0] > pair[1],
                "catalog must be strictly descending: {:?}",
                parsed
            );
        }
        for release in RELEASES {
            assert!(
                mirk_i18n::is_listed(release.date_key),
                "date key belongs to the catalogue: {}",
                release.date_key
            );
            assert!(
                !release.change_keys.is_empty(),
                "{} must name its approved changes",
                release.version
            );
            assert!(
                release
                    .change_keys
                    .iter()
                    .all(|key| mirk_i18n::is_listed(key)),
                "every change key belongs to the catalogue"
            );
        }
    }
}
