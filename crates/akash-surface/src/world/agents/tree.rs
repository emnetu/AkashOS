//! The flag follows urgency. These rows follow who started whom.

use akash_proto::{Deed, NeedFrom, QuestionState, Run, RunAgent, RunId, RunState, in_short};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use super::{
    Asked, Body, Crew, New, Place, Thing, World, areas, follow, keys, messages, open_agent,
    pictures, question, reader, review,
};
use crate::{
    canvas::cards::format::typeset,
    world::{
        flag,
        icon::{Icon, Sign},
        work,
    },
};

pub(super) fn belongs(run: &Run) -> bool {
    run.under.is_some() || run.by == RunAgent::Sample
}

pub(super) fn in_project(crew: Crew, place: Place) -> bool {
    place.project.track();
    place.name.track();
    crew.runs.with(|all| {
        all.iter()
            .any(|run| belongs(run) && crew.in_place(run, place))
    })
}

pub fn open_tree(world: World, place: Place) -> bool {
    let crew = Crew::of(world);
    if !untrack(|| in_project(crew, place)) {
        return false;
    }
    open(crew, Some(place));
    true
}

pub(super) fn open(crew: Crew, place: Option<Place>) {
    let day = crew
        .runs
        .with_untracked(|all| all.iter().any(|r| r.by == RunAgent::Sample));
    let title = place.map_or_else(|| "Agents".into(), |p| untrack(|| p.called()));
    let id = place.map_or_else(
        || "agents/team".into(),
        |p| format!("agents/team/{}", p.key),
    );
    let new = New {
        id,
        title: if day {
            format!("{title} · Sample day")
        } else {
            title
        },
        line: String::new(),
        body: areas::Body::Agents(Body::Tree {
            width: crew.world.widest().max(1100.0),
            place,
        }),
    };
    crew.open(place, new);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    id: RunId,
    depth: u32,
}

fn order(runs: &[&Run]) -> Vec<Row> {
    fn below(rows: &mut Vec<Row>, runs: &[&Run], parent: &Run, depth: u32) {
        if depth >= akash_proto::RUN_LEVELS || rows.iter().any(|row| row.id == parent.run_id) {
            return;
        }
        rows.push(Row {
            id: parent.run_id.clone(),
            depth,
        });
        // The stream is newest first. A new child joins *after* its siblings.
        for run in runs
            .iter()
            .rev()
            .filter(|r| r.under.as_ref() == Some(&parent.run_id))
        {
            below(rows, runs, run, depth + 1);
        }
    }
    let mut rows = Vec::with_capacity(runs.len());
    for run in runs.iter().filter(|r| r.under.is_none()) {
        below(&mut rows, runs, run, 0);
    }
    // A newly supplied row can arrive before its parent.
    for run in runs {
        below(&mut rows, runs, run, 0);
    }
    rows
}

fn first(world: World, rows: &[Row]) -> Option<RunId> {
    for (need, _) in flag::needs(world) {
        if let NeedFrom::Run { run } = need.from
            && rows.iter().any(|row| row.id == run)
        {
            return Some(run);
        }
    }
    Some(rows.first()?.id.clone())
}

