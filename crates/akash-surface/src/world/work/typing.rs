//! What someone types into the lines.
//!
//! The browser says what is about to happen, and then the text of the file changes instead of
//! the rows. Only while several keys make one letter, as in Japanese or with an accent, the
//! browser writes into the row itself, and what came of it is read back at the end.

use std::rc::Rc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{ClipboardEvent, CompositionEvent, InputEvent, KeyboardEvent, StaticRange};

use super::{
    lines::Sheet,
    state::State,
    text::{How, Span, Spot, units},
};

impl Sheet {
    pub(super) fn before_input(self: &Rc<Self>, event: &InputEvent) {
        if self.composing.get() || event.is_composing() {
            return;
        }
        event.prevent_default();
        if self.file.state.get_untracked() != State::Ready {
            return;
        }
        self.holding.set(false);
        // The browser tells about a new selection only later.
        self.read_selection();
        let span = self.file.span.get_untracked();
        let kind = event.input_type();
        let text = || {
            let carried = || event.data_transfer()?.get_data("text/plain").ok();
            event.data().or_else(carried).unwrap_or_default()
        };
        match kind.as_str() {
            "insertText" | "insertFromYank" => {
                self.write(span.start(), span.end(), &text(), How::Typed);
            }
            "insertReplacementText" => {
                let span = self.meant(event).unwrap_or(span);
                self.write(span.start(), span.end(), &text(), How::Whole);
            }
            "insertParagraph" | "insertLineBreak" => {
                let next = format!("\n{}", self.indent(span.start()));
                self.write(span.start(), span.end(), &next, How::Whole);
            }
            "historyUndo" => self.undo(),
            "historyRedo" => self.redo(),
            kind if kind.starts_with("delete") => {
                let gone = if span.is_caret() {
                    self.beside(span.head, kind.ends_with("Forward"))
                        .or_else(|| self.meant(event))
                } else {
                    Some(span)
                };
                if let Some(gone) = gone.filter(|gone| !gone.is_caret()) {
                    self.write(gone.start(), gone.end(), "", How::Erased);
                }
            }
            _ => {}
        }
    }

    fn write(self: &Rc<Self>, from: Spot, to: Spot, text: &str, how: How) {
        if from != to || !text.is_empty() {
            self.file.write(from, to, text, how);
            self.follow();
        }
    }

    fn undo(self: &Rc<Self>) {
        self.file.undo();
        self.follow();
    }

    fn redo(self: &Rc<Self>) {
        self.file.redo();
        self.follow();
    }

    /// Lines are joined here, because the browser has its own idea of where one ends.
    fn beside(&self, caret: Spot, forward: bool) -> Option<Span> {
        self.file.text.with_value(|text| {
            let long = units(text.line(caret.line));
            let (anchor, head) = if forward {
                let next = Spot::new(caret.line + 1, 0);
                (caret.at == long && next.line < text.lines().len()).then_some((caret, next))?
            } else {
                let line = (caret.at == 0)
                    .then(|| caret.line.checked_sub(1))
                    .flatten()?;
                (Spot::new(line, units(text.line(line))), caret)
            };
            Some(Span { anchor, head })
        })
    }

    /// The piece of text that the browser means.
    fn meant(&self, event: &InputEvent) -> Option<Span> {
        let range = event.get_target_ranges().get(0);
        let range = range.dyn_into::<StaticRange>().ok()?;
        Some(Span {
            anchor: self.spot(&range.start_container(), range.start_offset())?,
            head: self.spot(&range.end_container(), range.end_offset())?,
        })
    }

    /// The white space that a line begins with, as far as the caret.
    fn indent(&self, caret: Spot) -> String {
        self.file.text.with_value(|text| {
            let line = text.line(caret.line).chars().take(caret.at);
            line.take_while(|letter| matches!(letter, ' ' | '\t'))
                .collect()
        })
    }

    // Several keys for one letter.

    pub(super) fn compose(&self) {
        self.read_selection();
        self.composing.set(true);
    }

