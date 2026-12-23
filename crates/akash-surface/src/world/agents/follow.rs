use akash_proto::{Deed, QuestionState, Run, RunAgent, RunDetail, RunId, RunRef, RunState};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Asked, Crew, New, Place, Thing, World, areas, question, things_in, together};
use crate::live;

pub(super) fn card(crew: Crew, run: &Run) -> New {
    New {
        id: format!("agents/run/{}", run.run_id.0),
        title: crew.label(run),
        line: run.project.clone(),
        body: areas::Body::Agents(super::Body::Following(run.run_id.clone())),
    }
}

/// A run may be started after the person has already come near the project.
/// New words and steps mustn't lay the project out again.
pub(super) fn furnish(crew: Crew) {
    let world = crew.world;
    let members = Memo::new(move |_| {
        crew.runs.with(|runs| {
            runs.iter()
                .map(|r| (r.run_id.clone(), r.project_id.clone()))
                .collect::<Vec<_>>()
        })
    });
    Effect::new(move |_| {
        members.track();
        for place in world.drawn.get() {
            place.project.track();
            let mut cards = things_in(world, place);
            place.things.with_untracked(|things| {
                cards.retain(|new| !things.iter().any(|t| t.id.with_value(|id| *id == new.id)));
            });
            if !cards.is_empty() {
                world.furnish(place, cards);
            }
        }
    });
}

pub(super) fn reach(project: &str, practice: bool) -> String {
    let copy = format!("May read and change text in a copy of {project}. No commands or network.");
    if practice {
        format!("{copy} Practice only. No model takes part.")
    } else {
        format!("{copy} What it reads goes to the model’s provider.")
    }
}

fn scope(agent: &RunAgent) -> &'static str {
    match agent {
        RunAgent::Practice => "Only its copy. No model.",
        RunAgent::Model { .. } => "Only its copy. Its provider gets what it reads.",
    }
}

/// F9 in a project must never pick one of several agents for the person.
pub(super) fn project_agent(crew: Crew, place: Place) -> Option<RunId> {
    crew.runs.with(|runs| {
        let mut here = runs.iter().filter(|run| {
            crew.in_place(run, place) && !matches!(run.state, RunState::Ready | RunState::Applied)
        });
        let one = here.next()?;
        here.next().is_none().then(|| one.run_id.clone())
    })
}

#[component]
pub fn ProjectLine(place: Place) -> impl IntoView {
    let crew = Crew::of(World::expect());
    let one = Memo::new(move |_| {
        place.project.track();
        place.name.track();
        project_agent(crew, place)
    });
    move || {
        let run = crew.find(&one.get()?)?;
        let name = if crew.sample.is_none() && run.by == RunAgent::Practice {
            "the practice agent".to_owned()
        } else {
            crew.label(&run)
        };
        let id = StoredValue::new(run.run_id);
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
            <p class="line w-agents-project-line">
                <button class="link" on:mousedown=|e| e.prevent_default()
                    on:click=move |_| crew.follow(&id.get_value())>"Follow " {name}</button>
                <span>{now}</span>
                <small>{scope(&run.by)}</small>
                <button class="link" aria-keyshortcuts="F9" on:mousedown=|e| e.prevent_default()
                    disabled=move || crew.pending.with(|busy| id.with_value(|id| busy.contains(id)))
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { crew.toggle(id.get_value()); }>
                    <kbd aria-hidden="true">"F9"</kbd>
                    {move || if matches!(status.get(), Some((true, _, _))) { "Let it go on" } else { "Stop" }}
                </button>
            </p>
        })
    }
}

#[component]
pub(super) fn All(crew: Crew, thing: Thing) -> impl IntoView {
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
        <section class="w-agents-follow" aria-label="All agents">
            <div class="w-agents-roll">
                <ul class="w-agents-grid" aria-label="Agents">
                    <For
                        each=move || crew.runs.with(|runs| runs.iter().map(|run| run.run_id.clone()).collect::<Vec<_>>())
                        key=|id| id.clone()
                        children=move |id| view! { <Person crew id /> }
                    />
                </ul>
            </div>
            <footer class="w-agents-actions">
                {move || questions.get().map(|(asked, label)| view! {
                    <button class="primary" data-first on:click=move |_| crew.show(asked.clone())>
                        <kbd aria-hidden="true">"F8"</kbd> {label}
                    </button>
                })}
                <button class="secondary w-agents-back" on:click=move |_| crew.world.close(thing)>
                    <kbd aria-hidden="true">"Esc"</kbd> "Back to your line"
                </button>
            </footer>
        </section>
    }
}

