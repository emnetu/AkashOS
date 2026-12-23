//! The text of one file, in lines, and the way back through everything that was typed.
//!
//! A line keeps the ending it came with, so saving never touches a line that nobody
//! changed. Lines are shared rather than copied, which makes comparing a draft with the
//! saved file cheap enough to do on every key.

use std::{ops::Range, rc::Rc};

/// A spot between two characters, counted the way the browser does: in UTF-16 units from
/// the start of a line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub line: usize,
    pub at: usize,
}

impl Spot {
    pub const fn new(line: usize, at: usize) -> Self {
        Self { line, at }
    }
}

/// What is selected, from where it began to where the caret is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub anchor: Spot,
    pub head: Spot,
}

impl Span {
    pub const fn caret(spot: Spot) -> Self {
        Self {
            anchor: spot,
            head: spot,
        }
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }

    pub fn start(&self) -> Spot {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> Spot {
        self.anchor.max(self.head)
    }
}

/// A place in a file as tools print it: lines and columns from 1, columns in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub line: u32,
    /// Without one, the start of the line is meant.
    pub column: Option<u32>,
    /// How many characters are meant, from the column on.
    pub length: u32,
}

impl Target {
    /// The caret stands before what is meant, so that the start is what one sees. A line is
    /// never selected as a whole, because the next letter would take its place.
    pub fn span(&self, text: &Text) -> Span {
        let line = (self.line.max(1) as usize).min(text.lines.len()) - 1;
        let own = text.line(line);
        let spot = |character: u32| Spot::new(line, unit(own, character as usize));
        let from = self.column.unwrap_or_default().saturating_sub(1);
        Span {
            anchor: spot(from.saturating_add(self.length)),
            head: spot(from),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ending {
    /// Only the last line has none.
    None,
    Lf,
    CrLf,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Line {
    pub text: Rc<str>,
    pub ending: Ending,
}

impl Line {
    fn last(text: &str) -> Self {
        Self {
            text: text.into(),
            ending: Ending::None,
        }
    }
}

/// How something was changed. Letters that follow each other are taken back together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Typed,
    Erased,
    /// Pasted, dropped, a new line: a step of its own.
    Whole,
}

/// Lines that were replaced: `new` lines stand where `old` lines stood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    pub line: usize,
    pub old: usize,
    pub new: usize,
}

impl Moved {
    /// Where a spot is after the change.
    pub fn map(&self, spot: Spot) -> Spot {
        if spot.line < self.line {
            spot
        } else if spot.line >= self.line + self.old {
            Spot::new(spot.line + self.new - self.old, spot.at)
        } else {
            let last = (self.line + self.new).saturating_sub(1);
            Spot::new(spot.line.min(last.max(self.line)), spot.at)
        }
    }

    /// This change and the next one, as one piece.
    pub fn then(self, next: Self) -> Self {
        let line = self.line.min(next.line);
        let end = (self.line + self.new).max(next.line + next.old);
        Self {
            line,
            old: end - self.new + self.old - line,
            new: end - next.old + next.new - line,
        }
    }
}

/// The lines that differ between two versions, as one piece from the first to the last.
pub fn moved(old: &[Line], new: &[Line]) -> Moved {
    let same = |(a, b): &(&Line, &Line)| a == b;
    let head = old.iter().zip(new).take_while(same).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev());
    let tail = tail.take_while(same).count();
    Moved {
        line: head,
        old: old.len() - head - tail,
        new: new.len() - head - tail,
    }
}

struct Edit {
    from: Spot,
    old: Vec<Line>,
    new: Vec<Line>,
    before: Span,
    how: How,
}

#[derive(Default)]
pub struct Text {
    lines: Vec<Line>,
    marked: bool,
    past: Vec<Edit>,
    future: Vec<Edit>,
    /// The last edit may still grow.
    growing: bool,
}

/// How many steps lead back.
const STEPS: usize = 10_000;

/// The lines of a text, and whether it began with a byte order mark.
pub fn split(text: &str) -> (Vec<Line>, bool) {
    let bare = text.strip_prefix('\u{feff}');
    let mut lines = Vec::new();
    let mut rest = bare.unwrap_or(text);
    while let Some((line, more)) = rest.split_once('\n') {
        let (line, ending) = match line.strip_suffix('\r') {
            Some(line) => (line, Ending::CrLf),
            None => (line, Ending::Lf),
        };
        lines.push(Line {
            text: line.into(),
            ending,
        });
        rest = more;
    }
    lines.push(Line::last(rest));
    (lines, bare.is_some())
}

pub fn join(lines: &[Line], marked: bool) -> String {
    let size = lines.iter().map(|line| line.text.len() + 2).sum::<usize>();
    let mut text = String::with_capacity(size + 3);
    if marked {
        text.push('\u{feff}');
    }
    for line in lines {
        text.push_str(&line.text);
        text.push_str(match line.ending {
            Ending::None => "",
            Ending::Lf => "\n",
            Ending::CrLf => "\r\n",
        });
    }
    text
}

impl Text {
    pub fn new(text: &str) -> Self {
        let (lines, marked) = split(text);
        Self {
            lines,
            marked,
            ..Self::default()
        }
    }

