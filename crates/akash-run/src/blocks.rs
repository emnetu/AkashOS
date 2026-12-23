//! One file in three versions: what the agent changed in it, and what the person changed
//! there meanwhile.
//!
//! A block is a run of neighbouring lines that changed together. There is an unchanged line
//! between any two of them, so each can go into the file without the others.

use std::ops::Range;

use akash_diff::{diff_text, line_diff};
use akash_proto::{BlockStanding, DiffLine, DiffLineKind, LineEnding};
use serde::Serialize;

/// Blocks in one review. After that, every further file is a single one.
pub(crate) const BLOCKS: usize = 4000;
/// Lines shown in one review, and changed ones shown of a single block.
pub(crate) const LINES: usize = 4000;
const OF_BLOCK: usize = 60;
/// A longer line counts as several.
const LINE_BYTES: usize = 400;
/// Unchanged lines shown on each side of changed ones.
const AROUND: usize = 3;

/// One version of a file. `None` when it isn't there.
pub(crate) type Data<'a> = Option<&'a [u8]>;

/// Lines that take the place of others, both counted from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Edit {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

impl Edit {
    /// Whether both change the same lines, or lines next to each other.
    fn meets(&self, other: &Self) -> bool {
        self.old.start <= other.old.end && other.old.start <= self.old.end
    }
}

/// What changed between two versions of a file, from top to bottom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Edits {
    all: Vec<Edit>,
    /// Whether each can go in without the others.
    apart: bool,
}

impl Edits {
    /// A new file, a deleted one and one that can't be compared as text change as a whole.
    pub fn between(from: Data, to: Data) -> Self {
        let texts = from.and_then(text).zip(to.and_then(text));
        let range = |lines: Range<u32>| lines.start as usize..lines.end as usize;
        match texts.and_then(|(from, to)| line_diff(from, to).ok()) {
            Some(diff) => Self {
                all: diff
                    .hunks()
                    .map(|edit| Edit {
                        old: range(edit.before),
                        new: range(edit.after),
                    })
                    .collect(),
                apart: true,
            },
            None => Self {
                all: vec![Edit {
                    old: 0..lines(from).len(),
                    new: 0..lines(to).len(),
                }],
                apart: false,
            },
        }
    }

    pub fn within(mut self, room: &mut usize) -> Self {
        self.apart &= self.all.len() <= *room;
        *room = room.saturating_sub(self.blocks().len());
        self
    }

