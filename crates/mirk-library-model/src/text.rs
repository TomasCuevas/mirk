//! Text folding shared by search and locale-sensitive ordering.
//!
//! The TypeScript modules use `String.prototype.normalize("NFD")` plus a combining-mark strip and
//! `localeCompare`. Standard Rust has neither, and this crate deliberately adds no dependency, so the
//! same decisions are expressed over the Latin letters both catalogues and real library names carry.

use std::cmp::Ordering;

/// Whether `ch` is a combining mark that NFD would separate from its base letter.
fn is_combining(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

/// The base letter an accented Latin character folds to for search, or `None` when it is not mapped.
fn folded_base(ch: char) -> Option<char> {
    let code = ch as u32;
    let base = match code {
        0x00C0..=0x00C5 | 0x00E0..=0x00E5 => 'a',
        0x00C7 | 0x00E7 => 'c',
        0x00C8..=0x00CB | 0x00E8..=0x00EB => 'e',
        0x00CC..=0x00CF | 0x00EC..=0x00EF => 'i',
        0x00D1 | 0x00F1 => 'n',
        0x00D2..=0x00D6 | 0x00F2..=0x00F6 => 'o',
        0x00D9..=0x00DC | 0x00F9..=0x00FC => 'u',
        0x00DD | 0x00FD | 0x00FF | 0x0178 => 'y',
        0x0100..=0x0105 => 'a',
        0x0106..=0x010D => 'c',
        0x010E..=0x0111 => 'd',
        0x0112..=0x011B => 'e',
        0x011C..=0x0123 => 'g',
        0x0124..=0x0127 => 'h',
        0x0128..=0x0131 => 'i',
        0x0134..=0x0135 => 'j',
        0x0136..=0x0138 => 'k',
        0x0139..=0x0142 => 'l',
        0x0143..=0x014B => 'n',
        0x014C..=0x0151 => 'o',
        0x0154..=0x0159 => 'r',
        0x015A..=0x0161 => 's',
        0x0162..=0x0167 => 't',
        0x0168..=0x0173 => 'u',
        0x0174..=0x0175 => 'w',
        0x0176..=0x0177 => 'y',
        0x0179..=0x017E => 'z',
        0x017F => 's',
        _ => return None,
    };
    Some(base)
}

/// Accent-folded, lowercased text for search: NFD marks removed, then case folded.
pub(crate) fn fold_for_search(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if is_combining(ch) {
            continue;
        }
        if let Some(base) = folded_base(ch) {
            out.push(base);
        } else {
            for lower in ch.to_lowercase() {
                if !is_combining(lower) {
                    out.push(lower);
                }
            }
        }
    }
    out
}

/// The comparison `localeCompare(..., locale)` makes for the two languages this build ships.
///
/// Primary weight compares base letters case- and accent-insensitively, so `Ávila` files before
/// `Borges` in Spanish too. Secondary weight keeps the accent, so an unaccented spelling sorts before
/// its accented twin; tertiary weight puts the lowercase spelling before the uppercase one.
pub(crate) fn locale_compare(left: &str, right: &str, _locale: &str) -> Ordering {
    let primary_left = fold_for_search(left);
    let primary_right = fold_for_search(right);
    let primary = primary_left.cmp(&primary_right);
    if primary != Ordering::Equal {
        return primary;
    }

    let secondary_left = left.to_lowercase();
    let secondary_right = right.to_lowercase();
    let secondary = secondary_left.cmp(&secondary_right);
    if secondary != Ordering::Equal {
        return secondary;
    }

    let tertiary_left = left.chars().map(|ch| (ch.is_uppercase(), ch));
    let tertiary_right = right.chars().map(|ch| (ch.is_uppercase(), ch));
    tertiary_left.cmp(tertiary_right)
}