    pub fn of(lines: Vec<Line>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn line(&self, line: usize) -> &str {
        self.lines.get(line).map_or("", |line| &line.text)
    }

    /// How many lines a compiler would count. The caret can still stand behind the last
    /// line break, which is not a line of its own.
    pub fn count(&self) -> usize {
        match self.lines.last() {
            Some(last) if last.text.is_empty() => self.lines.len() - 1,
            _ => self.lines.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn whole(&self) -> String {
        join(&self.lines, self.marked)
    }

    pub fn end(&self) -> Spot {
        let line = self.lines.len() - 1;
        Spot::new(line, units(self.line(line)))
    }

    /// The nearest spot that exists, never inside a character.
    pub fn clamp(&self, spot: Spot) -> Spot {
        let line = spot.line.min(self.lines.len() - 1);
        let text = self.line(line);
        Spot::new(line, units(&text[..byte(text, spot.at)]))
    }

    pub fn clamp_span(&self, span: Span) -> Span {
        Span {
            anchor: self.clamp(span.anchor),
            head: self.clamp(span.head),
        }
    }

    /// The text between two spots, with line breaks as the clipboard wants them.
    pub fn between(&self, from: Spot, to: Spot) -> String {
        self.cut(from, to)
            .iter()
            .map(|line| &*line.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Puts text in place of what lies between two spots.
    pub fn replace(&mut self, from: Spot, to: Spot, text: &str, how: How, before: Span) -> Moved {
        let new = self.piece(text, from.line);
        let old = self.cut(from, to);
        self.future.clear();
        if !(self.growing && self.grow(from, to, &old, &new, how)) {
            self.past.push(Edit {
                from,
                old: old.clone(),
                new: new.clone(),
                before,
                how,
            });
            if self.past.len() > STEPS {
                self.past.remove(0);
            }
        }
        self.growing = how != How::Whole;
        self.put(from, &old, &new)
    }

    /// What is typed next can only be taken back on its own.
    pub fn settle(&mut self) {
        self.growing = false;
    }

    pub fn undo(&mut self) -> Option<(Moved, Span)> {
        let edit = self.past.pop()?;
        self.growing = false;
        let moved = self.put(edit.from, &edit.new, &edit.old);
        let span = edit.before;
        self.future.push(edit);
        Some((moved, span))
    }

    pub fn redo(&mut self) -> Option<(Moved, Span)> {
        let edit = self.future.pop()?;
        self.growing = false;
        let moved = self.put(edit.from, &edit.old, &edit.new);
        let span = Span::caret(end(edit.from, &edit.new));
        self.past.push(edit);
        Some((moved, span))
    }

    /// Replaces whole lines that nobody typed: another program saved the file, or a part of
    /// a comparison was taken. What was typed elsewhere can still be taken back.
    pub fn bring(&mut self, lines: Range<usize>, new: &[Line]) -> Moved {
        self.growing = false;
        self.future.clear();
        let mut at = lines.clone();
        let size = new.len();
        // Goes back through the edits and moves each to where it is now. The first one that
        // touched these lines, and everything before it, can't be taken back any more.
        let mut keep = self.past.len();
        for edit in self.past.iter_mut().rev() {
            let (was, is) = (edit.old.len(), edit.new.len());
            if edit.from.line >= at.end {
                shift(&mut edit.from, at.len(), size);
                shift(&mut edit.before.anchor, at.len(), size);
                shift(&mut edit.before.head, at.len(), size);
            } else if edit.from.line + is <= at.start {
                at.start = at.start + was - is;
                at.end = at.end + was - is;
            } else {
                break;
            }
            keep -= 1;
        }
        self.past.drain(..keep);
        let (line, old, before) = (lines.start, lines.len(), self.lines.len());
        self.lines.splice(lines, new.iter().cloned());
        self.close();
        Moved {
            line,
            old,
            new: self.lines.len() + old - before,
        }
    }

    /// Puts lines back in place of others, each with its own ending. This is a step like one
    /// that was typed, so it can be taken back.
    pub fn put_back(&mut self, lines: Range<usize>, new: &[Line], before: Span) -> Moved {
        let from = Spot::new(lines.start, 0);
        let to = match lines.end < self.lines.len() {
            true => Spot::new(lines.end, 0),
            false => self.end(),
        };
        let mut piece = new.to_vec();
        let is_whole = piece.last().is_none_or(|last| last.ending != Ending::None);
        if is_whole {
            piece.push(Line::last(""));
        }
        let old = self.cut(from, to);
        let mut moved = self.put(from, &old, &piece);
        if is_whole && to.line == lines.end {
            // The line behind them only took part in it.
            moved.old -= 1;
            moved.new -= 1;
        }
        self.future.clear();
        self.growing = false;
        self.past.push(Edit {
            from,
            old,
            new: piece,
            before,
            how: How::Whole,
        });
        moved
    }

    /// Ends the text with a line break, or without one, as those lines do. This is a step like
    /// one that was typed, so that the way back through the typing stays. True if it changed.
    pub fn end_like(&mut self, lines: &[Line], before: Span) -> bool {
        let is_broken = |lines: &[Line]| {
            let last = lines.last().is_some_and(|last| last.text.is_empty());
            last && lines.len() > 1
        };
        let is_wanted = is_broken(lines);
        if is_broken(&self.lines) == is_wanted {
            return false;
        }
        let end = self.end();
        if is_wanted {
            self.replace(end, end, "\n", How::Whole, before);
        } else {
            let line = end.line - 1;
            let from = Spot::new(line, units(self.line(line)));
            self.replace(from, end, "", How::Whole, before);
        }
        true
    }

    /// Puts another version of the whole file here. There is no way back through typing.
    pub fn exchange(&mut self, lines: Vec<Line>) {
        self.lines = lines;
        self.past.clear();
        self.future.clear();
        self.growing = false;
        self.close();
    }

    /// The last line has no ending, and every other one has.
    fn close(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(Line::last(""));
        }
        let usual = self.usual();
        let last = self.lines.len() - 1;
        for line in &mut self.lines[..last] {
            if line.ending == Ending::None {
                line.ending = usual;
            }
        }
        if self.lines[last].ending != Ending::None {
            self.lines.push(Line::last(""));
        }
    }

    fn usual(&self) -> Ending {
        match self.lines.first() {
            Some(line) if line.ending != Ending::None => line.ending,
            _ => Ending::Lf,
        }
    }

    /// Text as lines that end like the ones around them.
    fn piece(&self, text: &str, line: usize) -> Vec<Line> {
        let ending = match self.lines.get(line) {
            Some(line) if line.ending != Ending::None => line.ending,
            _ => self.usual(),
        };
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines: Vec<Line> = text
            .split('\n')
            .map(|text| Line {
                text: text.into(),
                ending,
            })
            .collect();
        if let Some(last) = lines.last_mut() {
            last.ending = Ending::None;
        }
        lines
    }

    fn cut(&self, from: Spot, to: Spot) -> Vec<Line> {
        let start = byte(self.line(from.line), from.at);
        let stop = byte(self.line(to.line), to.at);
        if from.line == to.line {
            return vec![Line::last(
                self.line(from.line).get(start..stop).unwrap_or(""),
            )];
        }
        let mut lines = self.lines[from.line..=to.line].to_vec();
        lines[0].text = self.line(from.line)[start..].into();
        let last = lines.len() - 1;
        lines[last] = Line::last(&self.line(to.line)[..stop]);
        lines
    }

    /// Puts `new` where `old` stands.
    fn put(&mut self, from: Spot, old: &[Line], new: &[Line]) -> Moved {
        let to = end(from, old);
        let tail = &self.lines[to.line];
        let rest = tail.text[byte(&tail.text, to.at)..].to_owned();
        let ending = tail.ending;
        let head = &self.line(from.line)[..byte(self.line(from.line), from.at)];
        let mut fresh = new.to_vec();
        fresh[0].text = format!("{head}{}", fresh[0].text).into();
        let last = fresh.len() - 1;
        fresh[last].text = format!("{}{rest}", fresh[last].text).into();
        fresh[last].ending = ending;
        self.lines.splice(from.line..=to.line, fresh);
        Moved {
            line: from.line,
            old: old.len(),
            new: new.len(),
        }
    }

    /// Lets the last edit take in one that follows directly, up to the end of a word.
    fn grow(&mut self, from: Spot, to: Spot, old: &[Line], new: &[Line], how: How) -> bool {
        let Some(last) = self.past.last_mut().filter(|last| last.how == how) else {
            return false;
        };
        match how {
            How::Typed => {
                let written = last.new.len() - 1;
                let text = &last.new[written].text;
                let word = text.ends_with(|c: char| !c.is_whitespace());
                let next = new[0].text.starts_with(|c: char| !c.is_whitespace());
                if from != to || from != end(last.from, &last.new) || (next && !word) {
                    return false;
                }
                last.new[written].text = format!("{text}{}", new[0].text).into();
            }
            How::Erased if last.old.len() == 1 && old.len() == 1 => {
                let gone = &last.old[0].text;
                last.old[0].text = if to == last.from {
                    format!("{}{gone}", old[0].text).into()
                } else if from == last.from {
                    format!("{gone}{}", old[0].text).into()
                } else {
                    return false;
                };
                last.from = from;
            }
            _ => return false,
        }
        true
    }
}

/// Whether two texts are the same. Lines that nobody touched are the same piece of memory,
/// so this is quick enough for every key.
pub fn same(a: &[Line], b: &[Line]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.ending == b.ending && (Rc::ptr_eq(&a.text, &b.text) || a.text == b.text)
        })
}

/// How many bytes two lines have in common at the start, and behind that at the end.
pub fn alike(a: &str, b: &str) -> (usize, usize) {
    let head = a.chars().zip(b.chars());
    let head = head.take_while(|(a, b)| a == b);
    let head = head.map(|(letter, _)| letter.len_utf8()).sum();
    let tail = a[head..].chars().rev().zip(b[head..].chars().rev());
    let tail = tail.take_while(|(a, b)| a == b);
    (head, tail.map(|(letter, _)| letter.len_utf8()).sum())
}

/// Where the caret stands after text was written at a spot.
pub fn behind(from: Spot, text: &str) -> Spot {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    match text.rsplit_once('\n') {
        Some((above, last)) => Spot::new(from.line + above.split('\n').count(), units(last)),
        None => Spot::new(from.line, from.at + units(&text)),
    }
}

fn shift(spot: &mut Spot, old: usize, new: usize) {
    spot.line = (spot.line + new).saturating_sub(old);
}

/// Where a piece ends that begins at a spot.
fn end(from: Spot, piece: &[Line]) -> Spot {
    let last = units(&piece[piece.len() - 1].text);
    match piece.len() {
        1 => Spot::new(from.line, from.at + last),
        n => Spot::new(from.line + n - 1, last),
    }
}

/// How many UTF-16 units a text has.
pub fn units(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    }
}

/// The byte where a UTF-16 unit begins, or the character it is in.
pub fn byte(text: &str, at: usize) -> usize {
    if text.is_ascii() {
        return at.min(text.len());
    }
    let mut passed = 0;
    for (index, c) in text.char_indices() {
        passed += c.len_utf16();
        if passed > at {
            return index;
        }
    }
    text.len()
}

/// How many characters stand before a UTF-16 unit, as people and compilers count.
pub fn characters(text: &str, at: usize) -> usize {
    text[..byte(text, at)].chars().count()
}

/// The UTF-16 unit where a character begins.
pub fn unit(text: &str, character: usize) -> usize {
    text.chars().take(character).map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_changes_become_one_piece() {
        let start = "a\nb\nc\nd\ne\nf";
        for (first, second) in [
            ((1, 0, 1, 1, "\n\n"), (4, 0, 4, 1, "x")),
            ((4, 0, 4, 1, "x\ny"), (0, 0, 2, 0, "")),
            ((1, 0, 3, 1, ""), (1, 0, 1, 0, "1\n2\n3")),
        ] {
            let mut text = Text::new(start);
            let before = text.lines().to_vec();
            let mut put = |(a, b, c, d, what): (usize, usize, usize, usize, &str)| {
                let (from, to) = (Spot::new(a, b), Spot::new(c, d));
                text.replace(from, to, what, How::Whole, Span::caret(from))
            };
            let both = put(first).then(put(second));
            let mut lines = before;
            let new = text.lines()[both.line..both.line + both.new].to_vec();
            lines.splice(both.line..both.line + both.old, new);
            assert_eq!(lines, text.lines());
        }
    }

    #[test]
    fn a_line_someone_goes_to_is_not_selected() {
        let text = Text::new("one\n    é😀 two\n");
        let span = |line, column, length| {
            let target = Target {
                line,
                column,
                length,
            };
            target.span(&text)
        };
        assert_eq!(span(2, None, 0), Span::caret(Spot::new(1, 0)));
        assert_eq!(span(2, Some(8), 0), Span::caret(Spot::new(1, 8)));
        let words = Span {
            anchor: Spot::new(1, 11),
            head: Spot::new(1, 8),
        };
        assert_eq!(span(2, Some(8), 3), words);
        assert_eq!(span(99, None, 0), Span::caret(Spot::new(2, 0)));
    }

    #[test]
    fn the_caret_stands_behind_what_was_written() {
        let from = Spot::new(3, 5);
        assert_eq!(behind(from, "ab"), Spot::new(3, 7));
        assert_eq!(behind(from, "é😀"), Spot::new(3, 8));
        assert_eq!(behind(from, "a\r\nb\rcd"), Spot::new(5, 2));
        assert_eq!(behind(from, "\n"), Spot::new(4, 0));
    }

    use super::*;

    fn caret(line: usize, at: usize) -> Span {
        Span::caret(Spot::new(line, at))
    }

    fn write(text: &mut Text, line: usize, at: usize, what: &str) {
        let spot = Spot::new(line, at);
        text.replace(spot, spot, what, How::Typed, Span::caret(spot));
    }

    #[test]
    fn saving_leaves_every_line_as_it_came() {
        for text in [
            "",
            "\n",
            "one\ntwo",
            "one\r\ntwo\nthree\r\n",
            "\u{feff}one\n",
            "a\rb\n",
        ] {
            assert_eq!(Text::new(text).whole(), text, "{text:?}");
        }
        assert_eq!(Text::new("").count(), 0);
        assert_eq!(Text::new("one\ntwo").count(), 2);
        assert_eq!(Text::new("one\ntwo\n").count(), 2);
    }

    #[test]
    fn new_lines_end_like_their_neighbours() {
        let mut text = Text::new("one\r\ntwo\r\n");
        write(&mut text, 1, 3, "!\nmore\r\nand");
        assert_eq!(text.whole(), "one\r\ntwo!\r\nmore\r\nand\r\n");
        let mut alone = Text::new("one");
        write(&mut alone, 0, 3, "\n");
        assert_eq!(alone.whole(), "one\n");
    }

    #[test]
    fn a_line_break_at_the_end_comes_and_goes_as_a_step() {
        for (typed, saved) in [("one\r\ntwo", "one\r\ntwo\r\n"), ("one\ntwo\n", "one\ntwo")] {
            let mut text = Text::new("");
            let start = Spot::default();
            text.replace(start, start, typed, How::Whole, Span::caret(start));
            text = Text {
                past: text.past,
                ..Text::new(typed)
            };
            assert!(text.end_like(&split(saved).0, caret(1, 1)));
            assert_eq!(text.whole(), saved);
            assert!(!text.end_like(&split(saved).0, caret(1, 1)));
            let (_, span) = text.undo().unwrap();
            assert_eq!((text.whole().as_str(), span), (typed, caret(1, 1)));
            text.undo().unwrap();
            assert_eq!(text.whole(), "");
        }
    }

    #[test]
    fn typing_goes_back_word_by_word_and_forward_again() {
        let mut text = Text::new("");
        for (at, letter) in "one two".chars().enumerate() {
            write(&mut text, 0, at, &letter.to_string());
        }
        let (_, span) = text.undo().unwrap();
        assert_eq!((text.whole().as_str(), span), ("one ", caret(0, 4)));
        text.undo().unwrap();
        assert_eq!(text.whole(), "");
        assert!(text.undo().is_none());
        text.redo().unwrap();
        let (_, span) = text.redo().unwrap();
        assert_eq!((text.whole().as_str(), span), ("one two", caret(0, 7)));
        // Going elsewhere in between ends the word.
        text.settle();
        write(&mut text, 0, 7, "s");
        text.undo();
        assert_eq!(text.whole(), "one two");
    }

    #[test]
    fn erasing_and_typing_over_come_back_whole() {
        let mut text = Text::new("one\ntwo\nthree");
        let before = Span {
            anchor: Spot::new(2, 2),
            head: Spot::new(0, 1),
        };
        let moved = text.replace(before.start(), before.end(), "X", How::Typed, before);
        assert_eq!(
            moved,
            Moved {
                line: 0,
                old: 3,
                new: 1
            }
        );
        write(&mut text, 0, 2, "Y");
        assert_eq!(text.whole(), "oXYree");
        let (moved, span) = text.undo().unwrap();
        assert_eq!((text.whole().as_str(), span), ("one\ntwo\nthree", before));
        assert_eq!(
            moved,
            Moved {
                line: 0,
                old: 1,
                new: 3
            }
        );
        for at in [5, 4, 3] {
            let (from, to) = (Spot::new(2, at - 1), Spot::new(2, at));
            text.replace(from, to, "", How::Erased, Span::caret(to));
        }
        assert_eq!(text.line(2), "th");
        text.undo();
        assert_eq!(text.line(2), "three");
    }

    #[test]
    fn a_spot_never_splits_a_character() {
        let text = Text::new("a\u{1f34a}b");
        assert_eq!(text.clamp(Spot::new(0, 2)).at, 1);
        assert_eq!(text.clamp(Spot::new(9, 9)), Spot::new(0, 4));
        assert_eq!(characters(text.line(0), 3), 2);
        assert_eq!(unit(text.line(0), 2), 3);
        assert_eq!(text.between(Spot::new(0, 1), Spot::new(0, 3)), "\u{1f34a}");
    }

    #[test]
    fn lines_from_outside_leave_what_was_typed_elsewhere() {
        let mut text = Text::new("a\nb\nc\nd\ne\n");
        write(&mut text, 0, 1, "1");
        text.settle();
        write(&mut text, 4, 1, "\n5");
        let (new, _) = split("B\nBB\n");
        let moved = text.bring(1..2, &new[..2]);
        assert_eq!(text.whole(), "a1\nB\nBB\nc\nd\ne\n5\n");
        assert_eq!(moved.map(Spot::new(5, 1)), Spot::new(6, 1));
        assert_eq!(moved.map(Spot::new(0, 1)), Spot::new(0, 1));
        let (_, span) = text.undo().unwrap();
        assert_eq!(
            (text.whole().as_str(), span),
            ("a1\nB\nBB\nc\nd\ne\n", caret(5, 1))
        );
        text.undo().unwrap();
        assert_eq!(text.whole(), "a\nB\nBB\nc\nd\ne\n");
    }

    #[test]
    fn lines_that_are_put_back_keep_their_endings() {
        for (mine, lines, saved, whole) in [
            ("a\nB\nc\n", 1..2, "b\r\n", "a\nb\r\nc\n"),
            ("a\r\nx\ny\nc\n", 1..3, "", "a\r\nc\n"),
            ("a\nc\n", 1..1, "b\r\nbb\n", "a\nb\r\nbb\nc\n"),
            // At the end, with and without a last line break.
            ("a\nb\nc\n", 1..3, "b", "a\nb"),
            ("a\nx", 1..2, "b\n", "a\nb\n"),
            ("a\n", 1..1, "b\n", "a\nb\n"),
            ("", 0..0, "a\nb\n", "a\nb\n"),
            ("a", 0..1, "", ""),
        ] {
            let mut text = Text::new(mine);
            let (mut old, _) = split(saved);
            old.retain(|line| line.ending != Ending::None || !line.text.is_empty());
            let mut drawn = text.lines().to_vec();
            let moved = text.put_back(lines.clone(), &old, caret(0, 1));
            assert_eq!(text.whole(), whole, "{mine:?}");
            let fresh = text.lines()[moved.line..moved.line + moved.new].to_vec();
            drawn.splice(moved.line..moved.line + moved.old, fresh);
            assert_eq!(drawn, text.lines(), "{mine:?}");

            let (_, span) = text.undo().unwrap();
            assert_eq!((text.whole().as_str(), span), (mine, caret(0, 1)));
            text.redo().unwrap();
            assert_eq!(text.whole(), whole);
        }
    }

    #[test]
    fn typing_in_replaced_lines_can_no_longer_be_taken_back() {
        let mut text = Text::new("a\nb\nc\n");
        write(&mut text, 0, 1, "1");
        text.settle();
        write(&mut text, 1, 1, "2");
        text.settle();
        write(&mut text, 2, 1, "3");
        text.bring(1..2, &split("B\n").0[..1]);
        text.undo().unwrap();
        assert_eq!(text.whole(), "a1\nB\nc\n");
        assert!(text.undo().is_none());
    }

    #[test]
    fn the_end_of_a_file_stays_whole() {
        let mut text = Text::new("a\nb");
        text.bring(1..2, &split("b\nc\n").0[..2]);
        assert_eq!(text.whole(), "a\nb\nc\n");
        text.bring(0..4, &[]);
        assert_eq!(text.whole(), "");
        let mut text = Text::new("a\nb");
        text.bring(2..2, &split("c").0);
        assert_eq!(text.whole(), "a\nb\nc");
    }
}
