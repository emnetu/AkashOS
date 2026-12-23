//! What someone changed last in a file, so that they find it again after a break.
//!
//! The browser keeps the numbers of the lines and a mark for each, never what they say: a
//! saved text has its one place on disk.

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

impl Found {
    /// Lines came or went, and each of these stands somewhere else now.
    pub fn follow(&mut self, now: impl Fn(usize) -> usize) {
        for line in self.lines.iter_mut().chain([&mut self.stopped]) {
            *line = now(*line);
        }
    }
}

impl Last {
    /// What stands in `after` and didn't in `before`. Where something was only taken out, it
    /// is the line that follows.
    pub fn between(before: &[Line], after: &[Line], at_ms: i64) -> Option<Self> {
        let end = after.len().checked_sub(1)?;
        let stretch = |new: std::ops::Range<usize>| {
            let from = new.start.min(end);
            let marks = after[from..new.end.max(from + 1)].iter().map(mark);
            Stretch {
                from,
                marks: marks.collect(),
            }
        };
        let hunks = hunks(before, after).into_iter();
        let stretches: Vec<_> = hunks.map(|hunk| stretch(hunk.new)).collect();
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
        let last = found.last()?;
        let mut said = last.iter().rev().filter(|line| has_words(&lines[**line]));
        let stopped = *said.next().or(last.last())?;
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
}
