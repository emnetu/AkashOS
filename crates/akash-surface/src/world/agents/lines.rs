//! Evidence for a question. Proposals come from the checked `writes`, not from
//! interpolating the answer into a project file.

use akash_proto::{
    DiffLine, DiffLineKind, QuestionState, RunFinding, RunLines, RunPlace, RunQuestion,
};
use leptos::prelude::*;

fn code(start: u32, here: Option<u32>, lines: Vec<String>) -> impl IntoView {
    let rows = lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let n = start.saturating_add(index as u32);
            row(Some(n), here == Some(n), line)
        })
        .collect_view();
    view! { <ol>{rows}</ol> }
}

fn row(n: Option<u32>, here: bool, line: String) -> impl IntoView {
    view! {
        <li data-here=here>
            <span>{n}</span><code dir="ltr">{line}</code>
        </li>
    }
}

// Runs supplies akash-diff lines, including unchanged context and skips.
pub(super) fn excerpt(lines: &[DiffLine]) -> AnyView {
    lines
        .chunk_by(|a, b| a.kind == b.kind)
        .map(|group| {
            let rows = group
                .iter()
                .map(|line| row(line.new_line.or(line.old_line), false, line.text.clone()))
                .collect_view();
            let text = view! { <ol>{rows}</ol> };
            match group[0].kind {
                DiffLineKind::Context => text.into_any(),
                DiffLineKind::Removal => view! { <del aria-label="Before">{text}</del> }.into_any(),
                DiffLineKind::Addition => view! { <ins aria-label="After">{text}</ins> }.into_any(),
            }
        })
        .collect_view()
        .into_any()
}

fn location(place: &RunPlace) -> String {
    format!("{}, line {}", place.path, place.line)
}

fn source(place: RunPlace) -> impl IntoView {
    view! {
        <p><strong><bdi>{location(&place)}</bdi></strong> " in the agent’s copy"</p>
        {code(place.first_line, Some(place.line), place.lines)}
    }
}

fn change(lines: RunLines) -> impl IntoView {
    view! {
        <p><bdi>{lines.path}</bdi> ", line " {lines.line}</p>
        {(!lines.was.is_empty()).then(|| view! {
            <del aria-label="Before">{code(lines.line, None, lines.was)}</del>
        })}
        {(!lines.becomes.is_empty()).then(|| view! {
            <ins aria-label="After">{code(lines.line, None, lines.becomes)}</ins>
        })}
    }
}

fn finding(found: RunFinding) -> impl IntoView {
    match found.place {
        Some(place) => view! {
            <details>
                <summary><bdi>{location(&place)}</bdi></summary>
                {code(place.first_line, Some(place.line), place.lines)}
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
