//! What someone typed into a file, and what is saved of it.
//!
//! Three texts count: the file on disk, the one that the typing began from, and what stands
//! here now. While all three are known, nothing that was typed gets lost, and nothing that
//! someone else saved is overwritten without a word.

use std::ops::Range;

use leptos::prelude::*;

use super::{
    away::Break,
    last::{Found, Last, stopped},
    merge::{Clash, Hunk, Merge, hunks, merge, rebase, waiting},
    state::File,
    text::{How, Line, Moved, Span, Spot, Text, behind, join, same},
};
use crate::canvas::cards::format::capital;

/// How long a sentence stays at least.
const READING_MS: f64 = 4_000.0;

/// How what stands here compares with the file on disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Standing {
    #[default]
    Saved,
    Draft,
    /// Someone else saved a line that was changed here too.
    Two,
}

/// What just happened to a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub text: String,
    /// Whether it tells of a choice between two versions, which can be undone.
    pub is_choice: bool,
    /// When the next letter may take it away.
    until: f64,
}

/// What a file has besides its text, now that someone can type into it.
#[derive(Clone, Copy)]
pub struct Draft {
    pub standing: RwSignal<Standing>,
    /// Where someone has to choose between two versions.
    pub clashes: RwSignal<Vec<Clash>>,
    pub note: RwSignal<Option<Note>>,
    /// Goes up with every change that was made here.
    pub edits: RwSignal<u32>,
    pub saving: RwSignal<bool>,
    /// The revision that the last save from here led to, while it is the one on disk.
    pub wrote: RwSignal<Option<String>>,
    /// Someone pressed save again before the last one was done.
    pub again: StoredValue<bool>,
    /// The edits that were counted, and when.
    pub typed: StoredValue<(u32, i64)>,
    /// What the last save from here changed.
    pub last: StoredValue<Option<Last>>,
    /// Since when someone was away who comes back to this file, until they type again.
    pub back: RwSignal<Option<Break>>,
    /// What they find marked then.
    pub marked: RwSignal<Option<Found>>,
    /// Changes that aren't drawn yet.
    moves: StoredValue<Vec<Moved>>,
    disk: RwSignal<Disk, LocalStorage>,
    before: StoredValue<Option<Before>, LocalStorage>,
}

#[derive(Default)]
struct Disk {
    saved: Vec<Line>,
    /// What the typing began from. It differs from `saved` where someone has to choose.
    base: Vec<Line>,
}

/// What stood here before a choice.
struct Before {
    mine: Vec<Line>,
    base: Vec<Line>,
    span: Span,
}

impl Draft {
    pub fn new() -> Self {
        Self {
            standing: RwSignal::new(Standing::Saved),
            clashes: RwSignal::new(Vec::new()),
            note: RwSignal::new(None),
            edits: RwSignal::new(0),
            saving: RwSignal::new(false),
            wrote: RwSignal::new(None),
            again: StoredValue::new(false),
            typed: StoredValue::new((0, 0)),
            last: StoredValue::new(None),
            back: RwSignal::new(None),
            marked: RwSignal::new(None),
            moves: StoredValue::new(Vec::new()),
            disk: RwSignal::new_local(Disk::default()),
            before: StoredValue::new_local(None),
        }
    }

    pub fn is_open(&self) -> bool {
        self.standing.get_untracked() != Standing::Saved
    }

    /// The text that the typing began from.
    pub fn base(&self) -> String {
        self.disk.with_untracked(|disk| join(&disk.base, false))
    }

    /// The file on disk, as far as this window knows.
    pub fn on_disk(&self) -> Vec<Line> {
        self.disk.with(|disk| disk.saved.clone())
    }

    /// Something new can come while someone types, so it stays long enough to be read.
    pub fn say(&self, text: impl Into<String>) {
        self.note.set(Some(Note {
            text: text.into(),
            is_choice: false,
            until: now() + READING_MS,
        }));
    }

