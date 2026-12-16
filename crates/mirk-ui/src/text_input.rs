//! Single-line text fields for the interface's own screens (T7, T15).
//!
//! GPUI 0.3 ships no text field widget, so this module is the shell's: a focusable box that draws the
//! text with its caret, its selection and any input-method composition, measures a pointer position
//! into a caret offset, and reads keystrokes and clipboard chords into editing commands. The rules —
//! what one keystroke does to a field's text, caret and selection, how a pointer drag selects, how a
//! UTF-16 range maps to the field's bytes, how far the text scrolls to keep the caret in view — are
//! plain functions over [`FieldState`] so they are tested without a window, the same reason every
//! other decision in this shell lives outside the view.
//!
//! Each field installs a [`FieldInput`] entity as GPUI's text-input handler (`window.handle_input`),
//! which is the only path an input method's pre-edit and commits reach; the entity borrows the screen's
//! own text through [`FieldLink`] rather than keeping a copy, because the screen that filters, saves
//! and draws the text stays the one owner of it.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    div, fill, point, prelude::*, px, relative, size, App, Bounds, ClipboardItem, Context,
    DispatchPhase, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, GlobalElementId, InspectorElementId, KeyDownEvent, LayoutId, MouseButton,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Stateful,
    Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window,
};

use crate::actions::AppValueAction;
use crate::theme;

/// What one keystroke means for a single-line field.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FieldKey {
    /// The text the keystroke types.
    Insert(String),
    /// Removes the character before the caret.
    Backspace,
    /// Removes the character after the caret.
    Delete,
    /// Moves the caret one character left.
    Left,
    /// Moves the caret one character right.
    Right,
    /// Extends the selection one character left.
    SelectLeft,
    /// Extends the selection one character right.
    SelectRight,
    /// Moves the caret to the start of the field.
    Home,
    /// Moves the caret to the end of the field.
    End,
    /// Extends the selection to the start of the field.
    SelectHome,
    /// Extends the selection to the end of the field.
    SelectEnd,
    /// Selects the whole field.
    SelectAll,
    /// Copies the selection to the clipboard.
    Copy,
    /// Copies the selection to the clipboard and removes it.
    Cut,
    /// Inserts what the clipboard holds.
    Paste,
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
/// A chord with the platform's command modifier is Copy, Cut, Paste or Select all, never typing; the
/// named editing keys carry whether Shift was held, so Shift and an arrow extends the selection. Any
/// other printable character arrives as `key_char`, except where the platform says the character wins
/// (AltGr types `@` and the like on layouts that need it).
pub fn field_key(event: &KeyDownEvent) -> FieldKey {
    let modifiers = event.keystroke.modifiers;
    let command = (modifiers.control || modifiers.platform)
        && !modifiers.alt
        && !event.prefer_character_input;
    if command {
        return match event.keystroke.key.as_str() {
            "a" => FieldKey::SelectAll,
            "c" => FieldKey::Copy,
            "x" => FieldKey::Cut,
            "v" => FieldKey::Paste,
            _ => FieldKey::None,
        };
    }
    match event.keystroke.key.as_str() {
        "backspace" => return FieldKey::Backspace,
        "delete" => return FieldKey::Delete,
        "enter" => return FieldKey::Enter,
        "escape" => return FieldKey::Escape,
        "up" => return FieldKey::Up,
        "down" => return FieldKey::Down,
        "left" => {
            return if event.keystroke.modifiers.shift {
                FieldKey::SelectLeft
            } else {
                FieldKey::Left
            };
        }
        "right" => {
            return if event.keystroke.modifiers.shift {
                FieldKey::SelectRight
            } else {
                FieldKey::Right
            };
        }
        "home" => {
            return if event.keystroke.modifiers.shift {
                FieldKey::SelectHome
            } else {
                FieldKey::Home
            };
        }
        "end" => {
            return if event.keystroke.modifiers.shift {
                FieldKey::SelectEnd
            } else {
                FieldKey::End
            };
        }
        _ => {}
    }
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

/// Applies one keystroke's own effect to a field, returning whether the text changed.
///
/// The clipboard keys need the application's clipboard: [`apply_key`] routes them, this does not.
pub fn apply_field_key(text: &mut String, edit: &mut FieldState, key: &FieldKey) -> bool {
    edit.apply(text, key)
}

/// Which text one field accepts besides the single-line rule every field obeys.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FieldFilter {
    /// Any printable text, flattened to one line.
    #[default]
    Text,
    /// ASCII digits only, as a page field takes.
    Digits,
}

/// The text one single-line field can hold and draw: a newline or a tab becomes a space and other
/// control characters are dropped.
pub fn one_line(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

impl FieldFilter {
    /// What this field keeps of one insertion, or `None` when nothing is left of it.
    ///
    /// Every field is single-line: a newline or a tab becomes a space and other control characters
    /// are dropped, so the text a field holds can always be shaped and drawn on one line.
    pub fn keep(self, value: &str) -> Option<String> {
        let kept: String = match self {
            FieldFilter::Text => one_line(value),
            FieldFilter::Digits => value.chars().filter(char::is_ascii_digit).collect(),
        };
        (!kept.is_empty()).then_some(kept)
    }
}

/// Where one field's caret, selection and composition stand inside its text.
///
/// Every offset is a byte offset into the text and is snapped to a character boundary before use,
/// so a state kept across a text change can never land the caret inside a character or past the
/// end. `selected` always runs from its start to its end; `reversed` says the caret is at the start
/// (the selection was dragged or extended backwards) instead of the end.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FieldState {
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    selecting: bool,
    filter: FieldFilter,
}

impl Default for FieldState {
    fn default() -> Self {
        Self::new()
    }
}

impl FieldState {
    /// A field that takes any single-line text, its caret at the start.
    pub fn new() -> Self {
        Self {
            selected: 0..0,
            reversed: false,
            marked: None,
            selecting: false,
            filter: FieldFilter::Text,
        }
    }

    /// A field that takes ASCII digits only, its caret at the start.
    pub fn digits() -> Self {
        Self {
            filter: FieldFilter::Digits,
            ..Self::new()
        }
    }

    /// The selection's byte range, the caret being one of its two ends.
    pub fn selection(&self) -> Range<usize> {
        self.selected.clone()
    }

