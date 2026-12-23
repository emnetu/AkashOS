//! Characters that whoever reads a text doesn't see. The person approves what they see, so an
//! agent can't add any, except where a script or an emoji needs them. The review marks those.

use std::{collections::BTreeMap, ops::Range};

use akash_diff::line_diff;
use akash_proto::Unseen;

use crate::names::hidden;

/// Persian, Arabic and emoji need these between their characters.
fn joins(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}')
}

/// Whether it belongs in a sentence that the person reads.
pub(crate) fn readable(c: char) -> bool {
    !c.is_control() && (!hidden(c) || joins(c))
}

/// Whether the person would read nothing at all.
pub(crate) fn blank(text: &str) -> bool {
    let nothing = |c: char| c.is_whitespace() || c.is_control() || hidden(c);
    text.chars().all(nothing)
}

/// The first one that an agent may not write: nothing needs it there, and the lines whose
/// place it takes didn't have it.
pub(crate) fn added(was: &str, now: &str) -> Option<Unseen> {
    let (old, new) = (lines(was), lines(now));
    bad(&new, 0..new.len()).next()?;
    let range = |lines: Range<u32>| lines.start as usize..lines.end as usize;
    let edits: Vec<_> = match line_diff(was, now) {
        Ok(diff) => diff
            .hunks()
            .map(|edit| (range(edit.before), range(edit.after)))
            .collect(),
        // A zero byte, or too many lines to compare.
        Err(_) => vec![(0..old.len(), 0..new.len())],
    };
    edits.into_iter().find_map(|(before, after)| {
        let mut known = BTreeMap::new();
        for unseen in bad(&old, before) {
            *known.entry(unseen.char).or_insert(0) += 1;
        }
        bad(&new, after).find(|unseen| match known.get_mut(&unseen.char) {
            Some(count @ 1..) => {
                *count -= 1;
                false
            }
            _ => true,
        })
    })
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn bad(lines: &[&str], some: Range<usize>) -> impl Iterator<Item = Unseen> {
    let all = in_lines(lines, some);
    all.filter_map(|(unseen, needed)| (!needed).then_some(unseen))
}

/// Everything to mark in some of a file's lines.
pub(crate) fn marks(lines: &[&str], some: Range<usize>) -> impl Iterator<Item = Unseen> {
    in_lines(lines, some).map(|(unseen, _)| unseen)
}

fn in_lines(lines: &[&str], some: Range<usize>) -> impl Iterator<Item = (Unseen, bool)> {
    some.flat_map(|line| {
        let found = in_line(lines[line]).into_iter();
        // At the beginning of a file it only says how the file is encoded.
        let found = found.filter(move |(at, c, _)| (line, *at, *c) != (0, 0, '\u{feff}'));
        found.map(move |(at, char, needed)| {
            let (line, at) = (line as u32 + 1, at as u32);
            (Unseen { line, at, char }, needed)
        })
    })
}

/// Each with its position, and whether something in the line needs it.
fn in_line(line: &str) -> Vec<(usize, char, bool)> {
    let ended = line.strip_suffix("\r\n").or(line.strip_suffix('\n'));
    let mut found: Vec<(usize, char, bool)> = Vec::new();
    // Between two plain characters they only make a name that looks like another one.
    let mut beside_foreign = false;
    let mut since_seen = 0;
    for (at, c) in ended.unwrap_or(line).chars().enumerate() {
        if joins(c) {
            found.push((at, c, beside_foreign));
        } else if c != '\t' && !readable(c) {
            found.push((at, c, false));
        } else {
            // This one passes for an ordinary space.
            let odd = !c.is_ascii() && c.is_whitespace() || c == '\u{2800}';
            beside_foreign = !c.is_ascii() && !odd;
            for (_, c, needed) in &mut found[since_seen..] {
                *needed |= beside_foreign && joins(*c);
            }
            if odd {
                found.push((at, c, true));
            }
            since_seen = found.len();
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_adds_only_what_a_script_or_an_emoji_needs() {
        for text in [
            "const { \u{3164} } = globalThis;",
            "let a\u{200b}b;",
            "// A note.\u{2028}run();",
            "// A note.\u{85}run();",
            "// A note.\rrun();",
            "fine\u{e0041}",
            "a\u{202e}b",
            "is\u{200c}Admin",
            "is\u{200c}\u{200d}Admin",
            "\u{fe0f}",
            "a\u{a0}\u{200d}b",
            "a\0",
            "a\u{feff}",
        ] {
            assert!(added("", text).is_some(), "{text:?}");
        }
        for text in [
            "می\u{200c}خواهم",
            "👩\u{200d}💻 ✔\u{fe0f} 1\u{fe0f}\u{20e3}",
            "C’est fini\u{202f}!",
            "\u{feff}one\r\n\ttwo\r\n",
        ] {
            assert_eq!(added("", text), None, "{text:?}");
        }
    }

    #[test]
    fn what_was_there_may_stay_but_not_move() {
        let was = "one\u{200b}\ntwo\nthree\n";
        for now in [
            "one\u{200b}!\ntwo\nthree\n",
            "one\ntwo\n",
            "zero\none\u{200b}\n",
        ] {
            assert_eq!(added(was, now), None, "{now:?}");
        }
        let line = |now: &str| added(was, now).map(|unseen| unseen.line);
        assert_eq!(line("one\ntwo\nthree\u{200b}\n"), Some(3));
        assert_eq!(line("one\u{200b}\u{200b}\ntwo\nthree\n"), Some(1));
    }

    #[test]
    fn a_mark_says_where_the_character_is() {
        let lines = ["\u{feff}é\u{200d}\n", "\ta\u{a0}b\u{200b}\r\n", "plain\n"];
        let marks: Vec<_> = marks(&lines, 0..3)
            .map(|unseen| (unseen.line, unseen.at, unseen.char))
            .collect();
        let expected = [(1, 2, '\u{200d}'), (2, 2, '\u{a0}'), (2, 4, '\u{200b}')];
        assert_eq!(marks, expected);
    }
}
