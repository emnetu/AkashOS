use akash_proto::{
    Deed, MayChange, ProviderId, QuestionState, Run, RunAgent, RunDetail, RunId, RunRef, RunState,
    RunStepKind,
};
use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{
    Asked, Crew, New, Place, Thing, World, areas, messages, question, reader, review, things_in,
    together, tree,
};
use crate::{
    live,
    world::keys::{self, Keys},
};

pub(super) fn latest<'a>(runs: impl Iterator<Item = &'a Run>) -> Option<&'a Run> {
    runs.filter(|run| !reader::only_reads(run))
        .max_by_key(|run| (run.since_ms.max(run.last.at_ms), run.started_ms))
}

pub(super) fn closed(run: &Run) -> bool {
    run.refused
}

pub(super) fn status(run: &Run) -> &'static str {
    match run.state {
        RunState::Working if run.stuck.is_some() => "Stuck",
        RunState::Working => "Working",
        RunState::NeedsYou => "Needs you",
        RunState::Applied if run.last.kind == RunStepKind::Undone => "Partly undone",
        RunState::Applied => "Put in",
        _ if run.last.kind == RunStepKind::Undone => "Undone",
        RunState::Ready if run.changed == 0 => "No changes",
        RunState::Ready | RunState::Reported => "Finished",
        RunState::Stopped if run.cut_off => "Interrupted",
        RunState::Stopped if closed(run) => "You put nothing in. Copy kept.",
        RunState::Stopped => "Stopped",
        RunState::Failed => "Failed",
    }
}

pub(super) fn settled(run: &Run) -> bool {
    match run.state {
        RunState::Ready => !review::waiting(run),
        RunState::Reported | RunState::Applied => true,
        RunState::Stopped => !run.cut_off,
        _ => false,
    }
}

pub(super) fn card(crew: Crew, run: &Run) -> New {
    let task = super::task_words(run, &run.task);
    let line = if settled(run) {
        format!(
            "{} · {} · {task}",
            status(run),
            crew.clock().stamp(run.since_ms)
        )
    } else {
        format!("{} · {task}", status(run))
    };
    New {
        id: format!("agents/run/{}", run.run_id.0),
        title: crew.label(run),
        line,
        body: areas::Body::Agents(super::Body::Following(run.run_id.clone())),
    }
}

/// Only an explicit start here can make the work give way. The stream may
/// already have put this same card at the end of the project.
pub(super) fn started(crew: Crew, place: Place, run: &Run) {
    let world = crew.world;
    let thing = world.beside(place, card(crew, run));
    if world.is_in(place) {
        world.come(place);
    } else {
        world.visit(place);
    }
    world.fill(thing);
    world.look_into(thing);
}

