//! A sentence and its sources stay next to one another. The agent's words
//! aren't a check: only the service identifies the lines and what changed.

use std::sync::Arc;

use akash_proto::{
    BlockStanding, DiffLine, QuestionState, Run, RunBlock, RunFile, RunId, RunPath, RunReply,
};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, KeyboardEvent};

use super::{Controls, Crew, Desk, Reading, decision::Part, question};
use crate::{live, world::work::diff};

fn answered(crew: Crew, run: &Run) -> Option<AnyView> {
    let q = run.question.as_ref()?;
    let QuestionState::Answered { at_ms, answer, .. } = &q.state else {
        return None;
    };
    let choice = |i: usize| q.choices.get(i).map(|c| c.answer.0.clone());
    let text = match answer {
        RunReply::Choice { choice: at } => choice(*at as usize)?,
        RunReply::Words { text } => text.clone(),
        RunReply::Agent => choice(0)?,
    };
    let who = if *answer == RunReply::Agent {
        "you let the agent decide"
    } else {
        "you answered"
    };
    Some(view! {
        <p>"At " {crew.clock().stamp(*at_ms)} " " {who} ": "
            <q dir="auto">{q.before.0.clone()} <mark class="gap">{text}</mark> {q.after.0.clone()}</q>
        </p>
    }.into_any())
}

fn words(part: &Part, read: &Reading) -> AnyView {
    let Some(sentence) = &part.sentence else {
        let block = &read.review.blocks[part.blocks[0] as usize];
        return view! {
            <strong>"You didn’t ask for this"</strong>
            <span><bdi>{block.path.clone()}</bdi> " · No sentence names these lines."</span>
        }
        .into_any();
    };
    let was = sentence
        .was
        .as_ref()
        .map(|said| view! { <span>"Before: " <q dir="auto">{said.0.clone()}</q></span> });
    let note = sentence
        .note
        .as_ref()
        .map(|said| view! { <span><q dir="auto">{said.0.clone()}</q></span> });
    let unasked = sentence.unasked.as_ref().map(|said| view! {
        <span><strong>"You didn’t ask for this"</strong> " · " <q dir="auto">{said.0.clone()}</q></span>
    });
    let needs = (!sentence.needs.is_empty()).then(|| {
        let numbers = sentence
            .needs
            .iter()
            .map(|n| (n + 1).to_string())
            .collect::<Vec<_>>();
        view! { <span>"Needs " {numbers.join(", ")} "."</span> }
    });
    view! {
        <strong><q dir="auto">{sentence.says.0.clone()}</q></strong>
        {was} {note} {unasked} {needs}
        {part.blocks.is_empty().then(|| view! { <span>"The agent named no lines for this."</span> })}
    }.into_any()
}

