//! Keyboard navigation for the interface's option lists (T15).
//!
//! The selectors, the author combobox and the reader's zoom menu are the same widget in different
//! clothes: a list of options the reader can point at and, since T15, walk with the arrows. The rule
//! of where one arrow lands is kept here as a plain function so it can be tested without a window.

use gpui::KeyDownEvent;

/// What one keystroke means to an open option list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopoverKey {
    /// Walks the highlight one option up.
    Up,
    /// Walks the highlight one option down.
    Down,
    /// Chooses the highlighted option.
    Enter,
    /// Closes the list, choosing nothing.
    Escape,
    /// A key the list has no use for.
    None,
}

/// Reads a keystroke into the key an open option list answers.
///
/// Only the list's own keys count: a chord with a command modifier belongs to the rest of the
/// window, as it does for the reader's own keys.
pub fn popover_key(event: &KeyDownEvent) -> PopoverKey {
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return PopoverKey::None;
    }
    match event.keystroke.key.as_str() {
        "up" => PopoverKey::Up,
        "down" => PopoverKey::Down,
        "enter" => PopoverKey::Enter,
        "escape" => PopoverKey::Escape,
        _ => PopoverKey::None,
    }
}

/// Where the highlight lands after one arrow key on a list of `count` options.
///
/// A list with no options has nothing to highlight. Down from no highlight lands on the first
/// option and Up lands on the last; past either end the highlight stays on that end. A highlight
/// left over from a longer list clamps into the current one.
pub fn step(highlight: Option<usize>, count: usize, key: PopoverKey) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match (key, highlight) {
        (PopoverKey::Down, None) => Some(0),
        (PopoverKey::Down, Some(index)) => Some((index + 1).min(count - 1)),
        (PopoverKey::Up, None) => Some(count - 1),
        (PopoverKey::Up, Some(index)) => Some(index.min(count - 1).saturating_sub(1)),
        _ => highlight.map(|index| index.min(count - 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, Keystroke, Modifiers};

    fn pressed(key: &str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: key.to_string(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn reads_the_four_keys_a_list_answers_and_ignores_the_rest() {
        assert_eq!(popover_key(&pressed("up")), PopoverKey::Up);
        assert_eq!(popover_key(&pressed("down")), PopoverKey::Down);
        assert_eq!(popover_key(&pressed("enter")), PopoverKey::Enter);
        assert_eq!(popover_key(&pressed("escape")), PopoverKey::Escape);
        assert_eq!(popover_key(&pressed("a")), PopoverKey::None);
        assert_eq!(popover_key(&pressed("left")), PopoverKey::None);
    }

    #[test]
    fn a_command_chord_is_not_a_list_key() {
        let mut chord = pressed("down");
        chord.keystroke.modifiers.control = true;
        assert_eq!(popover_key(&chord), PopoverKey::None);
    }

    #[test]
    fn the_arrows_walk_the_options_and_stop_at_the_ends() {
        assert_eq!(step(None, 0, PopoverKey::Down), None);
        assert_eq!(step(None, 0, PopoverKey::Up), None);
        assert_eq!(step(None, 3, PopoverKey::Down), Some(0));
        assert_eq!(step(None, 3, PopoverKey::Up), Some(2));
        assert_eq!(step(Some(0), 3, PopoverKey::Down), Some(1));
        assert_eq!(step(Some(2), 3, PopoverKey::Down), Some(2));
        assert_eq!(step(Some(1), 3, PopoverKey::Up), Some(0));
        assert_eq!(step(Some(0), 3, PopoverKey::Up), Some(0));
        // A highlight left over from a longer list clamps into the current one.
        assert_eq!(step(Some(9), 3, PopoverKey::Down), Some(2));
        assert_eq!(step(Some(9), 3, PopoverKey::Up), Some(1));
        // Enter and Escape do not move the highlight.
        assert_eq!(step(Some(1), 3, PopoverKey::Enter), Some(1));
        assert_eq!(step(Some(1), 3, PopoverKey::Escape), Some(1));
        assert_eq!(step(None, 3, PopoverKey::None), None);
    }
}
