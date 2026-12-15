//! Single-line typing for the interface's own fields.
//!
//! GPUI ships no text field widget: a field is an element that takes focus and reads keystrokes. The
//! rule of what one keystroke means is kept as a plain function so it can be tested without a window —
//! the same reason every other decision in this shell lives outside the view.

use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, IntoElement, KeyDownEvent, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use crate::theme;

/// What one keystroke means for a single-line field.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FieldKey {
    /// The text the keystroke types.
    Insert(String),
    /// Removes the character before the caret.
    Backspace,
    /// Moves to the next field or commits the one the reader is in.
    Enter,
    /// Dismisses what the field's screen opened.
    Escape,
    /// Walks a list the field offers upwards.
    Up,
    /// Walks a list the field offers downwards.
    Down,
    /// A key the field has no use for.
    None,
}

/// Reads a keystroke into the action a single-line field understands.
///
/// A printable character arrives as `key_char`; a chord with a command modifier is not typing, except
/// where the platform says the character wins (AltGr types `@` and the like on layouts that need it).
pub fn field_key(event: &KeyDownEvent) -> FieldKey {
    match event.keystroke.key.as_str() {
        "backspace" => return FieldKey::Backspace,
        "enter" => return FieldKey::Enter,
        "escape" => return FieldKey::Escape,
        "up" => return FieldKey::Up,
        "down" => return FieldKey::Down,
        _ => {}
    }
    let modifiers = event.keystroke.modifiers;
    let typing = if event.prefer_character_input {
        !modifiers.platform
    } else {
        !modifiers.control && !modifiers.alt && !modifiers.platform
    };
    match event.keystroke.key_char.as_deref() {
        Some(text) if typing && !text.is_empty() => FieldKey::Insert(text.to_string()),
        _ => FieldKey::None,
    }
}

/// Applies one keystroke to a field's text, returning whether the text changed.
pub fn apply_field_key(text: &mut String, key: &FieldKey) -> bool {
    match key {
        FieldKey::Insert(value) => {
            text.push_str(value);
            true
        }
        FieldKey::Backspace => text.pop().is_some(),
        _ => false,
    }
}

/// What a field's screen does with one keystroke.
pub type FieldKeyAction = Rc<dyn Fn(FieldKey, &mut Window, &mut App)>;

/// What clicking into a field does: focus it, and whatever else the screen wants (opening a list).
pub type FieldFocusAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// Renders one single-line field: a focusable box that shows the value or its placeholder.
///
/// Clicking into it calls `on_focus`, where the caller moves focus with `window.focus`; a keystroke
/// arrives already read into a [`FieldKey`] so the screen decides what each key means.
pub fn render_field(
    id: SharedString,
    value: &str,
    placeholder: Option<&str>,
    aria_label: SharedString,
    focus: &FocusHandle,
    focused: bool,
    on_focus: FieldFocusAction,
    on_key: FieldKeyAction,
) -> Stateful<gpui::Div> {
    let content: AnyElement = if value.is_empty() {
        match placeholder {
            Some(text) => div()
                .text_color(theme::fg_subtle())
                .child(SharedString::from(text.to_string()))
                .into_any_element(),
            None => div().into_any_element(),
        }
    } else {
        div()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(SharedString::from(value.to_string()))
            .into_any_element()
    };

    div()
        .id(id)
        .track_focus(focus)
        .flex()
        .items_center()
        .w_full()
        .min_w(px(0.0))
        .h(px(40.0))
        .px(px(8.8))
        .border_1()
        .border_color(if focused {
            theme::line_focus()
        } else {
            theme::line_strong()
        })
        .rounded(theme::r_sm())
        .bg(theme::field_bg())
        .text_size(theme::text_sm())
        .text_color(theme::fg())
        .overflow_hidden()
        .cursor_text()
        .aria_label(aria_label)
        .on_click(move |_event, window, cx| on_focus(window, cx))
        .on_key_down(move |event, window, cx| on_key(field_key(event), window, cx))
        .child(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, Keystroke, Modifiers};

    fn pressed(key: &str, key_char: Option<&str>) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: key.to_string(),
                key_char: key_char.map(str::to_string),
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn reads_the_characters_the_reader_types() {
        assert_eq!(field_key(&pressed("a", Some("a"))), FieldKey::Insert("a".into()));
        assert_eq!(field_key(&pressed("space", Some(" "))), FieldKey::Insert(" ".into()));
        assert_eq!(field_key(&pressed("e", Some("é"))), FieldKey::Insert("é".into()));
    }

    #[test]
    fn reads_the_keys_a_field_answers_and_ignores_the_rest() {
        assert_eq!(field_key(&pressed("backspace", None)), FieldKey::Backspace);
        assert_eq!(field_key(&pressed("enter", None)), FieldKey::Enter);
        assert_eq!(field_key(&pressed("escape", None)), FieldKey::Escape);
        assert_eq!(field_key(&pressed("up", None)), FieldKey::Up);
        assert_eq!(field_key(&pressed("down", None)), FieldKey::Down);
        assert_eq!(field_key(&pressed("tab", None)), FieldKey::None);
    }

    #[test]
    fn a_command_chord_is_not_typing() {
        let mut chord = pressed("v", Some("v"));
        chord.keystroke.modifiers.control = true;
        assert_eq!(field_key(&chord), FieldKey::None);

        let mut alt_gr = pressed("q", Some("@"));
        alt_gr.keystroke.modifiers.control = true;
        alt_gr.keystroke.modifiers.alt = true;
        alt_gr.prefer_character_input = true;
        assert_eq!(field_key(&alt_gr), FieldKey::Insert("@".into()));
    }

    #[test]
    fn appends_and_removes_whole_characters() {
        let mut text = String::from("abc");
        assert!(apply_field_key(&mut text, &FieldKey::Insert("d".into())));
        assert_eq!(text, "abcd");
        assert!(apply_field_key(&mut text, &FieldKey::Backspace));
        assert_eq!(text, "abc");
        // A multibyte character is one character, never half of one.
        text.push('ñ');
        assert!(apply_field_key(&mut text, &FieldKey::Backspace));
        assert_eq!(text, "abc");
        // Other keys leave the text alone, and an empty field stays empty.
        assert!(!apply_field_key(&mut text, &FieldKey::Enter));
        assert_eq!(text, "abc");
        let mut empty = String::new();
        assert!(!apply_field_key(&mut empty, &FieldKey::Backspace));
        assert!(empty.is_empty());
    }
}
