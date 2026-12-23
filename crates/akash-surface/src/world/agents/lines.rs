//! Evidence for a question. Proposals come from the checked `writes`, not from
//! interpolating the answer into a project file.

use akash_proto::{QuestionState, RunFinding, RunLines, RunPlace, RunQuestion};
use leptos::prelude::*;

use crate::world::work::diff::{Source, paint, source_text};

fn code(path: &str, start: u32, here: Option<u32>, lines: Vec<String>) -> impl IntoView + use<> {
    let source = Source::new(path);
    let rows = lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let n = start.saturating_add(index as u32);
            view! {
                <li data-here=here == Some(n)>
                    <span>{n}</span><code dir="ltr" use:paint=source>{source_text(&line)}</code>
                </li>
            }
        })
        .collect_view();
    view! { <ol>{rows}</ol> }
}

fn location(place: &RunPlace) -> String {
    format!("{}, line {}", place.path, place.line)
}

fn source(place: RunPlace) -> impl IntoView {
    view! {
        <p><strong><bdi>{location(&place)}</bdi></strong> " in the agent’s copy"</p>
        {code(&place.path, place.first_line, Some(place.line), place.lines)}
    }
}

fn change(lines: RunLines) -> impl IntoView {
    view! {
        <p><bdi>{lines.path.clone()}</bdi> ", line " {lines.line}</p>
        {(!lines.was.is_empty()).then(|| view! {
            <del aria-label="Before">{code(&lines.path, lines.line, None, lines.was)}</del>
        })}
        {(!lines.becomes.is_empty()).then(|| view! {
            <ins aria-label="After">{code(&lines.path, lines.line, None, lines.becomes)}</ins>
        })}
    }
}

fn finding(found: RunFinding) -> impl IntoView {
    match found.place {
        Some(place) => view! {
            <details>
                <summary><bdi>{location(&place)}</bdi></summary>
                {code(&place.path, place.first_line, Some(place.line), place.lines)}
            </details>
            <q dir="auto">{found.says.0}</q>
        }
        .into_any(),
        None => {
            view! { <p>"A guess: " <q class="w-agents-inline" dir="auto">{found.says.0}</q></p> }
                .into_any()
        }
    }
}

pub(super) fn show(
    q: RunQuestion,
    who: &str,
    pick: Signal<Option<u32>>,
    people: AnyView,
) -> AnyView {
    let open = q.state == QuestionState::Open;
    let place = match q.state {
        QuestionState::Answered {
            used: Some(place), ..
        } => Some(place),
        _ => q.place,
    };
    let no_line = place.is_none();
    let preview = move || {
        let choice = q.choices.get(pick.get()? as usize)?;
        if choice.writes.is_empty() {
            return Some(
                view! {
                    <p class="w-agents-quiet">"No lines are shown for this answer."</p>
                }
                .into_any(),
            );
        }
        let mut lines = choice.writes.iter().cloned();
        let first = lines.next().map(change);
        let more = lines.map(change).collect_view();
        Some(
            view! {
                <div class="w-agents-block">
                    <strong>"What the agent would write"</strong>
                    {first}
                    {(choice.writes.len() > 1).then(|| view! {
                        <strong>"Then this changes too"</strong>{more}
                    })}
                </div>
            }
            .into_any(),
        )
    };
    let head = format!("What {who} found");
    view! {
        <div class="w-agents-roll w-agents-lines" tabindex="0" role="region" aria-label="The lines">
            {place.map(source)}
            {no_line.then(|| view! {
                <p class="w-agents-quiet">"The agent didn’t point to a line."</p>
            })}
            {open.then_some(preview)}
            {people}
            {(open && !q.found.is_empty()).then(|| view! {
                <div class="w-agents-block">
                    <strong>{head}</strong>
                    {q.found.into_iter().map(finding).collect_view()}
                </div>
            })}
        </div>
    }
    .into_any()
}
