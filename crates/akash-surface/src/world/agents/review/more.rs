//! Follow a shortened block to its missing lines, without changing the decision.

use std::sync::Arc;

use akash_proto::{BlockStanding, DiffHunk, DiffLine, DiffLineKind, RunBlock, RunFile, RunPath};
use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;

use super::{
    Reading,
    decision::{Permissions, Progress, omitted},
};
use crate::{
    live,
    world::{areas::grouped, work::diff},
};

// Keep each slice below the comparison's own pagination limit.
const PAGE: usize = 60;

pub(super) fn notice(count: usize) -> String {
    if count == 1 {
        "1 line not shown yet".into()
    } else {
        format!("{} lines not shown yet", grouped(count))
    }
}

#[derive(Clone, Copy)]
pub(super) struct More {
    pub permissions: RwSignal<Permissions>,
    pub row: RwSignal<usize>,
    pub lines: NodeRef<html::Div>,
    pub active: RwSignal<Option<u32>>,
    read: StoredValue<Arc<Reading>>,
    start: RwSignal<usize>,
}

impl More {
    pub fn new(read: Arc<Reading>) -> Self {
        Self {
            permissions: RwSignal::new(Permissions::default()),
            row: RwSignal::new(0),
            lines: NodeRef::new(),
            active: RwSignal::new(None),
            read: StoredValue::new(read),
            start: RwSignal::new(0),
        }
    }

    fn go(self, start: usize) {
        self.start.set(start);
        if let Some(lines) = self.lines.get_untracked() {
            lines.set_scroll_top(0);
            lines.set_scroll_left(0);
            let _ = lines.focus();
        }
    }

    pub fn reveal(self, at: u32) {
        let read = self.read.get_value();
        if !read.parts[self.row.get_untracked()].blocks.contains(&at)
            && let Some(row) = read.parts.iter().position(|part| part.blocks.contains(&at))
        {
            self.row.set(row);
        }
        let next = self.permissions.with_untracked(|p| {
            p.shown
                .get(&at)
                .filter(|page| page.left > 0)
                .map_or(0, |page| page.through)
        });
        self.go(next);
        if self.active.get_untracked() != Some(at) {
            self.active.set(Some(at));
        }
    }

    pub fn file(self, at: u32) -> AnyView {
        let read = self.read.get_value();
        let path = read.review.blocks[at as usize].path.clone();
        let request = RunPath {
            run_id: read.review.run_id.clone(),
            path: path.clone(),
        };
        let result = RwSignal::new(None);
        spawn_local(async move {
            let reply = live::post::<RunFile>("/api/run/file", &request, None)
                .await
                .map_err(|e| e.message)
                .and_then(|file| rest(&read.review.blocks, at as usize, file))
                .map(Arc::new);
            result.try_set(Some(reply));
        });
        view! {
            <button class="link" on:click=move |_| {
                self.active.set(None);
                self.go(0);
            }>"Back to the excerpt"</button>
            <p><strong><bdi>{path}</bdi></strong></p>
            {move || result.with(|result| match result {
                None => view! { <p role="status">"Getting the file…"</p> }.into_any(),
                Some(Err(message)) => view! {
                    <p role="alert">{message.clone()}</p>
                    <button class="link" on:click=move |_| self.active.set(Some(at))>"Try again"</button>
                }.into_any(),
                Some(Ok(rest)) => self.pages(at, rest.clone()),
            })}
        }.into_any()
    }