pub(super) fn move_by(list: &HtmlElement, down: bool) {
    let row = match list
        .query_selector("li:focus-within, li[data-current]")
        .ok()
        .flatten()
    {
        Some(row) if down => row.next_element_sibling(),
        Some(row) => row.previous_element_sibling(),
        None if down => list.first_element_child(),
        None => list.last_element_child(),
    };
    if let Some(button) = row
        .and_then(|row| row.query_selector("button").ok().flatten())
        .and_then(|button| button.dyn_into::<HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

/// The frame restores focus without scrolling the world. Only move the list inside it.
pub(super) fn keep_in_view(list: NodeRef<html::Ol>, watch: impl Fn() + 'static) {
    Effect::new(move |_| {
        watch();
        request_animation_frame(move || {
            let Some(list) = list.try_get_untracked().flatten() else {
                return;
            };
            let Some(row) = list
                .query_selector("li[data-current]")
                .ok()
                .flatten()
                .and_then(|row| row.dyn_into::<HtmlElement>().ok())
            else {
                return;
            };
            let Some(roll) = list.closest(".w-agents-roll").ok().flatten() else {
                return;
            };
            let top = row.offset_top();
            let bottom = top + row.offset_height() - roll.client_height();
            roll.set_scroll_top(roll.scroll_top().max(bottom).min(top));
        });
    });
}

#[component]
pub(super) fn Tree(crew: Crew, thing: Thing, place: Option<Place>) -> impl IntoView {
    let rows = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let here = runs
                .iter()
                .filter(|run| place.is_none_or(|p| crew.in_place(run, p)))
                .collect::<Vec<_>>();
            order(&here)
        })
    });
    let chosen = RwSignal::new(untrack(|| rows.with(|rows| first(crew.world, rows))));
    let near = RwSignal::new(false);
    let list = NodeRef::<html::Ol>::new();
    keep_in_view(list, move || {
        chosen.track();
        near.track();
    });
    Effect::new(move |_| {
        rows.with(|rows| {
            let still_here =
                chosen.with_untracked(|at| rows.iter().any(|row| Some(&row.id) == at.as_ref()));
            if !still_here {
                chosen.set(untrack(|| first(crew.world, rows)));
            }
        });
    });
    let action = Memo::new(move |_| {
        let run = reader::one(crew.world, &chosen.get()?)?;
        follow::can_toggle(&run).then(|| {
            let verb = if matches!(run.state, RunState::Working | RunState::NeedsYou) {
                "Stop"
            } else {
                "Resume"
            };
            (run.run_id, format!("{verb} {}", run.name))
        })
    });
    let key = move |event: KeyboardEvent| {
        if !question::trusted(&event) || event.default_prevented() {
            return;
        }
        if super::held_enter(&event) || super::picture_key(crew.world, &event) {
            event.prevent_default();
            return;
        }
        let Some(id) = chosen.get_untracked() else {
            return;
        };
        if messages::row_key(crew, &event, &id) {
            return;
        }
        if keys::pressed("F9", &event) {
            if !event.repeat() {
                crew.toggle(id);
            }
        } else if question::plain(&event) {
            match event.key().as_str() {
                "ArrowDown" | "ArrowUp" => {
                    if let Some(list) = list.get_untracked() {
                        move_by(&list, event.key() == "ArrowDown");
                    }
                }
                "ArrowRight" => near.set(true),
                "ArrowLeft" if near.get_untracked() => near.set(false),
                "ArrowLeft" | "Escape" if !event.repeat() => crew.back(thing),
                _ => return,
            }
        } else {
            return;
        }
        event.prevent_default();
    };
    view! {
        <section class="w-agents-tree" data-testid="agent-tree" data-closer=near
            inert=move || reader::deciding(crew.world) on:keydown=key>
            <ol class="w-agents-roll" aria-label="Agents" node_ref=list>
                <Show when=move || rows.with(Vec::is_empty)>
                    <li role="status">"No agents here any more."</li>
                </Show>
                <For each=move || rows.get() key=|row| (row.id.clone(), row.depth)
                    children=move |row| view! { <Member crew row chosen near all=place.is_none() /> } />
            </ol>
            <footer class="w-agents-actions" hidden=move || reader::deciding(crew.world)>
                <button class="link" on:click=move |_| near.update(|near| *near = !*near)>
                    {move || if near.get() { "Less of each" } else { "More of each" }}
                    {move || if near.get() { " ←" } else { " →" }}
                </button>
                <button class="link" disabled=move || chosen.with(Option::is_none)
                    on:click=move |_| if let Some(id) = chosen.get_untracked() { messages::direct(crew, id); }>
                    "Write" <keys::Keys of="Ctrl K" />
                </button>
                <small><kbd>"Space"</kbd> " Choose who hears you"</small>
                {move || action.get().map(|(id, label)| {
                    let who = StoredValue::new(id);
                    view! {
                        <button class="secondary" aria-keyshortcuts=keys::spoken("F9")
                            disabled=move || crew.pending.with(|all| who.with_value(|id| all.contains(id)))
                            on:click=move |e| if e.is_trusted() && e.detail() < 2 { crew.toggle(who.get_value()); }>
                            {label} <keys::Keys of="F9" />
                        </button>
                    }
                })}
                <button class="link w-agents-back" on:click=move |_| crew.back(thing)>
                    <keys::Keys of="Esc" /> "Back"
                </button>
            </footer>
        </section>
    }
}

fn sign(run: &Run) -> Icon {
    if run.stuck.is_some() || run.state == RunState::NeedsYou || review::waiting(run) {
        return Icon::Flag;
    }
    match run.state {
        RunState::Stopped | RunState::Failed => Icon::Pause,
        RunState::Working | RunState::NeedsYou => Icon::Clock,
        _ => Icon::Check,
    }
}

/// Prefer the current facts to a summary written before the last decision.
pub(super) fn now(crew: Crew, run: &Run) -> Option<String> {
    if run.state == RunState::Working
        && let Some(q) = pictures::pictured(run)
        && matches!(q.state, QuestionState::Answered { .. })
    {
        return Some(format!("{} has your answer.", run.name));
    }
    if let Some(place) = crew.project(run)
        && let Some(line) = work::pulls(crew.world, place).with(|list| {
            let list = list.as_ref()?;
            let next = list.next.iter().find(|n| n.run.run_id == run.run_id)?;
            if next.ready
                && let Some(most) = list.places.most
            {
                if list.places.taken >= most {
                    return Some(format!("All {most} places are taken."));
                }
                if list.next.first() == Some(next) {
                    return Some("A place is free now. This is next.".into());
                }
            }
            Some(next.line.clone())
        })
    {
        return Some(line);
    }
    run.stuck.as_ref().map(|stuck| typeset(&stuck.why))
}