pub(super) fn show(
    desk: Desk,
    run: &Run,
    read: &Arc<Reading>,
    controls: Controls,
) -> (AnyView, AnyView) {
    let crew = desk.crew;
    let selected = RwSignal::new(0_usize);
    let sentences = NodeRef::<html::Div>::new();
    let lines = NodeRef::<html::Div>::new();
    let lines_id = format!("lines-{}", desk.thing.key);
    let count = read.parts.len();
    let pick = move |at: usize| {
        if selected.get_untracked() == at {
            return;
        }
        selected.set(at);
        if let Some(lines) = lines.get_untracked() {
            lines.set_scroll_top(0);
            lines.set_scroll_left(0);
        }
    };
    let go = move |at: usize| {
        if let Some(row) = sentences
            .get_untracked()
            .and_then(|list| list.query_selector_all("[data-sentence]").ok())
            .and_then(|rows| rows.item(at as u32))
            .and_then(|node| node.dyn_into::<HtmlElement>().ok())
        {
            let _ = row.focus();
        }
    };
    let key = move |event: KeyboardEvent| {
        if !question::plain(&event) {
            return;
        }
        let at = selected.get_untracked();
        match event.key().as_str() {
            " " if controls.accept && !event.shift_key() => {
                if !event.repeat() {
                    controls.all.update(|all| *all = !*all);
                }
            }
            "Enter" if controls.accept && !event.shift_key() => {
                if !event.repeat() {
                    controls.decide.run(controls.all.get_untracked());
                }
            }
            "ArrowDown" if count > 0 => go((at + 1).min(count - 1)),
            "ArrowUp" => go(at.saturating_sub(1)),
            "ArrowRight" => {
                if let Some(lines) = lines.get_untracked() {
                    let _ = lines.focus();
                }
            }
            digit if matches!(digit.as_bytes(), [b'1'..=b'9']) => {
                go(usize::from(digit.as_bytes()[0] - b'1'))
            }
            letter if letter != " " && letter.chars().count() == 1 => {
                if let Some(input) = controls.writing.get_untracked() {
                    let _ = input.focus();
                }
                return;
            }
            _ => return,
        }
        event.prevent_default();
    };
    let back = move |event: KeyboardEvent| {
        if question::plain(&event)
            && event.key() == "ArrowLeft"
            && count > 0
            && event
                .target()
                .and_then(|t| t.dyn_into::<HtmlElement>().ok())
                .is_some_and(|t| t.scroll_left() == 0)
        {
            event.prevent_default();
            go(selected.get_untracked());
        }
    };
    let rows = read
        .parts
        .iter()
        .enumerate()
        .map(|(at, part)| {
            let n = at + 1;
            let id = format!("sentence-{}-{n}", desk.thing.key);
            let chosen = move || selected.get() == at;
            let label = if part.sentence.is_some() {
                format!("Show the lines for sentence {n}")
            } else {
                format!("Show the lines for change {n}")
            };
            view! {
                <li>
                    <button class="w-agents-part" data-sentence=at data-first=at == 0
                        data-field=format!("part-{n}") aria-label=label aria-describedby=id.clone()
                        aria-controls=lines_id.clone() aria-pressed=move || chosen().to_string()
                        tabindex=move || if chosen() { 0 } else { -1 }
                        on:focus=move |_| pick(at) on:click=move |_| pick(at)>
                        <span class="link">
                            {if n < 10 { view! { <kbd>{n}</kbd> }.into_any() } else { n.into_any() }}
                            " Lines"
                        </span>
                        <span id=id.clone()>{words(part, read)}</span>
                    </button>
                </li>
            }
        })
        .collect_view();
    let not_done = read.review.handed.as_ref().filter(|h| !h.not_done.is_empty()).map(|handed| {
        let items = handed.not_done.iter().map(|missing| view! {
            <li><q dir="auto">{missing.says.0.clone()}</q> " " <q dir="auto">{missing.why.0.clone()}</q></li>
        }).collect_view();
        view! { <h3>"Not done"</h3> <ul>{items}</ul> }
    });
    let since = (!read.review.outdated.is_empty()).then(|| view! {
        <p class="needs">"Changed since the agent read it: " <bdi>{read.review.outdated.join(", ")}</bdi></p>
    });
    let later = read.review.files.iter().filter_map(|file| {
        let warning = file.runs_later.as_ref()?;
        Some(view! { <p class="needs"><bdi>{file.path.clone()}</bdi> " · " {warning.why.clone()}</p> })
    }).collect_view();
    let says = if run.report.is_some() || read.parts.iter().any(|part| part.sentence.is_some()) {
        let who = crew.name(run);
        if who == "Practice agent" {
            "The practice agent says".into()
        } else {
            format!("{who} says")
        }
    } else {
        "What changed in the copy".into()
    };
    let left = view! {
        <div class="w-agents-roll w-agents-stack" node_ref=sentences
            tabindex=if count == 0 { 0 } else { -1 } data-first=count == 0
            role="region" aria-label="The sentences" on:keydown=key>
            <p>"At " {crew.clock().stamp(run.started_ms)} " you said: " <bdi>{run.task.clone()}</bdi></p>
            {answered(crew, run)}
            <p>{run.because.clone()}</p>
            {since} {later}
            <p><strong>{says}</strong>
                {(count > 0).then(|| view! {
                    <span class="w-agents-quiet">" · " <kbd>"↑ ↓"</kbd> " Choose " <kbd>"→"</kbd> " Into its lines"</span>
                })}
            </p>
            {(count > 0).then(|| view! {
                <ol class="choices">{rows}</ol>
            })}
            {not_done}
            {run.report.as_ref().map(|report| view! { <p class="w-agents-said"><q dir="auto">{report.0.clone()}</q></p> })}
            <p class="w-agents-quiet">"Nobody has tried it yet: agents can’t run anything."</p>
        </div>
    }.into_any();

    let read = read.clone();
    let right = view! {
        <div class="w-agents-roll w-agents-lines" node_ref=lines id=lines_id tabindex="0" data-field="lines"
            role="region" aria-label="The lines" on:keydown=back>
            {move || {
                let Some(part) = read.parts.get(selected.get()) else {
                    return view! { <p>"No changes to show."</p> }.into_any();
                };
                let blocks = part.blocks.iter().map(|&at| {
                    let block = &read.review.blocks[at as usize];
                    place(&read.review.run_id, block)
                }).collect_view();
                view! {
                    <p><kbd>"←"</kbd> " To the sentences"</p>
                    {part.blocks.is_empty().then(|| view! { <p>"No lines to show."</p> })}
                    {blocks}
                }.into_any()
            }}
        </div>
    }
    .into_any();
    (left, right)
}

