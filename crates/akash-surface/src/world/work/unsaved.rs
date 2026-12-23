//! What was typed and isn't saved: in one file as a comparison, and in all projects for
//! whoever asks where they stopped.

use std::ops::Range;

use akash_diff::diff_file;
use akash_proto::{DiffHunk, DiffLine, DiffLineKind, PlaceId};
use leptos::prelude::*;

use super::{
    super::state::World,
    last::stopped,
    merge::Hunk,
    state::{Area, File, Work},
    text::{Line, Span, Spot, Text, join, split},
};

/// A file with something typed that isn't saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsaved {
    pub place: PlaceId,
    pub path: String,
    /// Where someone stopped, from 1.
    pub line: u32,
    /// When they typed there last. 0 if nobody knows.
    pub changed_ms: i64,
}

/// Every draft in every open project. A file whose name looks private isn't among them.
pub fn unsaved(world: World) -> Vec<Unsaved> {
    let area = Area::of(world);
    let places = world.places.get_untracked().into_iter();
    let open = places.filter(|place| place.project.with_untracked(Option::is_some));
    open.flat_map(|place| area.work(place).unsaved()).collect()
}

impl Work {
    fn unsaved(&self) -> Vec<Unsaved> {
        let told = |path: String, line: Option<usize>, changed_ms: i64| {
            Some(Unsaved {
                place: self.place.id.get_value(),
                path,
                line: u32::try_from(line? + 1).ok()?,
                changed_ms,
            })
        };
        let here = self.all().into_iter().filter(File::is_known);
        let mut all: Vec<Unsaved> = here
            .filter(|file| file.draft.is_open() && !file.private.get_value())
            .filter_map(|file| {
                let saved = file.draft.on_disk();
                let line = file.text.with_value(|text| stopped(&saved, text.lines()));
                told(file.path.get_value(), line, file.typed_ms())
            })
            .collect();
        // What this window hasn't read yet is still in the store.
        let kept = self.kept_files().into_iter();
        let kept = kept.filter(|(path, _)| !self.known(path).is_some_and(|file| file.is_known()));
        all.extend(kept.filter_map(|(path, kept)| {
            let line = stopped(&split(&kept.base).0, &split(&kept.mine).0);
            told(path, line, kept.at_ms)
        }));
        all
    }
}

impl File {
    /// What is typed and not saved, against what is saved. Nothing without a draft.
    pub fn differences(&self) -> akash_diff::Result<Vec<DiffHunk>> {
        self.draft.edits.track();
        self.turn.track();
        let saved = join(&self.draft.on_disk(), false);
        let mine = self.text.with_value(|text| join(text.lines(), false));
        diff_file(&saved, &mine)
    }

    /// Puts the saved lines back where this part of the comparison stands. `Ctrl Z` in the
    /// text takes that back. Nothing happens if something else stands there by now.
    pub fn take_back(&self, hunk: &DiffHunk) {
        let before = self.span.get_untracked();
        let saved = self.draft.on_disk();
        let put = |text: &mut Text| {
            let place = place(hunk, &saved, text.lines())?;
            Some(text.put_back(place.new, &saved[place.old], before))
        };
        let Some(moved) = self.text.try_update_value(put).flatten() else {
            return;
        };
        let span = Span {
            anchor: moved.map(before.anchor),
            head: moved.map(before.head),
        };
        self.top.update_value(|top| {
            if let Some(top) = top {
                top.line = moved.map(Spot::new(top.line, 0)).line;
            }
        });
        let span = self.text.with_value(|text| text.clamp_span(span));
        self.changed(moved, span);
    }
}

/// The lines that a part of a comparison changes, without the ones around them. `None` if
/// they aren't there any more.
fn place(hunk: &DiffHunk, saved: &[Line], mine: &[Line]) -> Option<Hunk> {
    let is_around = |line: &&DiffLine| line.kind == DiffLineKind::Context;
    let above = hunk.lines.iter().take_while(is_around).count();
    let below = hunk.lines.iter().rev().take_while(is_around).count();
    let changed = hunk.lines.get(above..hunk.lines.len() - below)?;
    let find = |start: u32, number: fn(&DiffLine) -> Option<u32>, lines: &[Line]| {
        let told: Vec<&DiffLine> = changed
            .iter()
            .filter(|line| number(line).is_some())
            .collect();
        let from = (start as usize).checked_sub(1)? + above;
        let range: Range<usize> = from..from + told.len();
        let there = lines.get(range.clone())?.iter();
        let is_there = there.zip(told).all(|(line, told)| *line.text == *told.text);
        is_there.then_some(range)
    };
    Some(Hunk {
        old: find(hunk.old_start, |line| line.old_line, saved)?,
        new: find(hunk.new_start, |line| line.new_line, mine)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text after one part of the comparison was taken back.
    fn without(saved: &str, mine: &str, part: usize) -> String {
        let hunks = diff_file(saved, mine).unwrap();
        let (saved, _) = split(saved);
        let mut text = Text::new(mine);
        let place = place(&hunks[part], &saved, text.lines()).unwrap();
        text.put_back(place.new, &saved[place.old], Span::default());
        text.whole()
    }

    #[test]
    fn each_part_goes_back_on_its_own() {
        let saved = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
        let mine = "1\ntwo\n3\n4\n5\n6\n7\n8\n9\nmore\n10\n12\nend";
        assert_eq!(
            without(saved, mine, 0),
            mine.replace("two", "2"),
            "the first part"
        );
        assert_eq!(without(saved, mine, 1), saved.replace("\n2\n", "\ntwo\n"));
        assert_eq!(without("", "new\n", 0), "");
        assert_eq!(without("gone\r\nstays\n", "stays\n", 0), "gone\r\nstays\n");
        assert_eq!(without("a\r\nb\n", "ab\n", 0), "a\r\nb\n");
        assert_eq!(without("a", "a\n", 0), "a");
    }

    #[test]
    fn a_part_that_is_gone_changes_nothing() {
        let hunks = diff_file("a\nb\n", "a\nx\n").unwrap();
        let lines = |text: &str| split(text).0;
        assert!(place(&hunks[0], &lines("a\nb\n"), &lines("a\ny\n")).is_none());
        assert!(place(&hunks[0], &lines("a\nc\n"), &lines("a\nx\n")).is_none());
        assert!(place(&hunks[0], &lines(""), &lines("")).is_none());
    }
}