#[component]
fn Person(crew: Crew, id: RunId) -> impl IntoView {
    let Some(run) = crew.find(&id) else {
        return ().into_any();
    };
    let id = StoredValue::new(id);
    let status = Memo::new(move |_| {
        crew.runs.with(|all| {
            let run = all.iter().find(|r| id.with_value(|id| *id == r.run_id))?;
            Some((run.because.clone(), run.state))
        })
    });
    let read = move || crew.follow(&id.get_value());
    let toggle = move || crew.toggle(id.get_value());
    let key = move |e: web_sys::KeyboardEvent| {
        if question::plain(&e) && !e.shift_key() && e.key() == "F9" {
            e.prevent_default();
            if !e.repeat() {
                toggle();
            }
        }
    };
    let label = format!("{} · {}", run.project, crew.label(&run));
    view! {
        <li on:keydown=key>
            <div>
                <button class="link" on:click=move |_| read()>{label}</button>
                <p><bdi>{run.task}</bdi></p>
                <p class:needs=move || matches!(status.get(), Some((_, RunState::NeedsYou)))>
                    {move || status.get().map(|(line, _)| line)}
                </p>
                <small>{scope(&run.by)}</small>
            </div>
            {move || {
                let label = match status.get()?.1 {
                    RunState::Working | RunState::NeedsYou => "Stop",
                    RunState::Stopped | RunState::Failed => "Go on",
                    _ => return None,
                };
                Some(view! {
                    <button class="secondary" aria-keyshortcuts="F9"
                        disabled=move || crew.pending.with(|busy| id.with_value(|id| busy.contains(id)))
                        on:click=move |e| if e.is_trusted() { toggle(); }>
                        <kbd aria-hidden="true">"F9"</kbd> {label}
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
    let review = Memo::new(move |_| {
        current.with(|run| {
            run.as_ref().is_some_and(|r| match r.state {
                RunState::Ready | RunState::Applied => true,
                RunState::Stopped | RunState::Failed => r.changed > 0,
                _ => false,
            })
        })
    });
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
    let count = Memo::new(move |_| current.with(|run| run.as_ref().map(|r| r.steps)));
    let since = crew.clock().stamp(run.started_ms);
    let scope = reach(&run.project, run.by == RunAgent::Practice);
    let stop = move |e: web_sys::MouseEvent| {
        if !e.is_trusted() {
            return;
        }
        match state.get_untracked() {
            Some(RunState::Working | RunState::NeedsYou) => world.run(Deed::StopRun {
                run: id.get_value(),
            }),
            Some(RunState::Stopped | RunState::Failed) => crew.resume(id.get_value(), None),
            _ => world.trouble("That agent isn’t working now."),
        }
    };
    let name = crew.name(&run);
    let step_id = format!("steps-{}", thing.key);
    view! {
        <section class="w-agents-follow" aria-label="Following the agent">
            <div class="w-agents-roll w-agents-stack" tabindex="0" data-first>
                <p>"At " {since} " you said: " <bdi>{run.task}</bdi></p>
                <p role="status"><strong>{now}</strong></p>
                {said}
                <p class="w-agents-quiet">{scope}</p>
                <button class="link" aria-controls=step_id.clone()
                    aria-expanded=move || read.get().to_string()
                    on:click=move |_| read.update(|open| *open = !*open)>
                    {move || if read.get() { "Hide steps" } else { "Show steps" }}
                </button>
                <div id=step_id.clone()>
                    <Show when=move || read.get()>
                        <Steps crew id count />
                    </Show>
                </div>
            </div>
            <footer class="w-agents-actions">
                <Show when=move || review.get()>
                    <button class="primary" on:click=move |_| world.run(Deed::ReviewRun { run: id.get_value() })>
                        "Review the result"
                    </button>
                </Show>
                {move || question.get().map(|(asked, open)| view! {
                    <button class=if open { "primary" } else { "secondary" } on:click=move |_| crew.show(asked.clone())>
                        {if open { "Answer the question" } else { "See the question" }}
                    </button>
                })}
                <Show when=move || matches!(state.get(), Some(RunState::Working | RunState::NeedsYou | RunState::Stopped | RunState::Failed))>
                    <button class="secondary" aria-keyshortcuts="F9" on:click=stop disabled=pending>
                        <kbd aria-hidden="true">"F9"</kbd>
                        {let name = name.clone(); move || match state.get() {
                            Some(RunState::Stopped | RunState::Failed) => format!("Let {name} go on"),
                            _ => "Stop".into(),
                        }}
                    </button>
                </Show>
            </footer>
        </section>
    }.into_any()
}

#[component]
fn Steps(crew: Crew, id: StoredValue<RunId>, count: Memo<Option<u32>>) -> impl IntoView {
    let detail = RwSignal::new(None::<Result<RunDetail, String>>);
    let again = RwSignal::new(0_u32);
    Effect::new(move |_| {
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
            if count.try_get_untracked() == Some(Some(seq))
                && again.try_get_untracked() == Some(attempt)
            {
                detail.set(Some(seen.map_err(|e| e.message)));
            }
        });
    });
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
            view! {
                <ol class="w-agents-steps" aria-label="Steps">{steps}</ol>
            }
            .into_any()
        }
    }
}