/// A run may be started after the person has already come near the project.
/// New words and steps mustn't lay the project out again.
pub(super) fn furnish(crew: Crew) {
    let world = crew.world;
    let cards = Memo::new(move |_| {
        crew.runs.with(|runs| {
            runs.iter()
                .map(|r| {
                    (
                        r.run_id.clone(),
                        r.project_id.clone(),
                        status(r),
                        r.since_ms,
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    Effect::new(move |_| {
        if cards.with(Vec::is_empty) {
            return;
        }
        for place in world.drawn.get() {
            place.project.track();
            let mut cards = things_in(world, place);
            place.things.with_untracked(|things| {
                // A short card can be visible before Following has ever been drawn.
                cards.retain(|new| {
                    let Some(card) = things.iter().find(|t| t.id.with_value(|id| *id == new.id))
                    else {
                        return true;
                    };
                    if card.line.with_untracked(|line| *line != new.line) {
                        card.line.set(new.line.clone());
                    }
                    false
                });
            });
            if !cards.is_empty() {
                world.furnish(place, cards);
            }
        }
    });
}

pub(super) fn reach(run: &Run) -> String {
    let change = match &run.may_change {
        MayChange::Everything => "May change text in the copy.".into(),
        MayChange::Only { paths } => format!("May change only {}.", paths.join(", ")),
        MayChange::Except { paths } => {
            format!("May change everything except {}.", paths.join(", "))
        }
        MayChange::Nothing => "May change nothing.".into(),
    };
    let who = match run.by {
        RunAgent::Practice => "Practice only. No model takes part.",
        RunAgent::Sample => "Sample data. Nobody is at work.",
        RunAgent::Model { .. } if super::start::stand_in(&run.by) => "Nothing goes to GitHub.",
        RunAgent::Model {
            provider: ProviderId::Copilot,
            ..
        } => "What it reads in the copy goes to GitHub Copilot with your task.",
        RunAgent::Model { .. } => "Your task and what it reads go to the model’s provider.",
    };
    format!(
        "May read text in a copy of {}. {change} No commands. {who}",
        run.project
    )
}

fn scope(agent: &RunAgent) -> &'static str {
    match agent {
        RunAgent::Practice => "Only its copy. No model.",
        RunAgent::Sample => "Sample data. Nobody is at work.",
        RunAgent::Model { .. } if super::start::stand_in(agent) => "Local test stand-in. No model.",
        RunAgent::Model { .. } => "Only its copy. Its provider gets your task and what it reads.",
    }
}

/// F9 in a project must never pick one of several agents for the person.
pub(super) fn project_agent(crew: Crew, place: Place) -> Option<RunId> {
    crew.runs.with(|runs| {
        let mut here = runs.iter().filter(|run| {
            crew.in_place(run, place)
                && !reader::only_reads(run)
                && !closed(run)
                && !matches!(
                    run.state,
                    RunState::Ready | RunState::Reported | RunState::Applied
                )
        });
        let one = here.next()?;
        here.next().is_none().then(|| one.run_id.clone())
    })
}

#[component]
pub fn ProjectLine(place: Place) -> impl IntoView {
    let crew = Crew::of(World::expect());
    let team = Memo::new(move |_| tree::in_project(crew, place));
    let one = Memo::new(move |_| {
        place.project.track();
        place.name.track();
        project_agent(crew, place)
    });
    move || {
        if team.get() {
            return Some(
                view! {
                    <button class="link" hidden=move || reader::deciding(crew.world)
                        on:click=move |_| { super::open_tree(crew.world, place); }>
                        "See the agents"
                    </button>
                }
                .into_any(),
            );
        }
        let run = crew.find(&one.get()?)?;
        let name = crew.label(&run);
        let id = StoredValue::new(run.run_id);
        let shortcut = move || {
            let world = crew.world;
            let at = world.at.get();
            (at.place == Some(place.key)
                && world.inside.get()
                && !world.asking.is_open()
                && at
                    .thing
                    .and_then(|key| world.thing(key))
                    .is_none_or(|thing| {
                        thing
                            .body
                            .with_value(|body| matches!(body, areas::Body::Work(_)))
                    }))
            .then(|| keys::spoken("F9"))
        };
        let status = Memo::new(move |_| {
            crew.runs.with(|runs| {
                let run = runs.iter().find(|r| id.with_value(|id| *id == r.run_id))?;
                let stopped = matches!(run.state, RunState::Stopped | RunState::Failed);
                let words = match run.state {
                    RunState::NeedsYou => run.question.as_ref().map(|q| &q.doing),
                    RunState::Working => run.saying.as_ref().or(run.last.said.as_ref()),
                    _ => None,
                };
                let text = match words {
                    Some(said) => said.0.clone(),
                    None if stopped => run.because.clone(),
                    None => run.last.text.clone(),
                };
                Some((stopped, words.is_some(), text))
            })
        });
        let now = move || {
            let (_, quoted, text) = status.get()?;
            Some(if quoted {
                view! { <q dir="auto">{text}</q> }.into_any()
            } else {
                text.into_any()
            })
        };
        Some(view! {
            <p class="line w-agents-project-line" hidden=move || reader::deciding(crew.world)>
                <button class="link" on:mousedown=|e| e.prevent_default()
                    on:click=move |_| crew.follow(&id.get_value())>"Follow " {name}</button>
                <span>{now}</span>
                <small>{scope(&run.by)}</small>
                <button class="link" aria-keyshortcuts=shortcut on:mousedown=|e| e.prevent_default()
                    on:keydown=|e| if super::held_enter(&e) { e.prevent_default(); }
                    disabled=move || crew.pending.with(|busy| id.with_value(|id| busy.contains(id)))
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { crew.toggle(id.get_value()); }>
                    <Keys of="F9" attr:aria-hidden="true" />
                    {move || if matches!(status.get(), Some((true, _, _))) { "Let it go on" } else { "Stop" }}
                </button>
            </p>
        }.into_any())
    }
}

fn order(runs: &[Run]) -> Vec<RunId> {
    reader::without_read(runs)
        .into_iter()
        .map(|run| run.run_id.clone())
        .collect()
}

#[component]
pub(super) fn All(crew: Crew, thing: Thing) -> impl IntoView {
    let grid = NodeRef::<html::Ul>::new();
    let rows = Memo::new(move |_| crew.runs.with(|runs| order(runs)));
    let working = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let at_work = runs.iter().filter(|r| r.state == RunState::Working).count();
            (at_work, reader::without_read(runs).len())
        })
    });
    Effect::new(move |_| {
        let (at_work, total) = working.get();
        let verb = if at_work == 1 { "is" } else { "are" };
        thing.line.set(match total {
            0 | 1 => String::new(),
            n if at_work == n => format!("All {n} agents are working."),
            n => format!("{at_work} of your {n} agents {verb} working."),
        });
    });
    let common = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let practice = runs.first()?.by == RunAgent::Practice;
            if runs.iter().any(|run| (run.by == RunAgent::Practice) != practice
                || run.by == RunAgent::Sample || super::start::stand_in(&run.by)) {
                None
            } else if practice {
                Some("They can only change their copies. No model takes part.")
            } else {
                Some("They can only change their copies. Their providers get your tasks and what they read.")
            }
        })
    });
    let key = move |e: KeyboardEvent| {
        if super::held_enter(&e) {
            e.prevent_default();
            return;
        }
        if !question::plain(&e) || !matches!(e.key().as_str(), "ArrowDown" | "ArrowUp") {
            return;
        }
        e.prevent_default();
        let Some(grid) = grid.get_untracked() else {
            return;
        };
        tree::move_by(&grid, e.key() == "ArrowDown");
    };
    let questions = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let groups = together::waiting(runs);
            let asked = groups.first().and_then(|group| Asked::of(group[0]))?;
            let total = groups.iter().map(Vec::len).sum::<usize>();
            let label = match (total, groups.len()) {
                (1, _) => "One agent asks".into(),
                (n, 1) => format!("{n} agents ask one question"),
                (n, m) => format!("{n} agents ask {m} questions"),
            };
            Some((asked, label))
        })
    });
    view! {
        <section class="w-agents-follow" aria-label="All agents" on:keydown=key
            inert=move || reader::deciding(crew.world)>
            <div class="w-agents-roll">
                <Show when=move || rows.with(Vec::is_empty)>
                    <p role="status">"Nobody is working for you."</p>
                </Show>
                <ul class="w-agents-grid" aria-label="Agents" node_ref=grid
                    tabindex="-1" data-first=move || questions.with(Option::is_none)>
                    <For
                        each=move || rows.get()
                        key=|id| id.clone()
                        children=move |id| view! { <Person crew id common /> }
                    />
                </ul>
            </div>
            <footer class="w-agents-actions" hidden=move || reader::deciding(crew.world)>
                {move || questions.get().map(|(asked, label)| view! {
                    <button class="primary" data-first
                        on:click=move |_| crew.show(asked.clone())>
                        {label}
                    </button>
                })}
                <small><kbd>"↑ ↓"</kbd> " Choose " <kbd>"→"</kbd> " Follow"</small>
                <small>{move || common.get()}</small>
                <button class="secondary w-agents-back" on:click=move |_| crew.back(thing)>
                    "Back to your line"
                </button>
            </footer>
        </section>
    }
}