    /// A choice can be undone until the next letter, because then it is no longer the last
    /// thing that happened.
    fn say_chosen(&self, text: impl Into<String>) {
        self.note.set(Some(Note {
            text: text.into(),
            is_choice: true,
            until: 0.0,
        }));
    }
}

impl File {
    // Typing.

    /// Puts text in place of a piece of the file, with the caret behind it.
    pub fn write(&self, from: Spot, to: Spot, text: &str, how: How) {
        let before = self.span.get_untracked();
        let put = |own: &mut Text| own.replace(from, to, text, how, before);
        if let Some(moved) = self.text.try_update_value(put) {
            self.changed(moved, Span::caret(behind(from, text)));
        }
    }

    pub fn undo(&self) {
        let was_choice = |note: &Option<Note>| note.as_ref().is_some_and(|note| note.is_choice);
        if self.draft.note.with_untracked(was_choice) {
            self.undo_choice();
            return;
        }
        if let Some((moved, span)) = self.text.try_update_value(Text::undo).flatten() {
            self.changed(moved, span);
        }
    }

    pub fn redo(&self) {
        if let Some((moved, span)) = self.text.try_update_value(Text::redo).flatten() {
            self.changed(moved, span);
        }
    }

    pub(super) fn changed(&self, moved: Moved, span: Span) {
        self.draft.moves.update_value(|moves| moves.push(moved));
        self.span.set(span);
        self.compare();
        self.go_on();
        let is_over = |note: &Option<Note>| note.as_ref().is_some_and(|note| note.until < now());
        if self.draft.note.with_untracked(is_over) {
            self.draft.note.set(None);
        }
        self.draft.edits.update(|edits| *edits += 1);
    }

    /// What changed since the lines were last drawn.
    pub fn take_moves(&self) -> Vec<Moved> {
        self.draft
            .moves
            .try_update_value(std::mem::take)
            .unwrap_or_default()
    }

    /// What was changed here last, saved or not.
    pub fn last_change(&self) -> Option<Last> {
        let (_, at_ms) = self.draft.typed.get_value();
        match self.draft.is_open() {
            true => self
                .text
                .with_value(|text| self.changes(text.lines(), at_ms)),
            false => self.draft.last.get_value(),
        }
    }

    /// The line of the last thing that was typed here and isn't saved.
    pub fn stopped(&self) -> Option<usize> {
        let find = |disk: &Disk| {
            self.text
                .with_value(|text| stopped(&disk.base, text.lines()))
        };
        self.draft.disk.with_untracked(find)
    }

    /// Marks what was changed here last for someone who was away, until they type again.
    pub fn welcome(&self, gone: Break) {
        let last = self.last_change();
        let find = |last: Last| self.text.with_value(|text| last.find(text.lines()));
        self.draft.marked.set(last.and_then(find));
        self.draft.back.set(Some(gone));
    }

    /// Whoever types again needs no welcome.
    pub fn go_on(&self) {
        if self.draft.back.with_untracked(Option::is_some) {
            self.draft.back.set(None);
            self.draft.marked.set(None);
        }
    }

    /// What someone typed to arrive at this text, without what others saved meanwhile.
    pub fn changes(&self, text: &[Line], at_ms: i64) -> Option<Last> {
        self.draft
            .disk
            .with_untracked(|disk| Last::between(&disk.base, text, at_ms))
    }

    // The file on disk.

    /// This revision is on disk now. A save before it can't be undone any more.
    pub fn is_at(&self, revision: String) {
        let is_older = |wrote: &Option<String>| wrote.as_ref().is_some_and(|it| *it != revision);
        if self.draft.wrote.with_untracked(is_older) {
            self.draft.wrote.set(None);
        }
        self.revision.set_value(revision);
    }

    /// The save that can be undone. While something else was typed it would only be a riddle
    /// what that does.
    pub fn last_save(&self) -> Option<String> {
        let is_there = self.draft.standing.get() == Standing::Saved && !self.gone.get();
        self.draft.wrote.get().filter(|_| is_there)
    }