    fn pages(self, at: u32, rest: Arc<Rest>) -> AnyView {
        let open = RwSignal::new(false);
        let whole = rest.clone();
        let total = rest.lines.len();
        let page = move || {
            let start = self.start.get().min((total - 1) / PAGE * PAGE);
            let end = (start + PAGE).min(total);
            let show = |name, from, to| {
                (from < to).then(|| {
                    let lines = rest.lines[from..to].to_vec();
                    view! { <strong>{name}</strong> {diff::excerpt_for(&rest.file.path, lines)} }
                })
            };
            let mounted = NodeRef::<html::Div>::new();
            Effect::new(move |_| {
                if mounted.get().is_some() {
                    self.permissions.update(|p| {
                        let through = p.shown.get(&at).map_or(0, |page| page.through);
                        if start <= through && through < end {
                            p.shown.insert(
                                at,
                                Progress {
                                    through: end,
                                    left: total - end,
                                },
                            );
                        }
                    });
                }
            });
            view! {
                <div node_ref=mounted>
                    {(total > PAGE).then(|| view! {
                        <div class="change">
                            <span role="status">{format!("Lines {}-{} of {}", start + 1, end, total)}</span>
                            <button class="link" disabled=start==0 on:click=move |_| self.go(start.saturating_sub(PAGE))>"Previous lines"</button>
                            <button class="link" disabled=end==total on:click=move |_| self.go(end)>"Next lines"</button>
                        </div>
                    })}
                    {show("In the agent’s copy", start, end.min(rest.agent))}
                    {show("In the project now", start.max(rest.agent), end)}
                </div>
            }
        };
        view! {
            {page}
            <details class="w-agents-block" on:toggle=move |event| {
                open.set(event_target::<web_sys::Element>(&event).has_attribute("open"));
            }>
                <summary>"All changes in this file"</summary>
                {move || open.get().then(|| full(&whole.file))}
            </details>
        }
        .into_any()
    }
}

fn full(file: &RunFile) -> AnyView {
    [
        ("In the agent’s copy", &file.by_agent),
        ("In the project now", &file.meanwhile),
    ]
    .into_iter()
    .filter(|(_, hunks)| !hunks.as_ref().is_some_and(Vec::is_empty))
    .map(|(who, hunks)| {
        view! {
            <strong>{who}</strong>
            {match hunks {
                None => "It can’t be shown as text.".into_any(),
                Some(hunks) => diff::lines_for(&file.path, hunks.clone()),
            }}
        }
    })
    .collect_view()
    .into_any()
}

struct Rest {
    file: RunFile,
    lines: Vec<DiffLine>,
    agent: usize,
}

fn changed(hunks: &[DiffHunk]) -> impl Iterator<Item = &DiffLine> {
    hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.kind != DiffLineKind::Context)
}

fn displayed(before: &[DiffLine], line: &DiffLine) -> bool {
    // The short comparison may have had no room for the other half of
    // a replacement, so its word highlights can differ.
    before.iter().any(|shown| {
        shown.old_line == line.old_line
            && shown.new_line == line.new_line
            && shown.text == line.text
            && shown.ending == line.ending
    })
}

fn rest(blocks: &[RunBlock], at: usize, file: RunFile) -> Result<Rest, String> {
    const MISSING: &str = "The remaining lines couldn’t be shown. Review the result again.";
    let block = &blocks[at];
    if file.path != block.path {
        return Err("The service sent a different file.".into());
    }
    let mut lines = Vec::new();
    if block.more > 0 {
        // One hunk can contain several blocks. Count changed lines, not context.
        let size = |b: &RunBlock| b.added as usize + b.removed as usize;
        let before = blocks[..at]
            .iter()
            .filter(|b| b.path == file.path)
            .map(size)
            .sum();
        let hunks = file.by_agent.as_deref().ok_or(MISSING)?;
        let own = changed(hunks).skip(before).take(size(block));
        lines.extend(own.filter(|line| !displayed(&block.lines, line)).cloned());
        if lines.len() != block.more as usize {
            return Err(MISSING.into());
        }
    }
    let agent = lines.len();
    if let BlockStanding::ChangedMeanwhile { yours, more } = &block.standing
        && *more > 0
    {
        // Project edits can span more than one block. Show the rest of that
        // side in full rather than guess which overlapping lines may be lost.
        let hunks = file.meanwhile.as_deref().ok_or(MISSING)?;
        lines.extend(
            changed(hunks)
                .filter(|line| !displayed(yours, line))
                .cloned(),
        );
        if lines.len() < omitted(block) {
            return Err(MISSING.into());
        }
    }
    Ok(Rest { file, lines, agent })
}