#[component]
fn Person(crew: Crew, id: RunId, common: Memo<Option<&'static str>>) -> impl IntoView {
    let Some(run) = crew.find(&id) else {
        return ().into_any();
    };
    let id = StoredValue::new(id);
    let now = Memo::new(move |_| {
        crew.runs.with(|all| {
            let run = all.iter().find(|r| id.with_value(|id| *id == r.run_id))?;
            let end = settled(run)
                .then(|| format!("{} · {}", status(run), crew.clock().stamp(run.since_ms)));
            Some((run.because.clone(), run.state, end, closed(run)))
        })
    });
    let read = move || crew.follow(&id.get_value());
    let toggle = move || crew.toggle(id.get_value());
    let focused = RwSignal::new(false);
    let key = move |e: KeyboardEvent| {
        if !question::trusted(&e) {
            return;
        }
        if messages::row_key(crew, &e, &id.get_value()) {
            return;
        }
        if keys::pressed("F9", &e) {
            if !e.repeat() {
                toggle();
            }
        } else if keys::pressed("Right", &e) {
            if !e.repeat() {
                read();
            }
        } else {
            return;
        }
        e.prevent_default();
    };
    let label = format!("{} · {}", run.project, crew.label(&run));
    let words = super::task_words(&run, &run.task);
    let task = format!("Follow {label}: {words}");
    let since = crew.clock().stamp(run.started_ms);
    let reach = scope(&run.by);
    view! {
        <li class:w-agents-ended=move || now.with(|r| matches!(r, Some((_, _, Some(_), _))))
            data-message-run=id.get_value().0
            data-recipient=move || messages::selected(crew, &id.get_value()).map(|yes| yes.to_string())
            on:keydown=key on:focusin=move |_| focused.set(true) on:focusout=move |_| focused.set(false)>
            <div>
                <button class="link" data-agent-name aria-label=task
                    aria-pressed=move || messages::selected(crew, &id.get_value()).map(|yes| yes.to_string())
                    on:click=move |e| if e.detail() < 2 { read(); }>{label}</button>
                " " <small>{move || now.get().and_then(|(_, _, end, _)| end).unwrap_or_else(|| since.clone())}</small>
                <p><bdi>{words}</bdi></p>
                <Show when=move || now.with(|r| matches!(r, Some((_, _, None, _))))>
                    <p class:needs=move || matches!(now.get(), Some((_, RunState::NeedsYou, ..)))>
                        {move || now.get().map(|(line, ..)| line)}
                    </p>
                    {move || common.get().is_none().then(|| view! { <small>{reach}</small> })}
                </Show>
            </div>
            {move || {
                let (_, state, _, closed) = now.get()?;
                let label = match state {
                    RunState::Working | RunState::NeedsYou => "Stop",
                    RunState::Stopped | RunState::Failed if !closed => "Go on",
                    _ => return None,
                };
                Some(view! {
                    <button class="secondary" aria-keyshortcuts=move || focused.get().then(|| keys::spoken("F9"))
                        hidden=move || reader::deciding(crew.world)
                        disabled=move || crew.pending.with(|busy| id.with_value(|id| busy.contains(id)))
                        on:click=move |e| if e.is_trusted() && e.detail() < 2 { toggle(); }>
                        <Keys of="F9" attr:aria-hidden="true" /> {label}
                    </button>
                })
            }}
        </li>
    }.into_any()
}

