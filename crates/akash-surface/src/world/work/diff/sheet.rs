//! A window onto one comparison. Even an expanded gap only draws the rows near the view.

use std::sync::Arc;

use akash_proto::{DiffHunk, DiffKind, DiffLineKind, FileDiff, OpenFile, ProjectFile};
use leptos::{html, prelude::*, task::spawn_local};

use super::{
    super::{
        super::focus,
        merge, service,
        spot::quantity,
        state::{File, Work},
        text::{Moved, Spot, Target, join},
    },
    FIELD, Row, Source, painted, reveal, rows, word_note,
};

const BLOCK: usize = 16;
const WINDOW: usize = 5 * BLOCK;

#[derive(Clone, Copy)]
struct Draft {
    file: File,
    hunks: StoredValue<Arc<Vec<DiffHunk>>>,
}

// Each action gets its own line, so a long line of code can't push it off screen.
// Follow the first change, not its leading context, even after a gap is filled in.
fn buttons(rows: &[Row], hunks: &[DiffHunk]) -> Vec<usize> {
    let mut numbered = rows.iter().enumerate().filter_map(|(at, row)| match row {
        Row::Line { line, .. } => Some((at, line.old_line, line.new_line)),
        Row::Between { .. } => None,
    });
    hunks
        .iter()
        .enumerate()
        .filter_map(|(i, hunk)| {
            let first = hunk
                .lines
                .iter()
                .find(|line| line.kind != DiffLineKind::Context)?;
            let (at, ..) =
                numbered.find(|&(_, old, new)| old == first.old_line && new == first.new_line)?;
            Some(at + i)
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Sheet {
    work: Work,
    path: StoredValue<String>,
    source: Source,
    deleted: bool,
    draft: Option<Draft>,
    rows: StoredValue<Vec<Row>>,
    version: RwSignal<usize>,
    busy: RwSignal<bool>,
    trouble: RwSignal<Option<String>>,
    node: NodeRef<html::Div>,
}

pub(super) fn file(work: Work, file: &FileDiff) -> AnyView {
    lines(
        work,
        &file.path,
        file.kind == DiffKind::Deleted,
        &file.hunks,
        None,
    )
}

pub(super) fn draft(work: Work, file: File, hunks: Arc<Vec<DiffHunk>>) -> AnyView {
    let draft = Draft {
        file,
        hunks: StoredValue::new(hunks.clone()),
    };
    lines(work, &file.path.get_value(), false, &hunks, Some(draft))
}

fn lines(
    work: Work,
    path: &str,
    deleted: bool,
    hunks: &[DiffHunk],
    draft: Option<Draft>,
) -> AnyView {
    let rows = rows(hunks.to_vec());
    let note = word_note(&rows);
    let sheet = Sheet {
        work,
        path: StoredValue::new(path.to_owned()),
        source: Source::new(path),
        deleted,
        draft,
        rows: StoredValue::new(rows),
        version: RwSignal::new(0),
        busy: RwSignal::new(false),
        trouble: RwSignal::new(None),
        node: NodeRef::new(),
    };
    let node = sheet.node;
    let first = RwSignal::new(0_usize);
    let actions = Memo::new(move |_| {
        let Some(draft) = draft else {
            return Vec::new();
        };
        sheet.version.track();
        sheet
            .rows
            .with_value(|rows| draft.hunks.with_value(|hunks| buttons(rows, hunks)))
    });
    let count = move || {
        sheet.version.track();
        sheet.rows.with_value(Vec::len) + actions.with(Vec::len)
    };
    let scroll = move |_| {
        let Some(node) = node.get_untracked() else {
            return;
        };
        let height = node.scroll_height().max(1) as usize;
        let length = untrack(count);
        let top = (node.scroll_top().max(0) as f64 * length as f64 / height as f64) as usize;
        let start = (top / BLOCK).saturating_sub(1) * BLOCK;
        if first.get_untracked() != start {
            // Removing the focused row would hand Alt Up/Down back to the browser.
            if let Some(active) = document().active_element()
                && node.contains(Some(&active))
                && let Some(at) = active
                    .get_attribute("data-row")
                    .and_then(|n| n.parse().ok())
                && !(start..start + WINDOW).contains(&at)
            {
                let _ = node.focus();
            }
            first.set(start);
        }
    };
    let visible = move || {
        let version = sheet.version.get();
        let start = first.get();
        (start..count().min(start + WINDOW)).map(move |at| (version, at))
    };
    let draw = move |(_, at)| match actions.with_untracked(|positions| positions.binary_search(&at))
    {
        Ok(i) => sheet.restore(at, i),
        Err(before) => sheet.draw(at, at - before),
    };
    view! {
        {note.map(|note| view! { <p class="notice">{note}</p> })}
        {move || sheet.trouble.get().map(|why| view! { <p class="notice" role="alert">{why}</p> })}
        <div class="source w-work-lines" node_ref=node tabindex="0" data-field="changes"
            aria-label="Changed lines" aria-busy=move || sheet.busy.get().to_string()
            style="tab-size:4;overflow-anchor:none;--focus-offset:calc(-1 * var(--focus-width))"
            on:scroll=scroll>
            <div style="min-width:100%;width:max-content"
                style:height=move || format!("{}lh", count())
                style:padding-top=move || format!("{}lh", first.get())>
                <For each=visible key=|&key| key children=draw />
            </div>
        </div>
    }
    .into_any()
}

impl Sheet {
    fn restore(self, at: usize, i: usize) -> AnyView {
        let draft = self.draft.expect("only a draft has actions");
        let undo = move |_| {
            let before = draft.file.draft.edits.get_untracked();
            draft
                .hunks
                .with_value(|hunks| draft.file.take_back(&hunks[i]));
            if before == draft.file.draft.edits.get_untracked() {
                self.trouble.set(Some(
                    "That change is no longer there. Nothing was overwritten.".into(),
                ));
            } else if let Some(thing) = self.work.thing() {
                focus::to_field(self.work.area.world, thing, FIELD.into());
            }
        };
        view! {
            <button class="link" style="position:sticky;left:0;display:block;height:1lh;padding-left:2ch"
                data-row=at data-field=format!("restore-{at}") title="Restore the saved lines in your draft"
                aria-label=format!("Take back change {} in your draft", i+1)
                on:click=undo>"Take back this change"</button>
        }.into_any()
    }

    fn draw(self, at: usize, index: usize) -> AnyView {
        self.rows.with_value(|rows| match &rows[index] {
            Row::Between { count, .. } => {
                let label = quantity(*count as usize, "line");
                view! {
                    <button class="link" disabled=self.busy data-row=at data-field=format!("gap-{at}")
                        style="position:sticky;left:0;display:block;height:1lh;padding-left:2ch"
                        on:click=move |_| self.expand(index)>
                        "Show what's between " <small>{label}</small>
                    </button>
                }
                .into_any()
            }
            Row::Line {
                line,
                to,
                changed_ending,
            } => {
                let row = painted(self.source, line, *changed_ending);
                if self.deleted {
                    return row;
                }
                let target = Target {
                    line: *to,
                    column: None,
                    length: 0,
                };
                let title = match line.new_line {
                    Some(n) => format!("See line {n} in file"),
                    None => "See where this line was removed".into(),
                };
                // Esc finds a line by its number, even if a draft edit has put a
                // different number of actions or context rows in front of it.
                let field = match (line.old_line, line.new_line) {
                    (_, Some(n)) => format!("after-{n}"),
                    (Some(n), None) => format!("before-{n}"),
                    (None, None) => format!("change-{at}"),
                };
                let open = move |_| {
                    let path = self.path.get_value();
                    let mut target = target;
                    if self.draft.is_none()
                        && let Some(file) = self.work.known(&path)
                        && file.draft.is_open()
                    {
                        target.line = in_draft(file, target.line);
                    }
                    self.work.open(&path, Some(target));
                };
                view! {
                    <button style="display:block;width:100%;height:1lh;user-select:text"
                        title=title data-row=at data-field=field on:click=open>
                        {row}
                    </button>
                }
                .into_any()
            }
        })
    }

    fn expand(self, at: usize) {
        self.trouble.set(None);
        if let Some(node) = self.node.get_untracked() {
            let _ = node.focus();
        }
        if let Some(draft) = self.draft {
            let text = draft.file.text.with_value(|text| join(text.lines(), false));
            return self.reveal(at, &text);
        }
        let Some(project_id) = self.work.project() else {
            self.trouble
                .set(Some("That project isn't open in this window.".into()));
            return;
        };
        let request = OpenFile {
            project_id,
            path: self.path.get_value(),
            allow_private: false,
        };
        self.busy.set(true);
        spawn_local(async move {
            let result = service::ask::<ProjectFile>("/api/live/read", &request, None).await;
            // Turning to another file or closing the comparison drops this sheet.
            if self.busy.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(saved) => self.reveal(at, &saved.text),
                Err(refused) => self.trouble.set(Some(refused.message)),
            }
        });
    }

    fn reveal(self, at: usize, text: &str) {
        match self.rows.try_update_value(|rows| reveal(rows, at, text)) {
            Some(Ok(())) => self.version.update(|n| *n += 1),
            Some(Err(message)) => self.trouble.set(Some(message.into())),
            None => {}
        }
    }
}

// A Git comparison numbers the saved file. The editor may already have more
// or fewer lines. Apply its edits from the bottom so the old offsets still fit.
fn in_draft(file: File, line: u32) -> u32 {
    let saved = untrack(|| file.draft.on_disk());
    let edits = file
        .text
        .with_value(|text| merge::hunks(&saved, text.lines()));
    let mut spot = Spot::new(line.saturating_sub(1) as usize, 0);
    for edit in edits.iter().rev() {
        let moved = Moved {
            line: edit.old.start,
            old: edit.old.len(),
            new: edit.new.len(),
        };
        spot = moved.map(spot);
    }
    spot.line as u32 + 1
}

#[cfg(test)]
mod tests {
    use super::super::super::text::{Text, split};
    use super::*;

    #[test]
    fn jumping_from_git_follows_the_saved_line_through_unsaved_edits() {
        let owner = Owner::new();
        owner.set();
        let file = File::new(1, "pier.rs");
        file.resume(
            Text::new("note\none\ntwo\nfour\nextra\nline\nfive\n"),
            split("one\ntwo\nthree\nfour\nfive\n").0,
        );
        assert_eq!(in_draft(file, 2), 3);
        assert_eq!(in_draft(file, 3), 4);
        assert_eq!(in_draft(file, 4), 4);
        assert_eq!(in_draft(file, 5), 7);
    }

    #[test]
    fn draft_actions_stand_just_above_their_changes_even_after_expanding_context() {
        let before = "pier\n1\n2\n3\n4\n5\n6\n7\n8\n9\n10\ngone\n";
        let after = "pier\nnew\n1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let hunks = akash_diff::diff_file(before, after).unwrap();
        let mut lines = rows(hunks.clone());
        let check = |lines: &[Row]| {
            let actions = buttons(lines, &hunks);
            let following = actions
                .iter()
                .enumerate()
                .map(|(i, at)| match &lines[at - i] {
                    Row::Line { line, .. } => line.text.as_str(),
                    Row::Between { .. } => panic!("action above a gap"),
                });
            assert_eq!(following.collect::<Vec<_>>(), ["new", "gone"]);
        };
        check(&lines);
        let gap = lines
            .iter()
            .position(|r| matches!(r, Row::Between { .. }))
            .unwrap();
        reveal(&mut lines, gap, after).unwrap();
        check(&lines);
    }
}