    /// Whether the caret is at the selection's start rather than its end.
    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    /// The caret's byte offset: the end of the selection the text would be typed at.
    pub fn caret(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    /// The range an input method is composing, when one is.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Whether the pointer went down in this field and has not come back up yet.
    pub fn is_selecting(&self) -> bool {
        self.selecting
    }

    /// Forgets the caret, the selection and any composition, keeping the field's filter.
    pub fn reset(&mut self) {
        *self = Self {
            filter: self.filter,
            ..Self::new()
        };
    }

    /// Puts the caret at the end of `text`, as a field filled in by the screen starts.
    pub fn jump_to_end(&mut self, text: &str) {
        self.selected = text.len()..text.len();
        self.reversed = false;
        self.marked = None;
        self.selecting = false;
    }

    /// Places the caret at `offset`, dropping any selection.
    pub fn place(&mut self, text: &str, offset: usize) {
        let offset = snap(text, offset);
        self.selected = offset..offset;
        self.reversed = false;
        self.marked = None;
    }

    /// Moves the caret to `offset`, keeping the selection's anchor, as Shift and a drag do.
    pub fn extend_to(&mut self, text: &str, offset: usize) {
        self.normalize(text);
        let anchor = if self.reversed {
            self.selected.end
        } else {
            self.selected.start
        };
        let caret = snap(text, offset);
        if caret < anchor {
            self.selected = caret..anchor;
            self.reversed = true;
        } else {
            self.selected = anchor..caret;
            self.reversed = false;
        }
        self.marked = None;
    }

    /// The pointer went down at `offset`; `extend` keeps the anchor, as Shift does.
    pub fn pointer_down(&mut self, text: &str, offset: usize, extend: bool) {
        self.selecting = true;
        if extend {
            self.extend_to(text, offset);
        } else {
            self.place(text, offset);
        }
    }

    /// The pointer moved to `offset` with the button held, extending the selection it started.
    pub fn pointer_drag(&mut self, text: &str, offset: usize) {
        if self.selecting {
            self.extend_to(text, offset);
        }
    }

    /// The pointer was released: the selection stops following it.
    pub fn pointer_up(&mut self) {
        self.selecting = false;
    }

    /// Applies one pointer gesture the widget measured to the field's caret and selection.
    pub fn pointer(&mut self, text: &str, pointer: &FieldPointer) {
        match pointer {
            FieldPointer::Down { offset, extend } => self.pointer_down(text, *offset, *extend),
            FieldPointer::Drag { offset } => self.pointer_drag(text, *offset),
            FieldPointer::Up => self.pointer_up(),
        }
    }

    /// Moves the caret one character left, or to the start of a selection, dropping the selection.
    pub fn move_left(&mut self, text: &str) {
        self.normalize(text);
        let caret = if self.selected.is_empty() {
            previous_boundary(text, self.caret())
        } else {
            self.selected.start
        };
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
    }

    /// Moves the caret one character right, or to the end of a selection, dropping the selection.
    pub fn move_right(&mut self, text: &str) {
        self.normalize(text);
        let caret = if self.selected.is_empty() {
            next_boundary(text, self.caret())
        } else {
            self.selected.end
        };
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
    }

    /// Extends the selection one character left.
    pub fn select_left(&mut self, text: &str) {
        self.normalize(text);
        let caret = previous_boundary(text, self.caret());
        self.extend_to(text, caret);
    }

    /// Extends the selection one character right.
    pub fn select_right(&mut self, text: &str) {
        self.normalize(text);
        let caret = next_boundary(text, self.caret());
        self.extend_to(text, caret);
    }

    /// Moves the caret to the start, dropping any selection.
    pub fn home(&mut self) {
        self.selected = 0..0;
        self.reversed = false;
        self.marked = None;
    }

    /// Moves the caret to the end, dropping any selection.
    pub fn end(&mut self, text: &str) {
        self.selected = text.len()..text.len();
        self.reversed = false;
        self.marked = None;
    }

    /// Extends the selection to the start.
    pub fn select_home(&mut self, text: &str) {
        self.extend_to(text, 0);
    }

    /// Extends the selection to the end.
    pub fn select_end(&mut self, text: &str) {
        self.extend_to(text, text.len());
    }

    /// Selects the whole text.
    pub fn select_all(&mut self, text: &str) {
        self.selected = 0..text.len();
        self.reversed = false;
        self.marked = None;
    }

    /// Replaces the selection (or the composition in progress) with `value`, keeping what the
    /// field's filter accepts, and leaves the caret after it.
    ///
    /// Returns whether the text changed; an insertion the filter keeps nothing of changes nothing.
    pub fn insert(&mut self, text: &mut String, value: &str) -> bool {
        self.normalize(text);
        let Some(kept) = self.filter.keep(value) else {
            return false;
        };
        let range = self.marked.take().unwrap_or_else(|| self.selected.clone());
        let caret = range.start + kept.len();
        text.replace_range(range, &kept);
        self.selected = caret..caret;
        self.reversed = false;
        true
    }

    /// Removes the selection, or the character before the caret when there is none.
    pub fn backspace(&mut self, text: &mut String) -> bool {
        self.normalize(text);
        if !self.selected.is_empty() {
            let start = self.selected.start;
            text.replace_range(self.selected.clone(), "");
            self.selected = start..start;
            self.reversed = false;
            self.marked = None;
            return true;
        }
        let caret = self.caret();
        let previous = previous_boundary(text, caret);
        if previous == caret {
            return false;
        }
        text.replace_range(previous..caret, "");
        self.selected = previous..previous;
        self.reversed = false;
        self.marked = None;
        true
    }

    /// Removes the selection, or the character after the caret when there is none.
    pub fn delete(&mut self, text: &mut String) -> bool {
        self.normalize(text);
        if !self.selected.is_empty() {
            let start = self.selected.start;
            text.replace_range(self.selected.clone(), "");
            self.selected = start..start;
            self.reversed = false;
            self.marked = None;
            return true;
        }
        let caret = self.caret();
        let next = next_boundary(text, caret);
        if next == caret {
            return false;
        }
        text.replace_range(caret..next, "");
        self.selected = caret..caret;
        self.reversed = false;
        self.marked = None;
        true
    }

    /// What Copy puts on the clipboard: the selected text, when there is one.
    pub fn copy(&self, text: &str) -> Option<String> {
        let mut edit = self.clone();
        edit.normalize(text);
        (!edit.selected.is_empty()).then(|| text[edit.selected].to_string())
    }

    /// What Cut puts on the clipboard: the selected text, which it also removes.
    pub fn cut(&mut self, text: &mut String) -> Option<String> {
        let copied = self.copy(text)?;
        self.normalize(text);
        let start = self.selected.start;
        text.replace_range(self.selected.clone(), "");
        self.selected = start..start;
        self.reversed = false;
        self.marked = None;
        Some(copied)
    }

    /// Inserts what the clipboard holds in place of the selection, flattened to the field's rule.
    pub fn paste(&mut self, text: &mut String, clipboard: &str) -> bool {
        self.insert(text, clipboard)
    }

    /// Applies one keystroke's own effect to a field, returning whether the text changed.
    ///
    /// The clipboard keys need the application's clipboard and do nothing here; a caller that wants
    /// them routes them through [`handle_clipboard_key`].
    pub fn apply(&mut self, text: &mut String, key: &FieldKey) -> bool {
        match key {
            FieldKey::Insert(value) => self.insert(text, value),
            FieldKey::Backspace => self.backspace(text),
            FieldKey::Delete => self.delete(text),
            FieldKey::Left => {
                self.move_left(text);
                false
            }
            FieldKey::Right => {
                self.move_right(text);
                false
            }
            FieldKey::SelectLeft => {
                self.select_left(text);
                false
            }
            FieldKey::SelectRight => {
                self.select_right(text);
                false
            }
            FieldKey::Home => {
                self.home();
                false
            }
            FieldKey::End => {
                self.end(text);
                false
            }
            FieldKey::SelectHome => {
                self.select_home(text);
                false
            }
            FieldKey::SelectEnd => {
                self.select_end(text);
                false
            }
            FieldKey::SelectAll => {
                self.select_all(text);
                false
            }
            FieldKey::Copy
            | FieldKey::Cut
            | FieldKey::Paste
            | FieldKey::Enter
            | FieldKey::Escape
            | FieldKey::Up
            | FieldKey::Down
            | FieldKey::None => false,
        }
    }

    /// Applies one edit the platform's text input asked for, in UTF-8 byte ranges.
    pub fn apply_ime(&mut self, text: &mut String, op: &FieldImeOp) {
        match op {
            FieldImeOp::Replace {
                range,
                text: new_text,
            } => {
                self.normalize(text);
                let range = self.resolve_range(text, range.as_ref());
                let kept = self.filter.keep(new_text);
                if !new_text.is_empty() && kept.is_none() {
                    return;
                }
                let replacement = kept.as_deref().unwrap_or_default();
                let caret = range.start + replacement.len();
                text.replace_range(range, replacement);
                self.selected = caret..caret;
                self.reversed = false;
                self.marked = None;
            }
            FieldImeOp::Compose {
                range,
                text: new_text,
                selected,
            } => {
                self.normalize(text);
                let range = self.resolve_range(text, range.as_ref());
                let kept = self.filter.keep(new_text);
                if !new_text.is_empty() && kept.is_none() {
                    self.marked = None;
                    return;
                }
                let replacement = kept.as_deref().unwrap_or_default();
                let start = range.start;
                let end = start + replacement.len();
                text.replace_range(range, replacement);
                self.marked = (!replacement.is_empty()).then_some(start..end);
                self.selected = match selected {
                    Some(selected) if !replacement.is_empty() => {
                        let from = selected.start.min(selected.end);
                        let to = selected.start.max(selected.end);
                        start + snap(replacement, from)..start + snap(replacement, to)
                    }
                    _ => end..end,
                };
                self.reversed = false;
            }
            FieldImeOp::Unmark => self.marked = None,
            FieldImeOp::Select(range) => {
                self.normalize(text);
                let from = snap(text, range.start.min(range.end));
                let to = snap(text, range.start.max(range.end));
                self.selected = from..to;
                self.reversed = false;
            }
        }
    }

    /// Clamps one incoming range and falls back to the composition, then the selection.
    fn resolve_range(&mut self, text: &str, range: Option<&Range<usize>>) -> Range<usize> {
        match range {
            Some(range) => {
                let from = snap(text, range.start.min(range.end));
                let to = snap(text, range.start.max(range.end));
                from..to
            }
            None => self.marked.take().unwrap_or_else(|| self.selected.clone()),
        }
    }

    /// Clamps the selection and the composition into `text` and onto its character boundaries.
    fn normalize(&mut self, text: &str) {
        let from = snap(text, self.selected.start.min(self.selected.end));
        let to = snap(text, self.selected.start.max(self.selected.end));
        self.selected = from..to;
        self.marked = self
            .marked
            .take()
            .map(|range| snap(text, range.start)..snap(text, range.end));
    }
}

/// One edit the platform's text input asks for, in UTF-8 byte ranges of the field's text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FieldImeOp {
    /// Replaces a range with committed text, or the selection when `range` is `None`.
    Replace {
        range: Option<Range<usize>>,
        text: String,
    },
    /// Replaces a range with composing text and marks it, as an input method's pre-edit does;
    /// `selected` is the range inside the inserted text the composer selected, when it says.
    Compose {
        range: Option<Range<usize>>,
        text: String,
        selected: Option<Range<usize>>,
    },
    /// Drops the composing mark.
    Unmark,
    /// Places the selection, as a native text service asks.
    Select(Range<usize>),
}