#[component]
pub(super) fn Following(crew: Crew, thing: Thing, id: RunId) -> impl IntoView {
    let world = crew.world;
    let id = StoredValue::new(id);
    let current = Memo::new(move |_| {
        crew.runs
            .with(|runs| id.with_value(|id| runs.iter().find(|r| r.run_id == *id).cloned()))
    });
    let Some(run) = current.get_untracked() else {
        return view! { <p role="status">"That agent isn’t here any more."</p> }.into_any();
    };
    let state = Memo::new(move |_| current.with(|run| run.as_ref().map(|r| r.state)));
    let review = Memo::new(move |_| current.with(|run| run.as_ref().and_then(review::action)));
    let waiting = Memo::new(move |_| current.with(|run| run.as_ref().is_some_and(review::waiting)));
    let done = Memo::new(move |_| current.with(|run| run.as_ref().is_some_and(settled)));
    let question = Memo::new(move |_| {
        current.with(|run| {
            let run = run.as_ref()?;
            Some((
                Asked::of(run)?,
                run.question.as_ref()?.state == QuestionState::Open,
            ))
        })
    });
    let pending = move || {
        crew.pending
            .with(|busy| id.with_value(|id| busy.contains(id)))
    };
    let now = move || {
        current.with(|run| {
            run.as_ref()
                .map(|r| r.because.clone())
                .unwrap_or_else(|| "That agent isn’t here any more.".into())
        })
    };
    let said = move || {
        current.with(|run| {
            let run = run.as_ref()?;
            let words = run
                .saying
                .as_ref()
                .or(run.report.as_ref())
                .or(run.last.said.as_ref())?;
            Some(view! { <p class="w-agents-said"><q dir="auto">{words.0.clone()}</q></p> })
        })
    };
    let read = RwSignal::new(false);
    let compact = move || done.get() && !read.get();
    let count = Memo::new(move |_| current.with(|run| run.as_ref().map(|r| r.steps)));
    let scope = Memo::new(move |_| current.with(|run| run.as_ref().map(reach)));
    let back = move |e: KeyboardEvent| {
        if messages::type_here(crew, &e) {
            return;
        }
        if super::held_enter(&e) {
            e.prevent_default();
        } else if e.key() == "ArrowLeft" && question::plain(&e) {
            e.prevent_default();
            if !e.repeat() {
                world.escape();
            }
        }
    };
    let can_turn = move || current.with(|run| run.as_ref().is_some_and(can_toggle));
    let stop = move |e: web_sys::MouseEvent| {
        if e.is_trusted() && e.detail() < 2 && !crew.toggle(id.get_value()) {
            world.trouble("That agent isn’t working now.");
        }
    };
    let again = format!("Let {} go on", crew.name(&run));
    let action = Memo::new(move |_| match state.get() {
        Some(RunState::Stopped | RunState::Failed) => again.clone(),
        _ => "Stop".into(),
    });
    let step_id = format!("steps-{}", thing.key);
    let steps = move || {
        view! {
            <button class="link" aria-controls=format!("steps-{}", thing.key)
                aria-expanded=move || read.get().to_string()
                on:click=move |_| read.update(|open| *open = !*open)>
                {move || if read.get() { "Hide steps" } else { "Show steps" }}
            </button>
        }
    };
    view! {
        <section class="w-agents-follow" class:w-agents-finished=done class:w-agents-compact=compact
            data-message-run=id.get_value().0
            hidden=move || reader::deciding(world)
            aria-label="Following the agent" on:keydown=back>
            <div class="w-agents-roll w-agents-stack" tabindex="0" data-first=move || !compact() hidden=compact>
                {crew.task(&run)}
                {super::model(&run.by)}
                <p role="status"><strong>{now}</strong></p>
                {said}
                <p class="w-agents-quiet">{scope}</p>
                <Show when=move || !done.get()>{steps}</Show>
                <div id=step_id>
                    <Show when=move || read.get()>
                        <Steps crew id count />
                    </Show>
                </div>
            </div>
            <footer class="w-agents-actions" data-first=compact tabindex="-1">
                {move || review.get().map(|label| view! {
                    <button class=move || if waiting.get() { "primary" } else { "link" }
                        on:click=move |_| world.run(Deed::ReviewRun { run: id.get_value() })>
                        {label}
                    </button>
                })}
                <Show when=move || done.get()>{steps}</Show>
                {move || question.get().filter(|_| !compact()).map(|(asked, open)| view! {
                    <button class=if open { "primary" } else { "secondary" } on:click=move |_| crew.show(asked.clone())>
                        {if open { "Answer the question" } else { "See the question" }}
                    </button>
                })}
                <Show when=can_turn>
                    <button class=move || if compact() { "link" } else { "secondary" }
                        aria-label=action aria-keyshortcuts=move || (world.at.get().thing == Some(thing.key)).then(|| keys::spoken("F9"))
                        on:click=stop disabled=pending>
                        <Keys of="F9" attr:aria-hidden="true" />
                        {move || if compact() { "Go on".to_owned() } else { action.get() }}
                    </button>
                </Show>
            </footer>
        </section>
    }.into_any()
}

