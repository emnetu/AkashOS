//! What someone changed last in a file, so that they find it again after a break.
//!
//! The browser keeps the numbers of the lines and a mark for each, never what they say: a
//! saved text has its one place on disk.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::{merge::hunks, text::Line};

/// More lines than this help nobody to find their way.
const MOST: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    pub at_ms: i64,
    stretches: Vec<Stretch>,
}

/// Lines below each other that were changed together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stretch {
    from: usize,
    marks: Vec<u32>,
}

/// Where the last changes stand now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub lines: Vec<usize>,
    /// Where someone stopped: the last of these lines with a word in it.
    pub stopped: usize,
    /// When that was. 0 if nobody knows.
    pub at_ms: i64,
}

/// The line where someone stopped who made `after` out of `before`.
pub fn stopped(before: &[Line], after: &[Line]) -> Option<usize> {
    let last = hunks(before, after).pop()?;
    last_said(after, there(last.new, after.len()))
}

impl Found {
    /// Lines came or went, and each of these stands somewhere else now.
    pub fn follow(&mut self, now: impl Fn(usize) -> usize) {
        for line in self.lines.iter_mut().chain([&mut self.stopped]) {
            *line = now(*line);
        }
    }
}

impl Last {
    /// What stands in `after` and didn't in `before`.
    pub fn between(before: &[Line], after: &[Line], at_ms: i64) -> Option<Self> {
        let stretch = |new: Range<usize>| {
            let lines = there(new, after.len());
            Some(Stretch {
                from: lines.start,
                marks: after.get(lines)?.iter().map(mark).collect(),
            })
        };
        let hunks = hunks(before, after).into_iter();
        let stretches: Vec<_> = hunks.filter_map(|hunk| stretch(hunk.new)).collect();
        let count: usize = stretches.iter().map(|it| it.marks.len()).sum();
        (1..=MOST)
            .contains(&count)
            .then_some(Self { at_ms, stretches })
    }

    /// Someone else may have changed the file since. What can't be found again is left out.
    pub fn find(&self, lines: &[Line]) -> Option<Found> {
        let marks: Vec<u32> = lines.iter().map(mark).collect();
        let found = self.stretches.iter().map(|it| it.find(lines, &marks));
        let found: Vec<_> = found.filter(|lines| !lines.is_empty()).collect();
        let stopped = last_said(lines, found.last()?.iter().copied())?;
        let mut lines = found.concat();
        lines.sort_unstable();
        lines.dedup();
        let at_ms = self.at_ms;
        Some(Found {
            lines,
            stopped,
            at_ms,
        })
    }
}

impl Stretch {
    fn find(&self, lines: &[Line], marks: &[u32]) -> Vec<usize> {
        let place = |from: usize| from..from + self.marks.len();
        let stands = |from: &usize| marks.get(place(*from)) == Some(&self.marks[..]);
        if stands(&self.from) {
            return place(self.from).collect();
        }
        // A lone bracket stands in many places.
        let moved = (0..marks.len())
            .filter(stands)
            .min_by_key(|from| from.abs_diff(self.from))
            .filter(|from| lines[place(*from)].iter().any(has_words));
        if let Some(from) = moved {
            return place(from).collect();
        }
        let own = place(self.from).zip(&self.marks);
        own.filter(|(line, mark)| marks.get(*line) == Some(mark) && has_words(&lines[*line]))
            .map(|(line, _)| line)
            .collect()
    }
}

/// The lines where something changed. If it was only taken out, the one that follows.
fn there(new: Range<usize>, count: usize) -> Range<usize> {
    let from = new.start.min(count.saturating_sub(1));
    from..new.end.max(from + 1)
}

/// Where someone stopped who changed these lines: in the last one with a word in it.
fn last_said(
    lines: &[Line],
    mut changed: impl DoubleEndedIterator<Item = usize> + Clone,
) -> Option<usize> {
    let end = changed.clone().next_back();
    changed
        .rfind(|line| lines.get(*line).is_some_and(has_words))
        .or(end)
}

fn has_words(line: &Line) -> bool {
    line.text.contains(char::is_alphanumeric)
}

/// Tells one line from another (FNV-1a). It has to stay the same from one version of AkashOS
/// to the next, which the hash of the standard library doesn't promise.
fn mark(line: &Line) -> u32 {
    line.text.bytes().fold(0x811c_9dc5, |mark, byte| {
        (mark ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

#[cfg(test)]
mod tests {
    use super::super::text::split;
    use super::*;

    const BEFORE: &str = "fn board() {\n    six();\n}\n\nfn times() {\n    old();\n}\n";
    const AFTER: &str = "fn board() {\n    six();\n    seven();\n}\n\nfn times() {\n    new();\n    // in minutes\n}\n";

    fn lines(text: &str) -> Vec<Line> {
        split(text).0
    }

    fn last(before: &str, after: &str) -> Option<Last> {
        Last::between(&lines(before), &lines(after), 0)
    }

    fn found(last: &Last, now: &str) -> Option<(Vec<usize>, usize)> {
        let found = last.find(&lines(now))?;
        Some((found.lines, found.stopped))
    }

    #[test]
    fn what_was_changed_is_found_again() {
        let last = last(BEFORE, AFTER).unwrap();
        assert_eq!(found(&last, AFTER), Some((vec![2, 6, 7], 7)));

        let moved = format!("// Departures\n\n{AFTER}");
        assert_eq!(found(&last, &moved), Some((vec![4, 8, 9], 9)));

        // Someone else took the first change out and rewrote a line of the other.
        let theirs = AFTER
            .replace("    seven();\n", "    six();\n")
            .replace("// in minutes", "// in seconds");
        assert_eq!(found(&last, &theirs), Some((vec![6], 6)));
        assert_eq!(found(&last, "fn other() {}\n"), None);
    }

    #[test]
    fn a_line_without_words_is_never_guessed() {
        let last = last("one\ntwo\n", "one\n}\ntwo\n").unwrap();
        assert_eq!(found(&last, "one\n}\ntwo\n"), Some((vec![1], 1)));
        assert_eq!(found(&last, "one\ntwo\n}\n"), None);
    }

    #[test]
    fn what_was_taken_out_leaves_the_line_after_it() {
        let middle = last("one\ntwo\nthree\n", "one\nthree\n").unwrap();
        assert_eq!(found(&middle, "one\nthree\n"), Some((vec![1], 1)));
        let end = last("one\ntwo", "one").unwrap();
        assert_eq!(found(&end, "one"), Some((vec![0], 0)));
    }

    #[test]
    fn nothing_and_everything_are_no_place() {
        assert_eq!(last(AFTER, AFTER), None);
        assert_eq!(last("", &"a line\n".repeat(MOST + 1)), None);
    }

    #[test]
    fn someone_stopped_in_the_last_line_with_a_word() {
        let stopped = |before: &str, after: &str| stopped(&lines(before), &lines(after));
        assert_eq!(stopped(BEFORE, AFTER), Some(7));
        assert_eq!(stopped("one\n", "one\ntwo {\n}\n"), Some(1));
        assert_eq!(stopped("one\n", "one\n}\n"), Some(1));
        assert_eq!(stopped("", &"a line\n".repeat(MOST + 1)), Some(MOST));
        assert_eq!(stopped("one\n", ""), Some(0));
        assert_eq!(stopped(AFTER, AFTER), None);
    }
}