    pub fn blocks(&self) -> std::slice::Chunks<'_, Edit> {
        self.all.chunks(match self.apart {
            true => 1,
            false => self.all.len().max(1),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stands {
    Fits,
    ChangedMeanwhile,
    AlreadyThere,
}

pub(crate) struct Compared<'a> {
    agent: Data<'a>,
    /// The lines of the start, of the agent's version and of the one in the project now.
    sides: [Vec<&'a str>; 3],
    mine: Edits,
    yours: Edits,
    pub stands: Vec<Stands>,
    /// The project has changes in this file that aren't the agent's.
    pub others: bool,
}

/// What a block looks like.
pub(crate) struct Shown {
    pub lines: Vec<DiffLine>,
    pub more: u32,
    pub added: u32,
    pub removed: u32,
    pub standing: BlockStanding,
}

/// Only what can be shown as text.
fn text(data: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(data).ok()?;
    (!text.contains('\0')).then_some(text)
}

pub(crate) fn lines(data: Data<'_>) -> Vec<&str> {
    let text = data.and_then(text).unwrap_or_default();
    text.split_inclusive('\n').collect()
}

impl<'a> Compared<'a> {
    /// `mine` is what the agent changed between `start` and `agent`.
    pub fn new(start: Data<'a>, agent: Data<'a>, now: Data<'a>, mine: Edits) -> Self {
        let whole = if now == agent {
            Stands::AlreadyThere
        } else if now == start {
            Stands::Fits
        } else {
            Stands::ChangedMeanwhile
        };
        let mut compared = Self {
            agent,
            sides: [start, agent, now].map(lines),
            stands: vec![whole; mine.blocks().len()],
            others: whole == Stands::ChangedMeanwhile,
            mine,
            yours: Edits::between(start, now),
        };
        if compared.mine.apart && compared.yours.apart {
            compared.stand();
        }
        compared
    }

    fn stand(&mut self) {
        let [start, agent, now] = &self.sides;
        let (mine, yours) = (&self.mine.all, &self.yours.all);
        self.others = false;
        let (mut i, mut j) = (0, 0);
        while i < mine.len() {
            // Everything that meets, directly or through others, stands or falls together.
            let first = yours.get(j).map_or(usize::MAX, |edit| edit.old.start);
            let from = mine[i].old.start.min(first);
            let (own, theirs, mut to) = (i, j, from);
            loop {
                if let Some(edit) = mine.get(i).filter(|edit| edit.old.start <= to) {
                    to = to.max(edit.old.end);
                    i += 1;
                } else if let Some(edit) = yours.get(j).filter(|edit| edit.old.start <= to) {
                    to = to.max(edit.old.end);
                    j += 1;
                } else {
                    break;
                }
            }
            let with = |edits: &[Edit], side: &[&str]| {
                put(start, from..to, edits.iter().map(|edit| (edit, side)))
            };
            let stands = if theirs == j {
                Stands::Fits
            } else if with(&mine[own..i], agent) == with(&yours[theirs..j], now) {
                Stands::AlreadyThere
            } else {
                Stands::ChangedMeanwhile
            };
            self.others |= stands == Stands::ChangedMeanwhile;
            self.stands[own..i].fill(stands);
        }
        self.others |= j < yours.len();
    }

    /// The file as it is in the project now, with these blocks in it. A block takes the
    /// place of what the person changed there. `Some(None)` when the file goes away, and
    /// `None` when there is nothing to do.
    pub fn with(&self, chosen: &[usize]) -> Option<Option<Vec<u8>>> {
        let new = |block: &&usize| self.stands[**block] != Stands::AlreadyThere;
        let mut chosen: Vec<usize> = chosen.iter().filter(new).copied().collect();
        chosen.sort_unstable();
        if chosen.is_empty() {
            return None;
        }
        if !self.mine.apart {
            return Some(self.agent.map(<[u8]>::to_vec));
        }
        let [start, agent, now] = &self.sides;
        let mine: Vec<&Edit> = chosen.iter().map(|block| &self.mine.all[*block]).collect();
        let yours = self.yours.all.iter().filter(|edit| {
            let near = mine.partition_point(|own| own.old.end < edit.old.start);
            self.yours.apart && !mine.get(near).is_some_and(|own| own.meets(edit))
        });
        let mut edits: Vec<(&Edit, &[&str])> = yours.map(|edit| (edit, &now[..])).collect();
        edits.extend(mine.iter().map(|edit| (*edit, &agent[..])));
        edits.sort_by_key(|(edit, _)| edit.old.start);
        Some(Some(
            put(start, 0..start.len(), edits.into_iter()).into_bytes(),
        ))
    }

    /// Every block with its lines, as far as there is room.
    pub fn shown(&self, room: &mut usize) -> Vec<Shown> {
        let [start, agent, now] = &self.sides;
        let blocks = self.mine.blocks().zip(&self.stands).map(|(edits, stands)| {
            let (lines, more) = show(edits, start, agent, room);
            let standing = match stands {
                Stands::Fits => BlockStanding::Fits,
                Stands::AlreadyThere => BlockStanding::AlreadyThere,
                Stands::ChangedMeanwhile => {
                    let mut yours = &self.yours.all[..];
                    if self.mine.apart && self.yours.apart {
                        let from = yours.partition_point(|y| y.old.end < edits[0].old.start);
                        let to = yours.partition_point(|y| y.old.start <= edits[0].old.end);
                        yours = &yours[from..to];
                    }
                    let (yours, more) = show(yours, start, now, room);
                    BlockStanding::ChangedMeanwhile { yours, more }
                }
            };
            Shown {
                lines,
                more,
                added: edits.iter().map(|edit| edit.new.len() as u32).sum(),
                removed: edits.iter().map(|edit| edit.old.len() as u32).sum(),
                standing,
            }
        });
        blocks.collect()
    }
}

/// The lines in `range` after these edits, which are in order and don't meet. Each brings
/// the version its new lines are from.
fn put<'a>(
    start: &[&str],
    range: Range<usize>,
    edits: impl Iterator<Item = (&'a Edit, &'a [&'a str])>,
) -> String {
    let mut text = String::new();
    let mut at = range.start;
    for (edit, side) in edits {
        text.extend(start[at..edit.old.start].iter().copied());
        text.extend(side[edit.new.clone()].iter().copied());
        at = edit.old.end;
    }
    text.extend(start[at..range.end].iter().copied());
    text
}

/// These edits with unchanged lines around them, as far as there is room, and how many
/// changed lines are left out.
fn show(edits: &[Edit], old: &[&str], new: &[&str], room: &mut usize) -> (Vec<DiffLine>, u32) {
    let mut shown = Vec::new();
    let mut left = OF_BLOCK.min(*room);
    let changed = |edit: &Edit| edit.old.len() + edit.new.len();
    let mut more: usize = edits.iter().map(changed).sum();
    let mut last = 0;
    for (i, edit) in edits.iter().enumerate() {
        // Half of the room is for each side, unless the other one needs less.
        let needed: usize = new[edit.new.clone()].iter().map(|line| cost(line)).sum();
        let mut half = (left / 2).max(left.saturating_sub(needed));
        left -= half;
        let gone = as_far_as(&old[edit.old.clone()], &mut half);
        left += half;
        let come = as_far_as(&new[edit.new.clone()], &mut left);
        if gone + come == 0 {
            break;
        }
        more -= gone + come;

        let context =
            |at: usize, from: usize, to: usize| line(old[at], Some(at), Some(at + to - from));
        let short = |at: &usize| cost(old[*at]) == 1;
        let above = (last..edit.old.start).rev().take(AROUND);
        let above = above.take_while(short).count();
        let above = edit.old.start - above..edit.old.start;
        shown.extend(above.map(|at| context(at, edit.old.start, edit.new.start)));
        let first = shown.len();
        shown.extend(
            edit.old
                .clone()
                .take(gone)
                .map(|at| line(old[at], Some(at), None)),
        );
        shown.extend(
            edit.new
                .clone()
                .take(come)
                .map(|at| line(new[at], None, Some(at))),
        );
        let (removed, added) = shown[first..].split_at_mut(gone);
        for (removed, added) in removed.iter_mut().zip(added) {
            words(removed, added);
        }
        if gone + come < changed(edit) {
            break;
        }
        let next = edits.get(i + 1).map_or(old.len(), |next| next.old.start);
        let below = (edit.old.end..next).take(AROUND).take_while(short).count();
        last = edit.old.end + below;
        shown.extend((edit.old.end..last).map(|at| context(at, edit.old.end, edit.new.end)));
    }
    let used: usize = shown.iter().map(|line| cost(&line.text)).sum();
    *room = room.saturating_sub(used);
    (shown, more as u32)
}

fn cost(line: &str) -> usize {
    1 + line.len() / LINE_BYTES
}

/// How many of these lines there is room for.
fn as_far_as(lines: &[&str], room: &mut usize) -> usize {
    let fits = lines.iter().take_while(|line| match cost(line) {
        cost if cost <= *room => {
            *room -= cost;
            true
        }
        _ => false,
    });
    fits.count()
}

fn line(raw: &str, old: Option<usize>, new: Option<usize>) -> DiffLine {
    let (text, ending) = match raw.strip_suffix('\n') {
        Some(text) => match text.strip_suffix('\r') {
            Some(text) => (text, LineEnding::CrLf),
            None => (text, LineEnding::Lf),
        },
        None => (raw, LineEnding::None),
    };
    let number = |at: usize| at as u32 + 1;
    DiffLine {
        kind: match (old, new) {
            (Some(_), Some(_)) => DiffLineKind::Context,
            (Some(_), None) => DiffLineKind::Removal,
            _ => DiffLineKind::Addition,
        },
        old_line: old.map(number),
        new_line: new.map(number),
        text: text.into(),
        ending,
        changed: Vec::new(),
    }
}

/// Marks what differs in a line and the one that takes its place.
fn words(removed: &mut DiffLine, added: &mut DiffLine) {
    let hunks = diff_text(&removed.text, &added.text).unwrap_or_default();
    for found in hunks.into_iter().flat_map(|hunk| hunk.lines) {
        match found.kind {
            DiffLineKind::Removal => removed.changed = found.changed,
            DiffLineKind::Addition => added.changed = found.changed,
            DiffLineKind::Context => {}
        }
    }
}

#[cfg(test)]
mod tests;