pub(super) fn can_toggle(run: &Run) -> bool {
    !closed(run)
        && matches!(
            run.state,
            RunState::Working | RunState::NeedsYou | RunState::Stopped | RunState::Failed
        )
}

#[component]
fn Steps(crew: Crew, id: StoredValue<RunId>, count: Memo<Option<u32>>) -> impl IntoView {
    let again = RwSignal::new(0_u32);
    let detail = details(crew, id, count, again);
    let clock = crew.clock();
    move || match detail.get() {
        None => view! { <p role="status">"Getting the steps…"</p> }.into_any(),
        Some(Err(message)) => view! {
            <p role="alert">{message}</p>
            <button class="link" on:click=move |_| again.update(|n| *n += 1)>
                "Try again"
            </button>
        }
        .into_any(),
        Some(Ok(detail)) => {
            let steps = detail
                .steps
                .into_iter()
                .map(|step| {
                    view! {
                        <li>
                            <time>{clock.stamp(step.at_ms)}</time>
                            <div>
                                {step.text}
                                {step.path.map(|path| view! { " " <bdi>{path}</bdi> })}
                                {step.said.map(|said| view! { <p><q dir="auto">{said.0}</q></p> })}
                            </div>
                        </li>
                    }
                })
                .collect_view();
            view! { <ol class="w-agents-steps" aria-label="Steps">{steps}</ol> }.into_any()
        }
    }
}