/// One field's text, caret and selection, as its input handler reads them.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FieldSnapshot {
    /// What the field holds.
    pub text: String,
    /// Where its caret and selection stand.
    pub edit: FieldState,
}

/// How a field's input handler reaches the screen that owns the field's text.
///
/// The text of a field belongs to the screen that filters, saves and draws it, so the entity GPUI
/// talks to for text input borrows it through these two callbacks rather than keeping a copy.
pub struct FieldLink {
    /// Reads the field as it stands now.
    pub read: Rc<dyn Fn(&App) -> FieldSnapshot>,
    /// Applies one platform text-input edit to the screen's field and asks it to redraw.
    pub apply: AppValueAction<FieldImeOp>,
}

/// Routes one keystroke through a field when it is a clipboard key, using the application's
/// clipboard, and returns whether it was one.
///
/// Copy with nothing selected puts nothing on the clipboard, Cut with nothing selected removes
/// nothing, and Paste with an empty clipboard changes nothing; all three still consume the key.
pub fn handle_clipboard_key(
    text: &mut String,
    edit: &mut FieldState,
    key: &FieldKey,
    cx: &mut App,
) -> bool {
    match key {
        FieldKey::Copy => {
            if let Some(copied) = edit.copy(text) {
                cx.write_to_clipboard(ClipboardItem::new_string(copied));
            }
            true
        }
        FieldKey::Cut => {
            if let Some(cut) = edit.cut(text) {
                cx.write_to_clipboard(ClipboardItem::new_string(cut));
            }
            true
        }
        FieldKey::Paste => {
            if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                edit.paste(text, &pasted);
            }
            true
        }
        _ => false,
    }
}

/// The UTF-16 offset in `text` of one of its UTF-8 byte offsets, clamped into range.
///
pub fn offset_to_utf16(text: &str, offset: usize) -> usize {
    let offset = snap(text, offset);
    text[..offset].chars().map(char::len_utf16).sum()
}

/// The UTF-8 byte offset in `text` of one of its UTF-16 offsets, clamped into range and snapped
/// to a character boundary.
///
pub fn offset_from_utf16(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (index, c) in text.char_indices() {
        if utf16 >= offset {
            return index;
        }
        if utf16 + c.len_utf16() > offset {
            return index;
        }
        utf16 += c.len_utf16();
    }
    text.len()
}

/// How far a field's text shifts left so the caret stays inside its width.
///
/// Zero while the text fits or the caret is at the start; otherwise the smallest shift that keeps
/// the caret within `viewport`, never past the end of `text_width`.
///
pub fn scroll_for_caret(caret_x: f32, viewport: f32, text_width: f32, caret_width: f32) -> f32 {
    let furthest = (text_width - viewport).max(0.0);
    (caret_x + caret_width - viewport).clamp(0.0, furthest)
}