    /// The first text of a file, with nothing typed yet.
    pub fn begin(&self, text: Text) {
        let lines = text.lines().to_vec();
        self.text.set_value(text);
        self.saved(lines);
    }

    /// This is on disk now, and what stands here goes on from it.
    pub fn saved(&self, lines: Vec<Line>) {
        self.draft.disk.set(Disk {
            base: lines.clone(),
            saved: lines,
        });
        self.text.update_value(Text::settle);
        self.compare();
    }

    /// The service ends a file the way it ended before.
    pub fn end_like(&self, lines: &[Line]) {
        let before = self.span.get_untracked();
        let end = |text: &mut Text| text.end_like(lines, before);
        if self.text.try_update_value(end) == Some(true) {
            self.span
                .set(self.text.with_value(|text| text.clamp_span(before)));
            self.turn.update(|turn| *turn += 1);
        }
    }

    /// A text that was typed before the window closed.
    pub fn resume(&self, mine: Text, base: Vec<Line>) {
        self.text.set_value(mine);
        self.saved(base);
    }

    /// Someone else saved the file.
    pub fn hear(&self, theirs: Vec<Line>) {
        let is_draft = self.draft.is_open();
        let came = self.meet(theirs);
        if self.draft.standing.get_untracked() == Standing::Two {
            // The two versions speak for themselves.
            self.draft.note.set(None);
        } else if let Some(came) = came {
            let told = match is_draft {
                true => format!("{came} Your draft stayed put."),
                false => came,
            };
            self.draft.say(told);
        }
    }

    /// Brings in what someone else changed. What was typed here stays, also where both
    /// changed the same lines. Says what came.
    pub fn meet(&self, theirs: Vec<Line>) -> Option<String> {
        let is_draft = self.draft.is_open();
        let found = self.text.with_value(|text| {
            self.draft.disk.with_untracked(|disk| match is_draft {
                true => merge(&disk.base, text.lines(), &theirs),
                false => Merge {
                    bring: hunks(text.lines(), &theirs),
                    clashes: Vec::new(),
                },
            })
        });
        let mut span = self.span.get_untracked();
        for hunk in found.bring.iter().rev() {
            let new = &theirs[hunk.new.clone()];
            let bring = |text: &mut Text| text.bring(hunk.old.clone(), new);
            let Some(moved) = self.text.try_update_value(bring) else {
                continue;
            };
            span = Span {
                anchor: moved.map(span.anchor),
                head: moved.map(span.head),
            };
            // The line someone looks at stays where it is, although lines came or went
            // above it.
            let follow = |line: usize| moved.map(Spot::new(line, 0)).line;
            self.top.update_value(|top| {
                if let Some(top) = top {
                    top.line = follow(top.line);
                }
            });
            if self.draft.marked.with_untracked(Option::is_some) {
                let marked = self.draft.marked;
                marked.update(|marked| marked.iter_mut().for_each(|it| it.follow(follow)));
            }
        }
        self.draft.disk.update(|disk| {
            disk.base = rebase(&disk.base, &theirs, &found.clashes);
            disk.saved = theirs;
        });
        self.draft.before.set_value(None);
        self.compare();
        if !found.bring.is_empty() {
            self.span
                .set(self.text.with_value(|text| text.clamp_span(span)));
            self.turn.update(|turn| *turn += 1);
        }
        said(&found.bring)
    }

    // Choosing between two versions.

    /// The saved lines at one place and the ones here, at most so many of each.
    pub fn versions(&self, place: &Clash, most: usize) -> (Vec<String>, Vec<String>) {
        let some = |lines: &[Line], range: &Range<usize>| {
            let lines = lines.get(range.clone()).unwrap_or_default().iter();
            lines
                .take(most)
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
        };
        let disk = self.draft.disk;
        (
            disk.with_untracked(|disk| some(&disk.saved, &place.theirs)),
            self.text.with_value(|text| some(text.lines(), &place.mine)),
        )
    }

