//! Brings together what two people, or a person and a program, did to the same file.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

use super::text::Line;

/// Lines of one text that stand in place of lines of another. One side can be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

struct Lines<'a>(&'a [Line]);

impl<'a> TokenSource for Lines<'a> {
    type Token = &'a Line;
    type Tokenizer = std::slice::Iter<'a, Line>;

    fn tokenize(&self) -> Self::Tokenizer {
        self.0.iter()
    }

    fn estimate_tokens(&self) -> u32 {
        self.0.len().try_into().unwrap_or(u32::MAX)
    }
}

pub fn hunks(old: &[Line], new: &[Line]) -> Vec<Hunk> {
    let input = InternedInput::new(Lines(old), Lines(new));
    let diff = Diff::compute(Algorithm::Histogram, &input);
    let wide = |range: Range<u32>| range.start as usize..range.end as usize;
    diff.hunks()
        .map(|hunk| Hunk {
            old: wide(hunk.before),
            new: wide(hunk.after),
        })
        .collect()
}

/// Lines that both sides changed, each in its own way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    pub base: Range<usize>,
    pub mine: Range<usize>,
    pub theirs: Range<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merge {
    /// What to put where in my text, in order: `old` counts in mine as it is now, `new` in
    /// theirs. None of it touches what I changed.
    pub bring: Vec<Hunk>,
    pub clashes: Vec<Clash>,
}

/// Compares what became of `base` on both sides.
pub fn merge(base: &[Line], mine: &[Line], theirs: &[Line]) -> Merge {
    let ours = hunks(base, mine);
    let others = hunks(base, theirs);
    let (mut a, mut b) = (ours.iter().peekable(), others.iter().peekable());
    let mut merge = Merge::default();
    // How far each side has moved away from the base so far.
    let (mut here, mut there) = (0isize, 0isize);
    loop {
        let (mut range, mut both) = match (a.peek(), b.peek()) {
            (_, None) => break,
            (Some(x), Some(y)) if first(&x.old, &y.old) => (x.old.clone(), (true, false)),
            (_, Some(y)) => (y.old.clone(), (false, true)),
        };
        let (start_here, start_there) = (here, there);
        // Takes in everything that overlaps, from either side.
        loop {
            if let Some(x) = a.next_if(|x| meets(&range, &x.old)) {
                range = range.start.min(x.old.start)..range.end.max(x.old.end);
                here += grown(x);
                both.0 = true;
            } else if let Some(y) = b.next_if(|y| meets(&range, &y.old)) {
                range = range.start.min(y.old.start)..range.end.max(y.old.end);
                there += grown(y);
                both.1 = true;
            } else {
                break;
            }
        }
        let own = moved(range.start, start_here)..moved(range.end, here);
        let other = moved(range.start, start_there)..moved(range.end, there);
        match both {
            (false, true) => merge.bring.push(Hunk {
                old: own,
                new: other,
            }),
            (true, true) if mine[own.clone()] != theirs[other.clone()] => {
                merge.clashes.push(Clash {
                    base: range,
                    mine: own,
                    theirs: other,
                });
            }
            _ => {}
        }
    }
    merge
}

fn first(a: &Range<usize>, b: &Range<usize>) -> bool {
    (a.start, a.end) <= (b.start, b.end)
}

/// Neighbouring lines don't collide. Two insertions at the same spot do, because nobody
/// knows which one comes first.
fn meets(a: &Range<usize>, b: &Range<usize>) -> bool {
    a == b || (a.start < b.end && b.start < a.end)
}

fn grown(hunk: &Hunk) -> isize {
    hunk.new.len() as isize - hunk.old.len() as isize
}

fn moved(line: usize, by: isize) -> usize {
    line.checked_add_signed(by).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::text::{Text, split};
    use super::*;

    fn lines(text: &str) -> Vec<Line> {
        split(text).0
    }

    /// What a draft becomes, and how many places need the person.
    fn merged(base: &str, mine: &str, theirs: &str) -> (String, usize) {
        let merge = merge(&lines(base), &lines(mine), &lines(theirs));
        let mut text = Text::new(mine);
        let other = lines(theirs);
        for hunk in merge.bring.iter().rev() {
            text.bring(hunk.old.clone(), &other[hunk.new.clone()]);
        }
        (text.whole(), merge.clashes.len())
    }

    #[test]
    fn different_lines_come_together() {
        let base = "a\nb\nc\nd\ne\n";
        assert_eq!(merged(base, "A\nb\nc\nd\ne\n", base), ("A\nb\nc\nd\ne\n".into(), 0));
        assert_eq!(merged(base, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n"), ("A\nb\nc\nd\nE\n".into(), 0));
        assert_eq!(
            merged(base, "a\nnew\nb\nc\nd\ne\n", "a\nb\nd\ne\nlast\n"),
            ("a\nnew\nb\nd\ne\nlast\n".into(), 0)
        );
        // Neighbours.
        assert_eq!(merged(base, "a\nB\nc\nd\ne\n", "a\nb\nC\nd\ne\n"), ("a\nB\nC\nd\ne\n".into(), 0));
    }

    #[test]
    fn the_same_line_waits_for_the_person() {
        let base = "a\nb\nc\n";
        assert_eq!(merged(base, "a\nmine\nc\n", "a\ntheirs\nc\n"), ("a\nmine\nc\n".into(), 1));
        assert_eq!(merged(base, "a\nsame\nc\n", "a\nsame\nc\n"), ("a\nsame\nc\n".into(), 0));
        assert_eq!(merged(base, "a\nx\nb\nc\n", "a\ny\nb\nc\n"), ("a\nx\nb\nc\n".into(), 1));
        assert_eq!(merged(base, "", "a\nB\nc\n"), ("".into(), 1));
        let found = merge(&lines(base), &lines("0\na\nmine\nc\n"), &lines("a\ntheirs\nmore\nc\n"));
        assert_eq!(
            found.clashes,
            [Clash {
                base: 1..2,
                mine: 2..3,
                theirs: 1..3
            }]
        );
    }

    #[test]
    fn one_clash_keeps_the_rest_apart() {
        let base = "a\nb\nc\nd\ne\nf\ng\n";
        let (text, clashes) = merged(base, "a\nB1\nc\nd\ne\nf\ng\n", "0\na\nB2\nc\nd\ne\nF\ng\n");
        assert_eq!((text.as_str(), clashes), ("0\na\nB1\nc\nd\ne\nF\ng\n", 1));
    }

    #[test]
    fn many_lines_are_compared_at_once() {
        let base: String = (0..20_000).map(|n| format!("{n}\n")).collect();
        let theirs = base.replace("\n19999\n", "\nlast\n");
        let (text, clashes) = merged(&base, &format!("first\n{base}"), &theirs);
        assert_eq!(clashes, 0);
        assert!(text.starts_with("first\n0\n") && text.ends_with("19998\nlast\n"));
    }
}