pub(super) fn details(
    crew: Crew,
    id: StoredValue<RunId>,
    count: Memo<Option<u32>>,
    again: RwSignal<u32>,
) -> ReadSignal<Option<Result<RunDetail, String>>> {
    let detail = RwSignal::new(None::<Result<RunDetail, String>>);
    let loaded = StoredValue::new(crew.restored.get_untracked());
    Effect::new(move |_| {
        let revision = crew.restored.get();
        if loaded.get_value() != revision {
            loaded.set_value(revision);
            detail.set(None);
        }
        let attempt = again.get();
        let Some(seq) = count.get() else {
            detail.set(Some(Err("That agent isn’t here any more.".into())));
            return;
        };
        let id = id.get_value();
        if let Some(sample) = crew.sample {
            detail.set(Some(sample.detail(crew, &id)));
            return;
        }
        spawn_local(async move {
            let request = RunRef { run_id: id };
            let seen = live::post::<RunDetail>("/api/run/get", &request, None).await;
            if crew.restored.try_get_untracked() == Some(revision)
                && count.try_get_untracked() == Some(Some(seq))
                && again.try_get_untracked() == Some(attempt)
            {
                let result = seen.map_err(|e| e.message).and_then(|detail| {
                    if detail.run.run_id == request.run_id {
                        Ok(detail)
                    } else {
                        Err("These steps belong to a different agent.".into())
                    }
                });
                detail.set(Some(result));
            }
        });
    });
    detail.read_only()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::{receive, sample};
    use akash_proto::RunUpdates;

    #[test]
    fn a_new_agent_stays_first_when_it_finishes_behind_an_older_question() {
        let mut runs = vec![sample::kite()];
        let mut latest = runs[0].clone();
        latest.run_id = RunId("new".into());
        latest.started_ms += 1;
        latest.question = None;
        for state in [RunState::Working, RunState::Ready] {
            latest.state = state;
            latest.steps += 1;
            let updates = RunUpdates {
                cursor: latest.steps.into(),
                runs: vec![latest.clone()],
                present: None,
            };
            receive(&mut runs, updates.cursor - 1, &updates);
            assert_eq!(order(&runs)[0], latest.run_id);
        }
    }

    #[test]
    fn only_changes_awaiting_a_decision_call_for_review() {
        let mut run = sample::kite();
        run.state = RunState::Ready;
        run.last.kind = RunStepKind::Finished;
        run.changed = 1;
        assert!(!settled(&run));
        assert_eq!(review::action(&run), Some("Review the result"));
        for (state, kind, changed) in [
            (RunState::Ready, RunStepKind::Finished, 0),
            (RunState::Applied, RunStepKind::Applied, 1),
            (RunState::Ready, RunStepKind::Undone, 1),
            (RunState::Stopped, RunStepKind::Stopped, 1),
        ] {
            run.state = state;
            run.last.kind = kind;
            run.changed = changed;
            assert!(settled(&run));
            assert_eq!(review::action(&run), Some("See what it did"));
        }
    }

    #[test]
    fn a_declined_handover_is_not_a_stop_or_interruption() {
        let mut run = sample::kite();
        run.state = RunState::Stopped;
        run.question = None;
        run.last.kind = RunStepKind::Stopped;
        run.report = Some(akash_proto::Said("Done.".into()));
        assert_eq!(status(&run), "Stopped");
        run.cut_off = true;
        assert_eq!(status(&run), "Interrupted");
        run.cut_off = false;
        run.report = None;
        run.refused = true;
        assert_eq!(status(&run), "You put nothing in. Copy kept.");
        assert!(closed(&run));
        assert!(settled(&run));
    }

    #[test]
    fn returning_after_an_undo_shows_it_even_when_another_agent_started_later() {
        let mut one = sample::kite();
        let mut two = one.clone();
        two.started_ms += 100;
        two.since_ms += 100;
        two.state = RunState::Reported;
        one.state = RunState::Ready;
        one.last.kind = RunStepKind::Undone;
        one.last.at_ms = two.since_ms + 1;
        let latest = latest([&two, &one].into_iter()).unwrap();
        assert_eq!(status(latest), "Undone");
    }

    #[test]
    fn an_agent_below_another_reports_instead_of_asking_for_review() {
        let mut run = sample::kite();
        run.under = Some(RunId("above".into()));
        run.state = RunState::Reported;
        run.changed = 1;
        assert!(settled(&run));
        assert_eq!(review::action(&run), Some("See what it did"));
        run.state = RunState::Ready;
        assert!(!review::waiting(&run));
        assert_eq!(review::action(&run), Some("See what it did"));
    }
}