fn standing(crew: Crew, run: &Run, near: bool) -> String {
    if let Some(line) = now(crew, run) {
        return line;
    }
    if let Some(q) = run
        .question
        .as_ref()
        .filter(|q| q.state == QuestionState::Open)
    {
        return format!("“{}”", typeset(&q.sentence()));
    }
    if follow::settled(run) && run.state != RunState::Reported {
        return format!(
            "{} · {}",
            follow::status(run),
            crew.clock().stamp(run.since_ms)
        );
    }
    if near && let Some(summary) = &run.summary {
        return format!("“{}”", typeset(&summary.0));
    }
    if run.state == RunState::Working && !near {
        return super::record::line(&run.last);
    }
    typeset(&run.because)
}

#[component]
fn Member(
    crew: Crew,
    row: Row,
    chosen: RwSignal<Option<RunId>>,
    near: RwSignal<bool>,
    all: bool,
) -> impl IntoView {
    let world = crew.world;
    let id = StoredValue::new(row.id);
    let Some(run) = crew.find(&id.get_value()) else {
        return ().into_any();
    };
    let current = Memo::new(move |_| reader::one(world, &id.get_value()));
    let active = move || chosen.with(|at| at.as_ref() == Some(&id.get_value()));
    let selected = move || messages::selected(crew, &id.get_value()).map(|yes| yes.to_string());
    let part = run
        .part
        .clone()
        .unwrap_or_else(|| super::task_words(&run, &in_short(&run.task)));
    let who = crew.name(&run);
    let label = if all && row.depth == 0 {
        format!("{} · {who}", run.project)
    } else {
        who
    };
    let name = run.under.as_ref().and_then(|id| crew.find(id)).map_or_else(
        || format!("Follow {label}"),
        |p| format!("Follow {label}, started by {}", p.name),
    );
    let look = move |e: web_sys::MouseEvent| {
        if e.detail() < 2 {
            open_agent(world, id.get_value(), None);
        }
    };
    let status = move || current.with(|r| Some(standing(crew, r.as_ref()?, near.get())));
    let receipt = move || {
        let delivery = messages::delivery(crew, &id.get_value())?;
        let answer = delivery.answer().map(|a| a.to_owned());
        Some(view! {
            <small>" · Message: " {delivery.line(crew.clock())}
                {answer.map(|a| view! { " " <q dir="auto">{a}</q> })}
            </small>
        })
    };
    let extra = move || {
        current.with(|run| {
            let run = run.as_ref()?;
            if let Some(later) = messages::later(crew, run) {
                return Some(later.into());
            }
            if near.get()
                && let Some(q) = run
                    .question
                    .as_ref()
                    .filter(|q| q.state == QuestionState::Open)
            {
                return Some(format!("“{}”", typeset(&q.waiting.0)));
            }
            let queued = messages::waiting(run);
            match queued {
                0 if near.get() && run.state == RunState::Working => Some(format!(
                    "{} · {}",
                    crew.clock().stamp(run.last.at_ms),
                    super::record::line(&run.last)
                )),
                0 => None,
                1 => Some("1 message queued".into()),
                _ => Some(format!("{queued} messages queued")),
            }
        })
    };
    let pair = Memo::new(move |_| current.with(|r| pictures::choices(r.as_ref()?)));
    let outcome = Memo::new(move |_| {
        current.with(|r| {
            let run = r.as_ref()?;
            Some((
                run.newest.clone(),
                run.stuck.as_ref().and_then(|s| s.same.clone()),
                run.changed,
            ))
        })
    });
    let action = Memo::new(move |_| {
        current.with(|r| {
            let run = r.as_ref()?;
            if review::waiting(run) {
                return Some(format!("Review {}", run.name));
            }
            if run.state == RunState::NeedsYou && pictures::pictured(run).is_none() {
                return Some("See the question".into());
            }
            if run.stuck.is_some() {
                let place = crew.project(run)?;
                let can_write = place.standing.with(|s| {
                    s.needs.iter().any(|n| {
                        matches!(&n.from, NeedFrom::Run { run: who } if *who == run.run_id)
                            && n.offers
                                .iter()
                                .any(|o| matches!(o.deed, Deed::SayToRuns { .. }))
                    })
                });
                return can_write.then(|| format!("Tell {}", run.name));
            }
            None
        })
    });
    let press = move |_| {
        let Some(run) = current.get_untracked() else {
            return;
        };
        if run.stuck.is_some() {
            messages::direct(crew, run.run_id);
        } else if review::waiting(&run) {
            review::open(crew, &run.run_id);
        } else if let Some(asked) = Asked::of(&run) {
            crew.show(asked);
        }
    };
    view! {
        <li data-message-run=id.get_value().0 data-recipient=selected data-picture-keys=active
            data-depth=row.depth data-current=active style=("--depth", row.depth.to_string())
            on:focusin=move |_| chosen.set(Some(id.get_value()))>
            <div class="w-agents-branch" aria-hidden="true"
                data-needs=move || current.with(|r| r.as_ref().is_some_and(|r| matches!(sign(r), Icon::Flag)))>
                {move || current.with(|r| r.as_ref().map(|r| view! { <Sign icon=sign(r) /> }))}
            </div>
            <div class="w-agents-stand">
                <button class="link" data-agent-name data-first=active aria-label=name
                    aria-current=move || active().to_string() aria-pressed=selected
                    data-field=format!("agent-{}", id.get_value().0)
                    tabindex=move || if active() { 0 } else { -1 } on:click=look>{label}</button>
                " " <small><bdi>{part}</bdi></small>
                <p dir="auto"><span>{status}</span>{receipt}</p>
                <small class="w-agents-extra">{extra}</small>
                {move || action.get().map(|label| view! {
                    <button class="link" hidden=move || reader::deciding(world) on:click=press>{label}</button>
                })}
            </div>
            <div class="w-agents-output">
                {move || {
                    if let Some(pictures) = pair.get() {
                        return Some(view! { <pictures::Pair run=id.get_value() pictures /> }.into_any());
                    }
                    let (made, same, changed) = outcome.get()?;
                    if let Some(line) = same {
                        return Some(view! { <code dir="ltr">{work::diff::source_text(&line)}</code> }.into_any());
                    }
                    if let Some(made) = made {
                        let name = pictures::title(&made);
                        let step = made.step;
                        let when = crew.clock().stamp(made.at_ms);
                        let why = made.says.clone();
                        return Some(view! {
                            <button class="link w-agents-made" on:click=move |_| open_agent(world, id.get_value(), Some(step))>
                                <pictures::Thumbnail made />
                                <span><bdi>{name}</bdi><small>{when}</small>
                                    {why.map(|why| view! { <q dir="auto" hidden=move || !near.get()>{why.0}</q> })}
                                </span>
                            </button>
                        }.into_any());
                    }
                    let label = match changed {
                        0 => return None,
                        1 => "1 file changed".to_owned(),
                        n => format!("{n} files changed"),
                    };
                    Some(view! { <button class="link" on:click=look>{label}</button> }.into_any())
                }}
                {crew.project(&run).map(|place| view! { <Pulls world place id /> })}
            </div>
        </li>
    }.into_any()
}