fn place(id: &RunId, block: &RunBlock) -> AnyView {
    let mut more = block.more;
    let standing = match &block.standing {
        BlockStanding::Fits => ().into_any(),
        BlockStanding::AlreadyThere => view! { <p>"Already in the project."</p> }.into_any(),
        BlockStanding::Blocked { why } => view! { <p class="needs">{why.clone()}</p> }.into_any(),
        BlockStanding::ChangedMeanwhile {
            yours,
            more: omitted,
        } => {
            more = more.saturating_add(*omitted);
            view! {
                <p class="needs">"The same place changed in the project."</p>
                <strong>"In the project now"</strong>
                {comparison(&block.path, yours)}
            }
            .into_any()
        }
    };
    view! {
        <div class="w-agents-block">
            <p><strong><bdi>{block.path.clone()}</bdi></strong>
                " · " {block.added} " added, " {block.removed} " removed"
            </p>
            {standing}
            <p>"In the agent’s copy"</p>
            {comparison(&block.path, &block.lines)}
            {(more > 0).then(|| view! {
                <Whole id=id.clone() path=block.path.clone() more />
            })}
        </div>
    }
    .into_any()
}

fn comparison(path: &str, lines: &[DiffLine]) -> AnyView {
    if lines.is_empty() {
        return view! { <p>"No text to show here."</p> }.into_any();
    }
    diff::excerpt_for(path, lines.to_vec())
}

#[component]
fn Whole(id: RunId, path: String, more: u32) -> impl IntoView {
    let result = RwSignal::new(None::<Result<RunFile, String>>);
    let loading = RwSignal::new(false);
    let fetch = move |_| {
        if loading.get_untracked() {
            return;
        }
        loading.set(true);
        let request = RunPath {
            run_id: id.clone(),
            path: path.clone(),
        };
        spawn_local(async move {
            let reply = live::post::<RunFile>("/api/run/file", &request, None).await;
            result.try_set(Some(match reply {
                Ok(file) if file.path == request.path => Ok(file),
                Ok(_) => Err("The service sent a different file.".into()),
                Err(e) => Err(e.message),
            }));
            loading.try_set(false);
        });
    };
    view! {
        <button class="link" disabled=loading on:click=fetch>
            {move || if loading.get() { "Getting the file…".to_owned() } else { format!("Show all changes in this file · {more} more lines") }}
        </button>
        {move || result.with(|seen| match seen.as_ref()? {
            Ok(file) => Some([("In the agent’s copy", &file.by_agent), ("In the project now", &file.meanwhile)]
                .into_iter().filter(|(_, hunks)| !hunks.as_ref().is_some_and(Vec::is_empty))
                .map(|(who, hunks)| view! {
                    <strong>{who}</strong>
                    {match hunks {
                        None => "It can’t be shown as text.".into_any(),
                        Some(hunks) => diff::lines_for(&file.path, hunks.clone()),
                    }}
                }).collect_view().into_any()),
            Err(message) => Some(view! { <p role="alert">{message.clone()}</p> }.into_any()),
        })}
    }
}
