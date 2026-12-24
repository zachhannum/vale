//! The rules that turn the input of Android into winit events. They are in
//! a module of all platforms, so a test on a computer can run them.

use crate::event::{Event, Force};

/// The force of a touch. Only a stylus has one, as on iOS, so an app can
/// tell a pen from a finger. Android gives a pressure for a finger too.
pub fn touch_force(stylus: bool, pressure: f32) -> Option<Force> {
    stylus.then(|| Force::Normalized(f64::from(pressure)))
}

/// Holds back the events of the window until the app can have a window.
/// Android can change the configuration or the focus before it gives the
/// first surface. An app makes its window at the first `Resumed`, and eframe
/// quits when it gets an event for a window that it does not have.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowGate {
    open: bool,
}

impl WindowGate {
    /// Tells if the app gets `event`.
    pub fn lets_through<T>(&mut self, event: &Event<T>) -> bool {
        self.open |= matches!(event, Event::Resumed);
        self.open || !matches!(event, Event::WindowEvent { .. })
    }
}

/// One edit of the focused field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEdit {
    /// The caret moves back by one character.
    Left,
    /// The caret moves forward by one character.
    Right,
    /// The character before the caret goes away.
    Backspace,
    /// The text of the composition, and the caret in it, in bytes. An empty
    /// text ends the composition and removes its text.
    Preedit(String, Option<(usize, usize)>),
    /// This text takes the place of the composition.
    Commit(String),
}

/// The text buffer that the keyboard of Android edits.
///
/// Android gives the full buffer after each edit, and winit has no access to
/// the text of the focused field. So the buffer holds only the text since
/// the last `reset`, and `update` gives the edits that change the field in
/// the same way. The edits are relative to the caret of the field.
#[derive(Clone, Debug, Default)]
pub struct TextBuffer {
    /// The text without the composition.
    text: Vec<char>,
    /// The place of the caret, or of the composition, in `text`.
    caret: usize,
    composition: Vec<char>,
    /// The caret in the composition.
    inner: usize,
    /// True until the first state after a `reset`.
    stale: bool,
}

impl TextBuffer {
    /// Forgets the text, because another field or another place has the
    /// caret. The caller also empties the buffer of Android.
    pub fn reset(&mut self) {
        let mut text = std::mem::take(&mut self.text);
        text.splice(self.caret..self.caret, std::mem::take(&mut self.composition));
        let stale = !text.is_empty();
        // The old text shows which states Android made before the reset.
        *self = Self { text, stale, ..Self::default() };
    }

    /// True: the user typed nothing since the last `reset`.
    pub fn is_empty(&self) -> bool {
        self.stale || (self.text.is_empty() && self.composition.is_empty())
    }

    /// Ends the composition and keeps its text. Returns the edit of the
    /// field.
    pub fn finish(&mut self) -> Option<TextEdit> {
        let text = std::mem::take(&mut self.composition);
        (!text.is_empty()).then(|| {
            self.text.splice(self.caret..self.caret, text.iter().copied());
            self.caret += text.len();
            TextEdit::Commit(text.into_iter().collect())
        })
    }

    /// Takes a state of the buffer of Android and returns the edits of the
    /// field. The places are in UTF-16 units, as in Java.
    pub fn update(
        &mut self,
        text: &str,
        caret: usize,
        composition: Option<(usize, usize)>,
    ) -> Vec<TextEdit> {
        let mut all: Vec<char> = text.chars().collect();
        if self.stale {
            if all.starts_with(&self.text) {
                self.text = all;
                return Vec::new();
            }
            *self = Self::default();
        }
        let caret = char_index(&all, caret);
        let (start, end) = composition.map_or((caret, caret), |(a, b)| {
            let (a, b) = (char_index(&all, a), char_index(&all, b));
            (a.min(b), a.max(b))
        });
        let new: Vec<char> = all.drain(start..end).collect();
        let inner = if new.is_empty() { 0 } else { caret.clamp(start, end) - start };

        let mut edits = Vec::new();
        let mut at = self.caret;
        let added = all.len().checked_sub(self.text.len()).filter(|n| {
            all[..at] == self.text[..at] && all[at + n..] == self.text[at..]
        });
        match added {
            Some(0) if !new.is_empty() && start == at => {
                if new == self.composition && inner == self.inner {
                    return edits;
                }
            },
            Some(0) => {
                if !self.composition.is_empty() {
                    edits.push(TextEdit::Preedit(String::new(), None));
                }
            },
            Some(n) => {
                edits.push(TextEdit::Commit(all[at..at + n].iter().collect()));
                at += n;
            },
            None => {
                if !self.composition.is_empty() {
                    edits.push(TextEdit::Preedit(String::new(), None));
                }
                let same = |(a, b): &(&char, &char)| a == b;
                let head = all.iter().zip(&self.text).take_while(same).count();
                let rest = all.len().min(self.text.len()) - head;
                let tail =
                    all.iter().rev().zip(self.text.iter().rev()).take(rest).take_while(same);
                let tail = tail.count();
                let old_end = self.text.len() - tail;
                step(&mut edits, at, old_end);
                edits.extend(std::iter::repeat(TextEdit::Backspace).take(old_end - head));
                at = all.len() - tail;
                if at > head {
                    edits.push(TextEdit::Commit(all[head..at].iter().collect()));
                }
            },
        }
        step(&mut edits, at, start);
        if !new.is_empty() {
            let bytes = new[..inner].iter().map(|c| c.len_utf8()).sum();
            edits.push(TextEdit::Preedit(new.iter().collect(), Some((bytes, bytes))));
        }
        *self = Self { text: all, caret: start, composition: new, inner, stale: false };
        edits
    }
}

/// Moves the caret from `from` to `to`.
fn step(edits: &mut Vec<TextEdit>, from: usize, to: usize) {
    let edit = if to < from { TextEdit::Left } else { TextEdit::Right };
    edits.extend(std::iter::repeat(edit).take(from.abs_diff(to)));
}

/// The index of the character at a place in UTF-16 units.
fn char_index(text: &[char], utf16: usize) -> usize {
    let mut units = 0;
    text.iter()
        .take_while(|c| {
            units += c.len_utf16();
            units <= utf16
        })
        .count()
}
