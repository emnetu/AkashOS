//! Far away a flag leads to the decision. Only the pictures themselves can answer it.

use akash_proto::{Need, NeedFrom, QuestionState, Run};
use leptos::prelude::*;

use super::{Crew, Place, World, pictures, question_id, stuck};
use crate::{
    canvas::cards::format::typeset,
    world::{
        flag,
        icon::{Icon, Sign},
    },
};

fn pull(asks: &str, number: u64, title: &str, beside: bool) -> String {
    let line = asks
        .split_once(". ")
        .map_or(asks, |(first, _)| first)
        .trim_end_matches('.');
    if !beside
        && !title.is_empty()
        && let Some(rest) = line.strip_prefix(&format!("{number} "))
    {
        return format!("“{}” {}", typeset(title), typeset(rest));
    }
    typeset(line)
}

fn short(crew: Crew, need: &Need, runs: &[Run], beside: &[u64]) -> String {
    if let NeedFrom::PullRequest { number, title, .. } = &need.from {
        return pull(&need.asks, *number, &title.0, beside.contains(number));
    }
    if let NeedFrom::Run { run } = &need.from
        && let Some(run) = runs.iter().find(|r| r.run_id == *run)
    {
        let name = crew.name(run);
        if stuck(need) {
            return format!("{name} is stuck");
        }
        if need.is_finished_work() {
            return format!("{name} is finished");
        }
        if let Some(q) = run.question.as_ref() {
            return format!("{name}: {}", typeset(&q.sentence()));
        }
    }
    typeset(need.asks.trim_end_matches('.'))
}

#[derive(Clone, PartialEq)]
struct Line {
    id: String,
    text: String,
    need: Option<Need>,
}

#[component]
pub(super) fn Attention(place: Place, beside: Option<Signal<Vec<u64>>>) -> impl IntoView {
    let world = World::expect();
    let crew = Crew::of(world);
    let lines = Memo::new(move |was: Option<&Vec<Line>>| {
        let needs = flag::needs(world);
        let beside = beside.map(|numbers| numbers.get()).unwrap_or_default();
        place.project.track();
        place.name.track();
        crew.runs.with(|runs| {
            let mut lines = needs
                .into_iter()
                .filter(|(_, key)| *key == place.key)
                .map(|(need, _)| Line {
                    id: need.id.clone(),
                    text: short(crew, &need, runs, &beside),
                    need: Some(need),
                })
                .collect::<Vec<_>>();
            // Keep the place of the question while the same two pictures are still there.
            if let Some((run, q)) = pictures::first(runs.iter().filter(|r| crew.in_place(r, place)))
                && q.state != QuestionState::Open
            {
                let id = question_id(&run.run_id, q);
                if let Some(at) = was.and_then(|old| old.iter().position(|line| line.id == id)) {
                    let name = crew.name(run);
                    let text = if matches!(q.state, QuestionState::Withdrawn { .. }) {
                        format!("{name} has stopped.")
                    } else {
                        format!("{name} has your answer.")
                    };
                    lines.retain(|line| line.id != id);
                    lines.insert(
                        at.min(lines.len()),
                        Line {
                            id,
                            text,
                            need: None,
                        },
                    );
                }
            }
            lines
        })
    });
    view! {
        <Show when=move || !lines.with(Vec::is_empty)>
            <div class="w-made-need w-agents-attention" data-testid="agent-attention">
                <For each=move || lines.with(|all| all.iter().map(|line| line.id.clone()).collect::<Vec<_>>())
                    key=|id| id.clone()
                    children=move |id| {
                        let line = Memo::new(move |_| lines.with(|all| all.iter().find(|l| l.id == id).cloned()));
                        move || {
                            let line = line.get()?;
                            let title = line.text.clone();
                            Some(match line.need {
                                Some(need) => view! {
                                    <button class="link" data-testid="short-offer" title=title
                                        on:mousedown=|e| e.prevent_default()
                                        on:click=move |_| flag::show(world, place, &need)>
                                        <Sign icon=Icon::Flag /><bdi>{line.text}</bdi>
                                    </button>
                                }.into_any(),
                                None => view! {
                                    <p role="status"><Sign icon=Icon::Check /><bdi>{line.text}</bdi></p>
                                }.into_any(),
                            })
                        }
                    } />
            </div>
        </Show>
    }
}

#[test]
fn the_title_only_takes_the_numbers_place_when_the_card_is_elsewhere() {
    let says = "31 is ready. All checks passed.";
    assert_eq!(pull(says, 31, "Wake", true), "31 is ready");
    assert_eq!(pull(says, 31, "Wake", false), "“Wake” is ready");
    assert_eq!(
        pull("312 has a conflict.", 31, "Wake", false),
        "312 has a conflict"
    );
}