/// Clamps one byte offset into `text` and onto one of its character boundaries.
fn snap(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The byte offset of the character before `offset`.
fn previous_boundary(text: &str, offset: usize) -> usize {
    let offset = snap(text, offset);
    text[..offset]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

/// The byte offset just past the character at `offset`.
fn next_boundary(text: &str, offset: usize) -> usize {
    let offset = snap(text, offset);
    match text[offset..].chars().next() {
        Some(c) => offset + c.len_utf8(),
        None => offset,
    }
}

/// What a field's screen does with one keystroke.
pub type FieldKeyAction = Rc<dyn Fn(FieldKey, &mut Window, &mut App)>;

/// What clicking into a field does: focus it, and whatever else the screen wants (opening a list).
pub type FieldFocusAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the pointer did inside one field, already measured into a byte offset of its text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FieldPointer {
    /// Pressed the pointer at an offset; `extend` keeps the selection's anchor, as Shift does.
    Down {
        /// The byte offset of the character nearest the press.
        offset: usize,
        /// Whether Shift was held, so the press extends the selection instead of placing the caret.
        extend: bool,
    },
    /// Dragged with the button held to an offset.
    Drag {
        /// The byte offset of the character nearest the pointer.
        offset: usize,
    },
    /// Released the button.
    Up,
}

/// What the pointer does inside one field.
pub type FieldPointerAction = Rc<dyn Fn(FieldPointer, &mut Window, &mut App)>;

/// How a field draws: the standard form box or the reader bar's compact one (S2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldLook {
    /// The standard 40 px field every form draws.
    Standard,
    /// The reader bar's 26 px page field, which keeps the bar's own measurements.
    Compact,
}

/// The width of the caret a focused field draws, in logical pixels.
const CARET_WIDTH: f32 = 1.6;

/// The entity GPUI's text-input adapter talks to, one per field (T15).
///
/// The text of a field belongs to the screen that filters, saves and draws it, so this entity keeps
/// only what the widget itself needs: how to reach that state, the field's focus handle, and where
/// the text was last painted — which is what turns a pointer position into a caret offset.
pub struct FieldInput {
    link: FieldLink,
    focus: FocusHandle,
    last_line: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    last_scroll: Pixels,
}

impl FieldInput {
    /// Builds a field's input handler over the callbacks that reach its screen's own state.
    pub fn new(link: FieldLink, focus: FocusHandle) -> Self {
        Self {
            link,
            focus,
            last_line: None,
            last_bounds: None,
            last_scroll: px(0.0),
        }
    }

    /// Reads the field as the screen holds it now.
    fn snapshot(&self, cx: &App) -> FieldSnapshot {
        (self.link.read)(cx)
    }

    /// Whether the pointer is dragging a selection in this field.
    fn is_dragging(&self, cx: &App) -> bool {
        self.snapshot(cx).edit.is_selecting()
    }

    /// The caret offset of the character nearest one point of the window.
    fn offset_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(line), Some(bounds)) = (self.last_line.as_ref(), self.last_bounds.as_ref())
        else {
            return 0;
        };
        line.closest_index_for_x(position.x - bounds.left() + self.last_scroll)
    }

    /// Records where the field painted, so a press can be measured against the text it shows.
    fn record_paint(&mut self, line: ShapedLine, bounds: Bounds<Pixels>, scroll: Pixels) {
        self.last_line = Some(line);
        self.last_bounds = Some(bounds);
        self.last_scroll = scroll;
    }
}