    pub(super) fn composed(self: &Rc<Self>, event: &CompositionEvent) {
        if !self.composing.replace(false) {
            return;
        }
        let span = self.file.span.get_untracked();
        let (from, to) = (span.start(), span.end());
        if self.file.state.get_untracked() != State::Ready {
            self.redraw();
        } else if self.late.replace(false) || from.line != to.line {
            // Rows are missing, or others stand here by now.
            let text = event.data().unwrap_or_default();
            self.file.write(from, to, &text, How::Typed);
            self.redraw();
        } else if let Some(row) = self.row(from.line) {
            let now = row.text_content().unwrap_or_default();
            let was = self
                .file
                .text
                .with_value(|text| text.line(from.line).to_owned());
            let (start, end, text) = differs(&was, &now);
            let at = |at| Spot::new(from.line, at);
            self.write(at(start), at(end), text, How::Typed);
        }
    }

    fn redraw(&self) {
        self.file.turn.update(|turn| *turn += 1);
    }

    // The clipboard. Only text without any looks goes in and out.

    pub(super) fn copy(&self, event: &ClipboardEvent) -> bool {
        let span = self.file.span.get_untracked();
        if span.is_caret() {
            return false;
        }
        let text = self
            .file
            .text
            .with_value(|text| text.between(span.start(), span.end()));
        let is_there = event
            .clipboard_data()
            .is_some_and(|board| board.set_data("text/plain", &text).is_ok());
        if is_there {
            event.prevent_default();
        }
        is_there
    }

    pub(super) fn cut(self: &Rc<Self>, event: &ClipboardEvent) {
        event.prevent_default();
        self.read_selection();
        if self.copy(event) {
            let span = self.file.span.get_untracked();
            self.write(span.start(), span.end(), "", How::Whole);
        }
    }

    pub(super) fn paste(self: &Rc<Self>, event: &ClipboardEvent) {
        event.prevent_default();
        let text = event
            .clipboard_data()
            .and_then(|board| board.get_data("text/plain").ok())
            .unwrap_or_default();
        if self.file.state.get_untracked() == State::Ready {
            self.read_selection();
            let span = self.file.span.get_untracked();
            self.write(span.start(), span.end(), &text, How::Whole);
        }
    }

    // Keys that the browser doesn't turn into a change by itself. True if one was taken.

    pub(super) fn takes(self: &Rc<Self>, event: &KeyboardEvent) -> bool {
        let ctrl = event.ctrl_key() || event.meta_key();
        match (event.key().as_str(), ctrl, event.shift_key()) {
            _ if self.composing.get() || event.alt_key() => return false,
            ("z" | "Z", true, false) => self.undo(),
            ("z" | "Z", true, true) | ("y" | "Y", true, false) => self.redo(),
            ("Backspace" | "Delete", ..) if self.is_all() => {
                let all = self.everything();
                self.write(all.start(), all.end(), "", How::Whole);
            }
            _ => return false,
        }
        true
    }
}

/// The piece of `was` that has to go, and what stands there `now`.
fn differs<'a>(was: &str, now: &'a str) -> (usize, usize, &'a str) {
    let same = |(a, b): &(char, char)| a == b;
    let bytes = |letters: usize, text: &str| text.chars().take(letters).map(char::len_utf8).sum();
    let head = was.chars().zip(now.chars()).take_while(same).count();
    let head: usize = bytes(head, was);
    let (left, new) = (&was[head..], &now[head..]);
    let tail = left.chars().rev().zip(new.chars().rev());
    let tail: usize = tail
        .take_while(same)
        .map(|(letter, _)| letter.len_utf8())
        .sum();
    let start = units(&was[..head]);
    let end = start + units(&left[..left.len() - tail]);
    (start, end, &new[..new.len() - tail])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_composed_letter_is_found_in_its_line() {
        assert_eq!(differs("let a", "let 東京a"), (4, 4, "東京"));
        assert_eq!(differs("e", "é"), (0, 1, "é"));
        assert_eq!(differs("aa", "aaa"), (2, 2, "a"));
        assert_eq!(differs("a😀b", "a😁b"), (1, 3, "😁"));
        assert_eq!(differs("same", "same"), (4, 4, ""));
        assert_eq!(differs("gone", ""), (0, 4, ""));
    }
}