    /// Takes the saved lines at one place. Whatever else was typed stays.
    pub fn use_saved(&self, place: &Clash) {
        self.choose(|disk, text| {
            let lines = disk.saved[place.theirs.clone()].to_vec();
            text.bring(place.mine.clone(), &lines);
            disk.base.splice(place.base.clone(), lines);
        });
        let which = spoken(&place.theirs);
        self.draft.say_chosen(format!(
            "Saved {which} brought into your draft. Other lines are untouched."
        ));
    }

    pub fn keep_mine(&self, place: &Clash) {
        self.choose(|disk, _| {
            let lines = disk.saved[place.theirs.clone()].to_vec();
            disk.base.splice(place.base.clone(), lines);
        });
        self.draft
            .say_chosen("Kept your draft. Saving will replace what the other one wrote.");
    }

    pub fn use_all_saved(&self) {
        self.choose(|disk, text| {
            text.exchange(disk.saved.clone());
            disk.base = disk.saved.clone();
        });
        self.draft
            .say_chosen("Using the saved file. Undo brings back your draft.");
    }

    pub fn undo_choice(&self) {
        let before = self.draft.before.try_update_value(Option::take).flatten();
        let Some(before) = before else { return };
        self.choose(|disk, text| {
            text.exchange(before.mine);
            disk.base = before.base;
        });
        self.span.set(before.span);
        self.draft.before.set_value(None);
        self.draft.note.set(None);
    }

    fn choose(&self, choice: impl FnOnce(&mut Disk, &mut Text)) {
        let span = self.span.get_untracked();
        let mine = self.text.with_value(|text| text.lines().to_vec());
        let base = self.draft.disk.with_untracked(|disk| disk.base.clone());
        self.draft
            .before
            .set_value(Some(Before { mine, base, span }));
        self.text.update_value(|text| {
            self.draft.disk.update(|disk| choice(disk, text));
        });
        self.span
            .set(self.text.with_value(|text| text.clamp_span(span)));
        self.compare();
        self.turn.update(|turn| *turn += 1);
    }

    /// Finds out whether what stands here is saved.
    fn compare(&self) {
        let draft = self.draft;
        let mut is_same = false;
        let clashes = self.text.with_value(|text| {
            draft.disk.with_untracked(|disk| {
                is_same = same(text.lines(), &disk.saved);
                match is_same || same(&disk.base, &disk.saved) {
                    true => Vec::new(),
                    false => waiting(&disk.base, text.lines(), &disk.saved),
                }
            })
        });
        let is_older = |disk: &Disk| !same(&disk.base, &disk.saved);
        if is_same && draft.disk.with_untracked(is_older) {
            draft.disk.update(|disk| disk.base = disk.saved.clone());
        }
        let standing = match (is_same, clashes.is_empty()) {
            (true, _) => Standing::Saved,
            (_, true) => Standing::Draft,
            _ => Standing::Two,
        };
        if draft.clashes.with_untracked(|known| *known != clashes) {
            draft.clashes.set(clashes);
        }
        if draft.standing.get_untracked() != standing {
            draft.standing.set(standing);
        }
    }
}

fn now() -> f64 {
    window().performance().map_or(0.0, |clock| clock.now())
}

/// "Line 8 was saved from elsewhere."
fn said(bring: &[Hunk]) -> Option<String> {
    let [hunk] = bring else {
        let count = bring.len();
        return (count > 0).then(|| format!("{count} places were saved from elsewhere."));
    };
    let (range, what) = match hunk.new.is_empty() {
        true => (&hunk.old, "removed elsewhere"),
        false => (&hunk.new, "saved from elsewhere"),
    };
    let was = if range.len() == 1 { "was" } else { "were" };
    Some(format!("{} {was} {what}.", capital(&spoken(range))))
}

/// "line 8" or "lines 8 to 10", counted from one.
pub fn spoken(range: &Range<usize>) -> String {
    match range.len() {
        0 | 1 => format!("line {}", range.start + 1),
        _ => format!("lines {} to {}", range.start + 1, range.end),
    }
}