#[component]
fn Pulls(world: World, place: Place, id: StoredValue<RunId>) -> impl IntoView {
    let pulls = work::pulls(world, place);
    let mine = Memo::new(move |_| {
        pulls.with(|list| {
            list.iter()
                .flat_map(|list| &list.mine)
                .filter_map(|pull| {
                    (pull.agent.as_ref()?.run_id == id.get_value()).then_some(pull.number)
                })
                .collect::<Vec<_>>()
        })
    });
    move || {
        mine.get()
            .into_iter()
            .map(move |number| {
                view! {
                    <button class="link" on:click=move |_| work::open_pull(world, place, number)>
                        <Sign icon=Icon::Pull /> {number}
                    </button>
                }
            })
            .collect_view()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::sample;

    #[test]
    fn the_agent_who_asks_stays_under_its_parent_even_when_it_finishes() {
        let mut root = sample::kite();
        let mut first = root.clone();
        first.run_id = RunId("first".into());
        first.under = Some(root.run_id.clone());
        let mut second = first.clone();
        second.run_id = RunId("second".into());
        let mut grandchild = second.clone();
        grandchild.under = Some(first.run_id.clone());
        grandchild.run_id = RunId("grandchild".into());
        root.state = RunState::Working;
        let before = order(&[&grandchild, &second, &first, &root]);
        assert_eq!(
            before
                .iter()
                .map(|r| (r.id.0.as_str(), r.depth))
                .collect::<Vec<_>>(),
            [
                (root.run_id.0.as_str(), 0),
                ("first", 1),
                ("grandchild", 2),
                ("second", 1)
            ]
        );
        grandchild.state = RunState::Reported;
        assert_eq!(order(&[&grandchild, &second, &first, &root]), before);
    }
}
