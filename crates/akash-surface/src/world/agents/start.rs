//! An offer can only prepare. The request is made from the confirmation itself.

use akash_proto::{
    Deed, Offer, ProjectId, Run, RunAgent, RunPlan, RunPreview, RunStart, RunState, RunWith,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{AbortController, KeyboardEvent};

use super::{Body, Crew, Key, New, Place, Thing, Words, World, areas, follow::reach, question};
use crate::{
    live,
    world::keys::{self, Keys},
};

const START: &str = "Start a practice agent";
const WAY: &str = "Have an agent do something";

#[component]
pub fn StartWay(place: Place) -> impl IntoView {
    let world = World::expect();
    view! {
        <button class="link" aria-keyshortcuts=keys::spoken("Ctrl Shift Enter")
            title="See what the practice agent may do before it starts"
            on:mousedown=|event| event.prevent_default()
            on:keydown=|event| if super::held_enter(&event) { event.prevent_default(); }
            on:click=move |event| if event.is_trusted() && event.detail() < 2 {
                begin(world, Some(place));
            }>
            {WAY} " " <Keys of="Ctrl Shift Enter" attr:aria-hidden="true" />
        </button>
    }
}

pub(super) fn begin(world: World, place: Option<Place>) {
    world.run(Deed::PrepareRun {
        project: place.and_then(|p| p.project.get_untracked()),
        task: String::new(),
    });
}

pub(super) fn watch(crew: Crew) {
    let world = crew.world;
    Effect::new(move |_| {
        let Some((id, at, text)) = crew.started.get() else {
            return;
        };
        if world
            .said
            .with(|said| said.as_ref().is_none_or(|s| s.text != text))
        {
            crew.started.set(None);
        } else if world.at.get() != at
            || !crew.runs.with(|runs| {
                runs.iter().any(|run| {
                    run.run_id == id && matches!(run.state, RunState::Working | RunState::NeedsYou)
                })
            })
        {
            crew.started.set(None);
            world.said.set(None);
        }
    });
}

/// Keep the person's spelling and case, in particular in paths and names.
fn task(words: &Words) -> Option<&str> {
    let text = words.text.as_str();
    for opening in [
        "start a practice agent",
        "start practice agent",
        "start an agent",
        "ask a practice agent",
        "ask an agent",
        "practice agent",
        "agent",
    ] {
        if let Some((head, rest)) = text.split_at_checked(opening.len())
            && head.eq_ignore_ascii_case(opening)
            && (rest.is_empty() || rest.starts_with([' ', ':']))
        {
            let rest = rest.trim_start_matches([' ', ':']);
            return Some(rest.strip_prefix("to ").unwrap_or(rest));
        }
    }
    (words.fit(START) || words.fit(WAY)).then_some("")
}

pub(super) fn offer(crew: Crew, words: &Words) -> Option<Offer> {
    if crew.world.sample && crew.sample.is_none() {
        return None;
    }
    let task = task(words)?;
    let project = crew.world.here().and_then(|p| p.project.get());
    Some(Offer {
        label: if task.is_empty() {
            START.into()
        } else {
            format!("{START} to {task}")
        },
        effect: "See what it may do before it starts. No model takes part.".into(),
        way_back: true,
        deed: Deed::PrepareRun {
            project,
            task: task.into(),
        },
    })
}

pub(super) fn prepare(crew: Crew, project: Option<ProjectId>, task: String) {
    let world = crew.world;
    if world.sample && crew.sample.is_none() {
        world.trouble("You can’t start an agent in these sample projects.");
        return;
    }
    let available = |p: &Place| !p.desk && (world.sample || p.project.get_untracked().is_some());
    let place = match project {
        Some(id) => {
            let Some(place) = world.place_of(&id) else {
                world.trouble("That project isn’t shared any more.");
                return;
            };
            Some(place)
        }
        None => world.here().filter(available).or_else(|| {
            world.places.with_untracked(|all| {
                let mut projects = all.iter().copied().filter(available);
                let first = projects.next()?;
                projects.next().is_none().then_some(first)
            })
        }),
    };
    open(crew, place, task);
}

fn open(crew: Crew, place: Option<Place>, task: String) {
    let world = crew.world;
    let project = place.map(|p| p.key);
    crew.open(
        place,
        New {
            id: format!("agents/prepare/{}", world.key()),
            title: if world.sample {
                "Practice agent · Sample data"
            } else {
                "Practice agent"
            }
            .into(),
            line: "Before it starts".into(),
            body: areas::Body::Agents(Body::Prepare { project, task }),
        },
    );
}

fn practice(project_id: ProjectId, task: String) -> RunStart {
    RunStart {
        project_id,
        task,
        about: None,
        may_change: Default::default(),
        with: RunWith::Practice { script: Vec::new() },
    }
}

enum Preview {
    Checking,
    Ready(Option<String>),
    Blocked(String),
}

// Changing project opens a new confirmation. Typing a task doesn't change its scope.
fn preview(project: Option<ProjectId>) -> RwSignal<Preview> {
    let Some(project) = project else {
        return RwSignal::new(Preview::Ready(None));
    };
    let Ok(stop) = AbortController::new() else {
        return RwSignal::new(Preview::Blocked(
            "The browser couldn’t check access.".into(),
        ));
    };
    let signal = stop.signal();
    let stop = StoredValue::new_local(stop);
    on_cleanup(move || stop.with_value(AbortController::abort));
    let state = RwSignal::new(Preview::Checking);
    spawn_local(async move {
        let request = practice(project, String::new());
        let plan = RunPlan {
            project_id: request.project_id,
            about: request.about,
            may_change: request.may_change,
            with: Some(request.with),
        };
        let reply = live::post::<RunPreview>("/api/run/preview", &plan, Some(&signal)).await;
        if !signal.aborted() {
            state.try_set(match reply {
                Ok(preview) => match preview.hurdles.into_iter().next() {
                    Some(hurdle) => Preview::Blocked(hurdle.says),
                    None => Preview::Ready(preview.blind_spot),
                },
                Err(error) => Preview::Blocked(error.message),
            });
        }
    });
    state
}

#[component]
pub(super) fn Prepare(
    crew: Crew,
    thing: Thing,
    project: Option<Key>,
    task: String,
) -> impl IntoView {
    let world = crew.world;
    let projects = Memo::new(move |_| {
        world.places.with(|all| {
            all.iter()
                .filter(|p| !p.desk && (world.sample || p.project.get().is_some()))
                .map(|p| (p.key, p.called()))
                .collect::<Vec<_>>()
        })
    });
    let target = Memo::new(move |_| {
        let key = project?;
        projects.with(|all| all.iter().find(|(id, _)| *id == key).cloned())
    });
    let only = move || projects.with(Vec::len) == 1 && target.with(Option::is_some);
    let task = RwSignal::new(task);
    let pending = RwSignal::new(false);
    let check = preview(
        project
            .filter(|_| !world.sample)
            .and_then(|key| world.place(key)?.project.get_untracked()),
    );
    let ready = move || check.with(|value| matches!(value, Preview::Ready(_)));
    let missing = move || !ready() || target.get().is_none() || task.with(|s| s.trim().is_empty());
    let choose = move |event| {
        let selected = event_target_value(&event).parse().ok();
        if selected != project && !pending.get_untracked() {
            let words = task.get_untracked();
            world.close(thing);
            open(crew, selected.and_then(|key| world.place(key)), words);
        }
    };
    let press = move || {
        if pending.get_untracked() || !untrack(ready) {
            return;
        }
        let Some((key, name)) = target.get_untracked() else {
            world.trouble("Choose a project first.");
            return;
        };
        let Some(place) = world.place(key) else {
            world.trouble("That project isn’t here any more.");
            return;
        };
        let project_id = if crew.sample.is_some() {
            ProjectId(place.id.get_value().0)
        } else if let Some(id) = place.project.get_untracked() {
            id
        } else {
            world.trouble("That project isn’t shared any more.");
            return;
        };
        let task = task.get_untracked().trim().to_owned();
        if task.is_empty() || task.chars().count() > 8000 {
            world.trouble("Say in 1 to 8000 characters what to do.");
            return;
        }
        let request = practice(project_id, task);
        pending.set(true);
        spawn_local(async move {
            let run = if let Some(sample) = crew.sample {
                sample.start(crew, name, request)
            } else {
                match live::post::<Run>("/api/run/start", &request, None).await {
                    Ok(run)
                        if run.by == RunAgent::Practice
                            && run.project_id == Some(request.project_id) =>
                    {
                        run
                    }
                    Ok(_) => {
                        pending.try_set(false);
                        world.trouble("The service didn’t confirm this practice run. Check the agents before starting another.");
                        return;
                    }
                    Err(error) => {
                        pending.try_set(false);
                        world.trouble(error.message);
                        return;
                    }
                }
            };
            let text = format!("Started a practice agent in {}.", run.project);
            let id = run.run_id.clone();
            crew.runs.update(|runs| {
                if !runs.iter().any(|r| r.run_id == run.run_id) {
                    runs.insert(0, run);
                }
            });
            // If they have already left, completion mustn't move them again.
            if world.thing(thing.key).is_some() {
                world.close(thing);
            }
            crew.started
                .set(Some((id, world.at.get_untracked(), text.clone())));
            world.say(text, None);
        });
    };
    let key = move |event: KeyboardEvent| {
        if question::trusted(&event) && keys::pressed("Enter", &event) {
            event.prevent_default();
            if !event.repeat() {
                press();
            }
        }
    };
    view! {
        <section class="w-agents-follow" aria-label="Before the agent starts">
            <div class="w-agents-roll w-agents-stack">
                <p class="w-agents-project">
                    "In "
                    <Show when=only fallback=move || view! {
                        <select class="link" aria-label="Project" disabled=pending on:change=choose>
                            <option value="">"Choose a project"</option>
                            {move || projects.get().into_iter().map(|(key, name)| view! {
                                <option value=key selected=project == Some(key)>{name}</option>
                            }).collect_view()}
                        </select>
                    }>
                        <strong><bdi>{move || target.get().map(|(_, name)| name)}</bdi></strong>
                    </Show>
                </p>
                <label class="w-agents-field">
                    "What should the agent do?"
                    <input class="field" type="text" data-first data-field="task" aria-label="What should the agent do?"
                        autocomplete="off" maxlength="8000" readonly=pending prop:value=task
                        on:input=move |e| task.set(event_target_value(&e)) on:keydown=key />
                </label>
                <p>{move || match target.get() {
                    Some((_, name)) => reach(&name, true),
                    None if projects.with(Vec::is_empty) => "Share a project first.".into(),
                    None => "Choose the project the agent may read.".into(),
                }}</p>
                <p>"It follows a script instead of doing your task. It asks one question and can add practice files. Nothing in your project changes until you review it and put it in."</p>
                {move || check.with(|value| match value {
                    Preview::Checking => view! { <p role="status" class="w-agents-quiet">"Checking project access…"</p> }.into_any(),
                    Preview::Ready(Some(note)) => view! { <p role="status" class="w-agents-quiet">{note.clone()}</p> }.into_any(),
                    Preview::Ready(None) => ().into_any(),
                    Preview::Blocked(why) => view! { <p role="alert">{why.clone()}</p> }.into_any(),
                })}
            </div>
            <footer class="w-agents-actions">
                <button class="primary" disabled=move || pending.get() || missing() on:keydown=key
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { press(); }>
                    <Keys of="Enter" attr:class="w-agents-enter" attr:aria-hidden="true" />
                    {move || if pending.get() { "Starting…" } else { "Start practice agent" }}
                </button>
                <button class="secondary w-agents-back" on:click=move |_| world.close(thing)>
                    {move || if pending.get() { "Back to your line" } else { "Cancel" }}
                </button>
            </footer>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_keeps_case_and_paths_without_taking_over_unrelated_asks() {
        let words = Words::new("Start a practice agent to Check docs/Deck.md");
        assert_eq!(task(&words), Some("Check docs/Deck.md"));
        assert_eq!(
            task(&Words::new("agent: Rename Étoile")),
            Some("Rename Étoile")
        );
        assert_eq!(task(&Words::new("agent.rs")), None);
        assert_eq!(task(&Words::new("How many agents are working?")), None);
        assert_eq!(task(&Words::new("Have an agent do something")), Some(""));
    }
}