impl EntityInputHandler for FieldInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let snapshot = self.snapshot(cx);
        let from = offset_from_utf16(&snapshot.text, range_utf16.start);
        let to = offset_from_utf16(&snapshot.text, range_utf16.end).max(from);
        *adjusted_range =
            Some(offset_to_utf16(&snapshot.text, from)..offset_to_utf16(&snapshot.text, to));
        Some(snapshot.text[from..to].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let snapshot = self.snapshot(cx);
        let selection = snapshot.edit.selection();
        Some(UTF16Selection {
            range: offset_to_utf16(&snapshot.text, selection.start)
                ..offset_to_utf16(&snapshot.text, selection.end),
            reversed: snapshot.edit.is_reversed(),
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let snapshot = (self.link.read)(cx);
        let marked = snapshot.edit.marked()?;
        Some(
            offset_to_utf16(&snapshot.text, marked.start)
                ..offset_to_utf16(&snapshot.text, marked.end),
        )
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.link.apply)(FieldImeOp::Unmark, cx);
        window.notify_text_input_changed(&self.focus);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.snapshot(cx);
        let range = range_utf16.map(|range| {
            let from = offset_from_utf16(&snapshot.text, range.start);
            let to = offset_from_utf16(&snapshot.text, range.end).max(from);
            from..to
        });
        (self.link.apply)(
            FieldImeOp::Replace {
                range,
                text: new_text.to_string(),
            },
            cx,
        );
        window.notify_text_input_changed(&self.focus);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.snapshot(cx);
        let range = range_utf16.map(|range| {
            let from = offset_from_utf16(&snapshot.text, range.start);
            let to = offset_from_utf16(&snapshot.text, range.end).max(from);
            from..to
        });
        let selected = new_selected_range.map(|range| {
            let from = offset_from_utf16(new_text, range.start);
            let to = offset_from_utf16(new_text, range.end).max(from);
            from..to
        });
        (self.link.apply)(
            FieldImeOp::Compose {
                range,
                text: new_text.to_string(),
                selected,
            },
            cx,
        );
        window.notify_text_input_changed(&self.focus);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let snapshot = self.snapshot(cx);
        let line = self.last_line.as_ref()?;
        if line.text != snapshot.text {
            return None;
        }
        let from = offset_from_utf16(&snapshot.text, range_utf16.start);
        let to = offset_from_utf16(&snapshot.text, range_utf16.end).max(from);
        Some(Bounds::from_corners(
            point(
                element_bounds.left() + line.x_for_index(from) - self.last_scroll,
                element_bounds.top(),
            ),
            point(
                element_bounds.left() + line.x_for_index(to) - self.last_scroll,
                element_bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let snapshot = self.snapshot(cx);
        let bounds = self.last_bounds.as_ref()?;
        let line = self.last_line.as_ref()?;
        if line.text != snapshot.text {
            return None;
        }
        let index = line.closest_index_for_x(point.x - bounds.left() + self.last_scroll);
        Some(offset_to_utf16(&snapshot.text, index))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.snapshot(cx);
        let from = offset_from_utf16(&snapshot.text, range_utf16.start);
        let to = offset_from_utf16(&snapshot.text, range_utf16.end).max(from);
        (self.link.apply)(FieldImeOp::Select(from..to), cx);
        window.notify_text_selection_changed(&self.focus);
    }

    fn text_length_utf16(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        Some(self.snapshot(cx).text.encode_utf16().count())
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        true
    }
}

/// The text, the selection, the composing underline and the caret one field draws.
struct FieldElement {
    field: Entity<FieldInput>,
    focus: FocusHandle,
    value: SharedString,
    placeholder: Option<SharedString>,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
    caret: usize,
    focused: bool,
    dragging: bool,
    on_pointer: FieldPointerAction,
}

/// What one field's prepaint measured and its paint then draws.
struct FieldPaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
    scroll: Pixels,
}

impl Element for FieldElement {
    type RequestLayoutState = ();
    type PrepaintState = FieldPaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        // The field's text went through the one-line rule when it was typed or pasted; a text the
        // screen set itself is flattened here too, because a shaped line may hold no break.
        let (display, color) = if self.value.is_empty() {
            match self.placeholder.as_ref() {
                Some(text) => (
                    SharedString::from(one_line(text)),
                    theme::fg_subtle().into(),
                ),
                None => (SharedString::default(), style.color),
            }
        } else {
            (SharedString::from(one_line(&self.value)), style.color)
        };
        let display_len = display.len();
        let run = TextRun {
            len: display_len,
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match self
            .marked
            .as_ref()
            .filter(|range| !range.is_empty() && !self.value.is_empty())
        {
            Some(marked) => {
                let start = marked.start.min(display_len);
                let end = marked.end.min(display_len).max(start);
                vec![
                    TextRun {
                        len: start,
                        ..run.clone()
                    },
                    TextRun {
                        len: end - start,
                        underline: Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..run.clone()
                    },
                    TextRun {
                        len: display_len - end,
                        ..run.clone()
                    },
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect()
            }
            None => vec![run],
        };
        let line = window
            .text_system()
            .shape_line(display, font_size, &runs, None);

        let viewport = bounds.size.width.as_f32();
        let caret_x = line.x_for_index(self.caret).as_f32();
        let scroll = px(scroll_for_caret(
            caret_x,
            viewport,
            line.width().as_f32(),
            CARET_WIDTH,
        ));

        let selection = (!self.selection.is_empty() && !self.value.is_empty()).then(|| {
            let start = line.x_for_index(self.selection.start.min(self.value.len()));
            let end = line.x_for_index(self.selection.end.min(self.value.len()));
            fill(
                Bounds::from_corners(
                    point(bounds.left() + start - scroll, bounds.top()),
                    point(bounds.left() + end - scroll, bounds.bottom()),
                ),
                theme::brand_mid_soft(),
            )
        });
        let caret = self.focused.then(|| {
            fill(
                Bounds::new(
                    point(bounds.left() + px(caret_x) - scroll, bounds.top()),
                    size(px(CARET_WIDTH), bounds.bottom() - bounds.top()),
                ),
                theme::brand(),
            )
        });
        FieldPaint {
            line,
            selection,
            caret,
            scroll,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(
            &self.focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        if self.dragging {
            // The drag belongs to the field while the button is held, even once the pointer leaves
            // the box: the selection keeps following it until the button comes back up.
            let move_field = self.field.clone();
            let move_pointer = self.on_pointer.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let offset = {
                    let field = move_field.read(cx);
                    field
                        .is_dragging(cx)
                        .then(|| field.offset_for_position(event.position))
                };
                if let Some(offset) = offset {
                    move_pointer(FieldPointer::Drag { offset }, window, cx);
                }
            });
            let up_field = self.field.clone();
            let up_pointer = self.on_pointer.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                if up_field.read(cx).is_dragging(cx) {
                    up_pointer(FieldPointer::Up, window, cx);
                }
            });
        }
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line = &prepaint.line;
        let _ = line.paint(
            point(bounds.left() - prepaint.scroll, bounds.top()),
            window.line_height(),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        if self.focused {
            if let Some(caret) = prepaint.caret.take() {
                window.paint_quad(caret);
            }
        }
        let scroll = prepaint.scroll;
        let line = std::mem::take(&mut prepaint.line);
        self.field.update(cx, |input, _cx| {
            input.record_paint(line, bounds, scroll);
        });
    }
}

/// Renders one single-line field: a focusable box that shows the value or its placeholder, with
/// the caret, the selection and the text an input method is composing.
///
/// Pressing into it calls `on_focus`, where the caller moves focus with `window.focus`; the pointer
/// and the typing arrive already measured into offsets and [`FieldKey`]s so the screen decides what
/// each one means. `field` is the entity GPUI's text-input adapter talks to for IME composition.
#[allow(clippy::too_many_arguments)]
pub fn render_field(
    id: SharedString,
    value: &str,
    edit: &FieldState,
    field: &Entity<FieldInput>,
    placeholder: Option<&str>,
    aria_label: SharedString,
    focus: &FocusHandle,
    focused: bool,
    look: FieldLook,
    on_focus: FieldFocusAction,
    on_key: FieldKeyAction,
    on_pointer: FieldPointerAction,
) -> Stateful<gpui::Div> {
    let element = FieldElement {
        field: field.clone(),
        focus: focus.clone(),
        value: SharedString::from(value.to_string()),
        placeholder: placeholder.map(|text| SharedString::from(text.to_string())),
        selection: edit.selection(),
        marked: edit.marked(),
        caret: edit.caret(),
        focused,
        dragging: edit.is_selecting(),
        on_pointer: on_pointer.clone(),
    };
    let down_field = field.clone();
    let move_field = field.clone();
    let down_pointer = on_pointer.clone();
    let move_pointer = on_pointer.clone();
    let up_pointer = on_pointer.clone();
    let out_pointer = on_pointer;

    let root = div()
        .id(id)
        .track_focus(focus)
        .flex()
        .items_center()
        .min_w(px(0.0))
        .border_1()
        .border_color(if focused {
            theme::line_focus()
        } else {
            theme::line_strong()
        })
        .text_color(theme::fg())
        .overflow_hidden()
        .cursor_text()
        .aria_label(aria_label)
        .aria_value(SharedString::from(one_line(value)))
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            // A press belongs to the field: the window bar must not start dragging the window with it.
            cx.stop_propagation();
            on_focus(window, cx);
            let offset = down_field.read(cx).offset_for_position(event.position);
            down_pointer(
                FieldPointer::Down {
                    offset,
                    extend: event.modifiers.shift,
                },
                window,
                cx,
            );
        })
        .on_mouse_move(move |event, window, cx| {
            let offset = {
                let field = move_field.read(cx);
                field
                    .is_dragging(cx)
                    .then(|| field.offset_for_position(event.position))
            };
            if let Some(offset) = offset {
                move_pointer(FieldPointer::Drag { offset }, window, cx);
            }
        })
        .on_mouse_up(MouseButton::Left, move |_event, window, cx| {
            up_pointer(FieldPointer::Up, window, cx);
        })
        .on_mouse_up_out(MouseButton::Left, move |_event, window, cx| {
            out_pointer(FieldPointer::Up, window, cx);
        })
        .on_key_down(move |event, window, cx| {
            let key = field_key(event);
            if matches!(key, FieldKey::Insert(_)) {
                // The character is the field's own: nothing above reads it, and stopping it here
                // keeps the platform from handing the same character to the text-input adapter twice.
                cx.stop_propagation();
            }
            on_key(key, window, cx)
        });

    match look {
        FieldLook::Standard => root
            .w_full()
            .h(px(40.0))
            .px(px(8.8))
            .rounded(theme::r_sm())
            .bg(theme::field_bg())
            .text_size(theme::text_sm())
            .child(element),
        FieldLook::Compact => root
            .flex_none()
            .w(px(56.0))
            .h(px(26.0))
            .px(px(6.0))
            .rounded(theme::r_xs())
            .bg(theme::surface_1())
            .text_size(px(12.0))
            .child(element),
    }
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
        assert_eq!(
            field_key(&pressed("a", Some("a"))),
            FieldKey::Insert("a".into())
        );
        assert_eq!(
            field_key(&pressed("space", Some(" "))),
            FieldKey::Insert(" ".into())
        );
        assert_eq!(
            field_key(&pressed("e", Some("é"))),
            FieldKey::Insert("é".into())
        );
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
        // Control and the platform's command key paste; any other chord is still not typing.
        let mut chord = pressed("v", Some("v"));
        chord.keystroke.modifiers.control = true;
        assert_eq!(field_key(&chord), FieldKey::Paste);
        let mut chord = pressed("b", Some("b"));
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
        let mut edit = FieldState::new();
        edit.jump_to_end(&text);
        assert!(apply_field_key(
            &mut text,
            &mut edit,
            &FieldKey::Insert("d".into())
        ));
        assert_eq!(text, "abcd");
        assert!(apply_field_key(&mut text, &mut edit, &FieldKey::Backspace));
        assert_eq!(text, "abc");
        // A multibyte character is one character, never half of one.
        assert!(apply_field_key(
            &mut text,
            &mut edit,
            &FieldKey::Insert("ñ".into())
        ));
        assert_eq!(text, "abcñ");
        assert!(apply_field_key(&mut text, &mut edit, &FieldKey::Backspace));
        assert_eq!(text, "abc");
        // Other keys leave the text alone, and an empty field stays empty.
        assert!(!apply_field_key(&mut text, &mut edit, &FieldKey::Enter));
        assert_eq!(text, "abc");
        let mut empty = String::new();
        let mut edit = FieldState::new();
        assert!(!apply_field_key(
            &mut empty,
            &mut edit,
            &FieldKey::Backspace
        ));
        assert!(empty.is_empty());
    }

    // ---- T15: the pure rules the caret, the selection, the clipboard and IME obey ----

    fn field(text: &str) -> (String, FieldState) {
        let text = text.to_string();
        let mut edit = FieldState::new();
        edit.jump_to_end(&text);
        (text, edit)
    }

    #[test]
    fn a_new_field_starts_empty_and_a_filled_one_starts_at_its_end() {
        let fresh = FieldState::new();
        assert_eq!(fresh.caret(), 0);
        assert_eq!(fresh.selection(), 0..0);
        assert!(!fresh.is_reversed());
        assert_eq!(fresh.marked(), None);
        assert!(!fresh.is_selecting());

        let (text, edit) = field("Mirk");
        assert_eq!(edit.caret(), text.len());
        assert_eq!(edit.selection(), 4..4);
    }

    #[test]
    fn the_caret_walks_whole_characters_and_never_into_one() {
        let mut text = String::from("aña");
        let mut edit = FieldState::new();
        edit.place(&text, 0);

        edit.select_right(&text);
        assert_eq!(edit.selection(), 0..1);
        edit.move_right(&text);
        assert_eq!(edit.caret(), 1);
        assert_eq!(edit.selection(), 1..1);

        // The ñ is two bytes and the caret crosses it in one step.
        edit.select_right(&text);
        assert_eq!(edit.selection(), 1..3);
        edit.move_right(&text);
        assert_eq!(edit.caret(), 3);
        edit.move_right(&text);
        assert_eq!(edit.caret(), 4);
        // Past the end it stops, and back below the start it stops too.
        edit.move_right(&text);
        assert_eq!(edit.caret(), 4);
        edit.move_left(&text);
        assert_eq!(edit.caret(), 3);
        edit.move_left(&text);
        assert_eq!(edit.caret(), 1);
        edit.move_left(&text);
        assert_eq!(edit.caret(), 0);
        edit.move_left(&text);
        assert_eq!(edit.caret(), 0);

        // Typing in the middle lands on the caret, not at the end.
        edit.place(&text, 1);
        edit.insert(&mut text, "b");
        assert_eq!(text, "abña");
        assert_eq!(edit.caret(), 2);
    }

    #[test]
    fn left_and_right_fold_a_selection_to_its_edge() {
        let (text, mut edit) = field("abc");
        edit.select_all(&text);
        assert_eq!(edit.selection(), 0..3);
        edit.move_left(&text);
        assert_eq!(edit.caret(), 0);
        assert_eq!(edit.selection(), 0..0);

        edit.select_all(&text);
        edit.move_right(&text);
        assert_eq!(edit.caret(), 3);
        assert_eq!(edit.selection(), 3..3);
    }

    #[test]
    fn shift_and_home_end_extend_the_selection_from_its_anchor() {
        let (text, mut edit) = field("abcd");
        edit.place(&text, 2);
        edit.select_right(&text);
        edit.select_right(&text);
        assert_eq!(edit.selection(), 2..4);
        assert!(!edit.is_reversed());
        // Shrinking back past the anchor flips which end holds the caret.
        edit.select_left(&text);
        edit.select_left(&text);
        edit.select_left(&text);
        assert_eq!(edit.selection(), 1..2);
        assert!(edit.is_reversed());
        assert_eq!(edit.caret(), 1);

        edit.home();
        assert_eq!(edit.selection(), 0..0);
        edit.select_end(&text);
        assert_eq!(edit.selection(), 0..4);
        assert!(!edit.is_reversed());
        edit.move_left(&text);
        assert_eq!(edit.selection(), 0..0);
        edit.select_home(&text);
        assert_eq!(edit.selection(), 0..0);

        edit.jump_to_end(&text);
        edit.select_left(&text);
        edit.select_left(&text);
        assert_eq!(edit.selection(), 2..4);
        assert!(edit.is_reversed());
        edit.select_home(&text);
        assert_eq!(edit.selection(), 0..4);
        assert!(edit.is_reversed());
        edit.end(&text);
        assert_eq!(edit.selection(), 4..4);
    }

    #[test]
    fn typing_and_deleting_replace_the_selection_and_work_whole_characters() {
        let (mut text, mut edit) = field("abcd");
        edit.place(&text, 1);
        edit.extend_to(&text, 3);
        assert!(edit.insert(&mut text, "X"));
        assert_eq!(text, "aXd");
        assert_eq!(edit.selection(), 2..2);

        // Backspace removes the character before the caret, whole even when it is multibyte.
        let (mut text, mut edit) = field("eñ");
        assert!(edit.backspace(&mut text));
        assert_eq!(text, "e");
        assert_eq!(edit.caret(), 1);
        assert!(edit.backspace(&mut text));
        assert!(!edit.backspace(&mut text));
        assert_eq!(text, "");

        // Delete removes the character after the caret.
        let (mut text, mut edit) = field("ñe");
        edit.place(&text, 0);
        assert!(edit.delete(&mut text));
        assert_eq!(text, "e");
        assert!(edit.delete(&mut text));
        assert!(!edit.delete(&mut text));

        // With a selection, both delete the selection and nothing else.
        let (mut text, mut edit) = field("abcd");
        edit.place(&text, 1);
        edit.extend_to(&text, 3);
        assert!(edit.backspace(&mut text));
        assert_eq!(text, "ad");
        assert_eq!(edit.caret(), 1);
        let (mut text, mut edit) = field("abcd");
        edit.place(&text, 1);
        edit.extend_to(&text, 3);
        assert!(edit.delete(&mut text));
        assert_eq!(text, "ad");
        assert_eq!(edit.caret(), 1);
    }

    #[test]
    fn a_field_holds_one_line_so_a_pasted_break_becomes_a_space() {
        let (mut text, mut edit) = field("");
        assert!(edit.insert(&mut text, "one\ntwo\tthree"));
        assert_eq!(text, "one two three");
        let (mut text, mut edit) = field("");
        assert!(edit.insert(&mut text, "a\u{7}b"));
        assert_eq!(text, "ab");
        // A value with nothing printable left changes nothing.
        let (mut text, mut edit) = field("keep");
        assert!(!edit.insert(&mut text, "\u{1}"));
        assert_eq!(text, "keep");
        assert_eq!(edit.caret(), 4);
    }

    #[test]
    fn copy_cut_and_paste_put_the_selection_on_the_clipboard_and_back() {
        let (mut text, mut edit) = field("abc");
        assert_eq!(edit.copy(&text), None);
        assert_eq!(edit.cut(&mut text), None);
        assert_eq!(text, "abc");

        edit.place(&text, 1);
        edit.extend_to(&text, 3);
        assert_eq!(edit.copy(&text), Some("bc".to_string()));
        assert_eq!(text, "abc");
        assert_eq!(edit.cut(&mut text), Some("bc".to_string()));
        assert_eq!(text, "a");
        assert_eq!(edit.caret(), 1);
        assert_eq!(edit.selection(), 1..1);

        assert!(edit.paste(&mut text, "X\nY"));
        assert_eq!(text, "aX Y");
        assert_eq!(edit.caret(), 4);
        // Pasting replaces a selection.
        edit.select_all(&text);
        assert!(edit.paste(&mut text, "z"));
        assert_eq!(text, "z");
        assert_eq!(edit.caret(), 1);
        // An empty clipboard changes nothing.
        assert!(!edit.paste(&mut text, ""));
        assert_eq!(text, "z");
    }

    #[test]
    fn a_digits_field_keeps_only_ascii_digits_from_typing_and_paste() {
        let mut text = String::new();
        let mut edit = FieldState::digits();
        assert!(!edit.insert(&mut text, "x"));
        assert!(text.is_empty());
        assert!(edit.insert(&mut text, "1x2"));
        assert_eq!(text, "12");
        assert!(edit.paste(&mut text, "p. 34"));
        assert_eq!(text, "1234");
        assert!(!edit.paste(&mut text, "none"));
        assert_eq!(text, "1234");
        // The digits rule survives a reset of the caret.
        edit.reset();
        assert_eq!(edit.caret(), 0);
        assert!(!edit.insert(&mut text, "x"));
        assert!(edit.insert(&mut text, "7"));
        assert_eq!(text, "71234");
    }

    #[test]
    fn the_pointer_places_the_caret_and_drags_a_selection() {
        let (text, mut edit) = field("abcd");
        edit.pointer_down(&text, 1, false);
        assert!(edit.is_selecting());
        assert_eq!(edit.selection(), 1..1);

        edit.pointer_drag(&text, 3);
        assert_eq!(edit.selection(), 1..3);
        assert!(!edit.is_reversed());
        // Dragging back before the anchor flips the selection.
        edit.pointer_drag(&text, 0);
        assert_eq!(edit.selection(), 0..1);
        assert!(edit.is_reversed());
        assert_eq!(edit.caret(), 0);

        edit.pointer_up();
        assert!(!edit.is_selecting());
        // After the button is up a move no longer follows the pointer.
        edit.pointer_drag(&text, 4);
        assert_eq!(edit.selection(), 0..1);

        // Shift and a press extends from the anchor the selection already has: the reversed
        // selection 0..1 anchors its caret at 0 and its fixed end at 1.
        edit.pointer_down(&text, 4, true);
        assert_eq!(edit.selection(), 1..4);
        assert!(!edit.is_reversed());
        edit.pointer_up();

        // The gestures the widget reports dispatch to those same rules.
        let (text, mut edit) = field("abcd");
        edit.pointer(
            &text,
            &FieldPointer::Down {
                offset: 2,
                extend: false,
            },
        );
        assert_eq!(edit.selection(), 2..2);
        edit.pointer(&text, &FieldPointer::Drag { offset: 4 });
        assert_eq!(edit.selection(), 2..4);
        edit.pointer(&text, &FieldPointer::Up);
        assert!(!edit.is_selecting());
        assert_eq!(edit.selection(), 2..4);
    }

    #[test]
    fn a_stale_caret_clamps_to_the_text_instead_of_panicking() {
        let mut edit = FieldState::new();
        edit.place("abcd", 4);
        let mut text = String::from("ab");
        // The text shrank behind the state's back: the caret clamps to its end.
        assert!(edit.insert(&mut text, "c"));
        assert_eq!(text, "abc");
        assert_eq!(edit.caret(), 3);

        // An offset inside a multibyte character snaps back to its start.
        let mut text = String::from("ñ");
        let mut edit = FieldState::new();
        edit.place(&text, 1);
        edit.insert(&mut text, "x");
        assert_eq!(text, "xñ");
    }

    #[test]
    fn every_editing_key_maps_to_its_rule() {
        let mut text = String::from("abc");
        let mut edit = FieldState::new();
        edit.jump_to_end(&text);
        assert!(!edit.apply(&mut text, &FieldKey::Left));
        assert_eq!(edit.caret(), 2);
        assert!(!edit.apply(&mut text, &FieldKey::SelectLeft));
        assert_eq!(edit.selection(), 1..2);
        assert!(!edit.apply(&mut text, &FieldKey::SelectAll));
        assert_eq!(edit.selection(), 0..3);
        assert!(!edit.apply(&mut text, &FieldKey::Home));
        assert_eq!(edit.selection(), 0..0);
        assert!(!edit.apply(&mut text, &FieldKey::SelectEnd));
        assert_eq!(edit.selection(), 0..3);
        assert!(!edit.apply(&mut text, &FieldKey::SelectHome));
        assert_eq!(edit.selection(), 0..0);
        assert!(!edit.apply(&mut text, &FieldKey::End));
        assert_eq!(edit.caret(), 3);
        assert!(edit.apply(&mut text, &FieldKey::Backspace));
        assert_eq!(text, "ab");
        assert!(!edit.apply(&mut text, &FieldKey::Home));
        assert!(edit.apply(&mut text, &FieldKey::Delete));
        assert_eq!(text, "b");
        assert!(!edit.apply(&mut text, &FieldKey::SelectRight));
        assert_eq!(edit.selection(), 0..1);
        assert!(!edit.apply(&mut text, &FieldKey::Left));
        assert_eq!(edit.selection(), 0..0);
        assert!(!edit.apply(&mut text, &FieldKey::Right));
        assert_eq!(edit.caret(), 1);
        // Keys that belong to the screen or to the clipboard leave the text alone.
        for key in [
            FieldKey::Enter,
            FieldKey::Escape,
            FieldKey::Up,
            FieldKey::Down,
            FieldKey::Copy,
            FieldKey::Cut,
            FieldKey::Paste,
            FieldKey::None,
        ] {
            assert!(!edit.apply(&mut text, &key));
            assert_eq!(text, "b");
        }
    }

    #[test]
    fn an_input_method_replaces_marks_and_unmarks_text() {
        let (mut text, mut edit) = field("ab");
        edit.apply_ime(
            &mut text,
            &FieldImeOp::Replace {
                range: Some(1..1),
                text: "X".to_string(),
            },
        );
        assert_eq!(text, "aXb");
        assert_eq!(edit.selection(), 2..2);

        edit.apply_ime(
            &mut text,
            &FieldImeOp::Compose {
                range: None,
                text: "かな".to_string(),
                selected: None,
            },
        );
        assert_eq!(text, "aXかなb");
        assert_eq!(edit.marked(), Some(2..8));
        assert_eq!(edit.caret(), 8);

        // The next pre-edit replaces the composition rather than piling onto it.
        edit.apply_ime(
            &mut text,
            &FieldImeOp::Compose {
                range: None,
                text: "か".to_string(),
                selected: Some(0..3),
            },
        );
        assert_eq!(text, "aXかb");
        assert_eq!(edit.marked(), Some(2..5));
        assert_eq!(edit.selection(), 2..5);

        edit.apply_ime(&mut text, &FieldImeOp::Unmark);
        assert_eq!(edit.marked(), None);
        assert_eq!(text, "aXかb");

        // An empty composition drops the composition and its text.
        edit.apply_ime(
            &mut text,
            &FieldImeOp::Compose {
                range: None,
                text: "ん".to_string(),
                selected: None,
            },
        );
        assert_eq!(text, "aXんb");
        assert_eq!(edit.marked(), Some(2..5));
        edit.apply_ime(
            &mut text,
            &FieldImeOp::Compose {
                range: None,
                text: String::new(),
                selected: None,
            },
        );
        assert_eq!(text, "aXb");
        assert_eq!(edit.marked(), None);
        assert_eq!(edit.caret(), 2);

        edit.apply_ime(&mut text, &FieldImeOp::Select(0..2));
        assert_eq!(edit.selection(), 0..2);
        assert!(!edit.is_reversed());

        // A digits field refuses composing text it cannot hold.
        let mut digits = String::from("1");
        let mut edit = FieldState::digits();
        edit.jump_to_end(&digits);
        edit.apply_ime(
            &mut digits,
            &FieldImeOp::Compose {
                range: None,
                text: "かな".to_string(),
                selected: None,
            },
        );
        assert_eq!(digits, "1");
        assert_eq!(edit.marked(), None);
    }

    #[test]
    fn utf16_ranges_convert_between_the_platform_and_the_field_byte_by_byte() {
        let text = "e🙂漢";
        assert_eq!(offset_to_utf16(text, 0), 0);
        assert_eq!(offset_to_utf16(text, 1), 1);
        assert_eq!(offset_to_utf16(text, 5), 3);
        assert_eq!(offset_to_utf16(text, text.len()), 4);
        // Past the end it clamps.
        assert_eq!(offset_to_utf16(text, 99), 4);

        assert_eq!(offset_from_utf16(text, 0), 0);
        assert_eq!(offset_from_utf16(text, 1), 1);
        assert_eq!(offset_from_utf16(text, 2), 1);
        assert_eq!(offset_from_utf16(text, 3), 5);
        assert_eq!(offset_from_utf16(text, 4), 8);
        assert_eq!(offset_from_utf16(text, 99), 8);
    }

    #[test]
    fn the_text_scrolls_only_when_the_caret_would_leave_the_field() {
        // The text fits: nothing scrolls.
        assert_eq!(scroll_for_caret(10.0, 100.0, 40.0, 2.0), 0.0);
        // The caret sits at the start of a long line: still nothing.
        assert_eq!(scroll_for_caret(0.0, 100.0, 300.0, 2.0), 0.0);
        // The caret reaches the right edge: the text shifts just enough to show it.
        assert_eq!(scroll_for_caret(150.0, 100.0, 300.0, 2.0), 52.0);
        // The caret at the very end stops at the end of the text.
        assert_eq!(scroll_for_caret(300.0, 100.0, 300.0, 2.0), 200.0);
    }

    #[test]
    fn a_break_and_a_tab_become_spaces_and_other_controls_go() {
        assert_eq!(one_line("a\nb\tc"), "a b c");
        assert_eq!(one_line("a\u{7}b"), "ab");
        assert_eq!(one_line("Mirk"), "Mirk");
    }

    #[test]
    fn the_filter_states_what_a_field_keeps_of_one_insertion() {
        assert_eq!(FieldFilter::Text.keep("Mirk"), Some("Mirk".to_string()));
        assert_eq!(FieldFilter::Text.keep("a\nb\tc"), Some("a b c".to_string()));
        assert_eq!(FieldFilter::Text.keep("\u{7}"), None);
        assert_eq!(FieldFilter::Digits.keep("p. 12"), Some("12".to_string()));
        assert_eq!(FieldFilter::Digits.keep("none"), None);
    }

    #[test]
    fn the_editing_keys_and_their_shifted_forms_are_read_apart() {
        assert_eq!(field_key(&pressed("left", None)), FieldKey::Left);
        assert_eq!(field_key(&pressed("right", None)), FieldKey::Right);
        assert_eq!(field_key(&pressed("home", None)), FieldKey::Home);
        assert_eq!(field_key(&pressed("end", None)), FieldKey::End);
        assert_eq!(field_key(&pressed("delete", None)), FieldKey::Delete);

        let mut shifted = pressed("left", None);
        shifted.keystroke.modifiers.shift = true;
        assert_eq!(field_key(&shifted), FieldKey::SelectLeft);
        let mut shifted = pressed("right", None);
        shifted.keystroke.modifiers.shift = true;
        assert_eq!(field_key(&shifted), FieldKey::SelectRight);
        let mut shifted = pressed("home", None);
        shifted.keystroke.modifiers.shift = true;
        assert_eq!(field_key(&shifted), FieldKey::SelectHome);
        let mut shifted = pressed("end", None);
        shifted.keystroke.modifiers.shift = true;
        assert_eq!(field_key(&shifted), FieldKey::SelectEnd);

        // A command chord is not a movement and not typing.
        let mut chord = pressed("left", None);
        chord.keystroke.modifiers.control = true;
        assert_eq!(field_key(&chord), FieldKey::None);
    }

    #[test]
    fn the_command_chords_select_copy_cut_and_paste() {
        let mut chord = pressed("a", Some("a"));
        chord.keystroke.modifiers.control = true;
        assert_eq!(field_key(&chord), FieldKey::SelectAll);
        for (key, expected) in [
            ("c", FieldKey::Copy),
            ("x", FieldKey::Cut),
            ("v", FieldKey::Paste),
        ] {
            let mut chord = pressed(key, Some(key));
            chord.keystroke.modifiers.control = true;
            assert_eq!(field_key(&chord), expected);
        }
        // The platform's own command modifier selects just the same.
        let mut chord = pressed("a", Some("a"));
        chord.keystroke.modifiers.platform = true;
        assert_eq!(field_key(&chord), FieldKey::SelectAll);
        // A chord the field has no use for is not typing either.
        let mut chord = pressed("z", Some("z"));
        chord.keystroke.modifiers.control = true;
        assert_eq!(field_key(&chord), FieldKey::None);
    }
}
