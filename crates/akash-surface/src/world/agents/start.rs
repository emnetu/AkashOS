//! An offer can only prepare. The request is made from the confirmation itself.

use akash_proto::{Deed, Offer, ProjectId, Run, RunAgent, RunStart, RunWith};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{Body, Crew, Key, New, Thing, Words, areas, follow::reach, question};
use crate::live;

const START: &str = "Start a practice agent";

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
    words.fit(START).then_some("")
}

pub(super) fn offer(crew: Crew, words: &Words) -> Option<Offer> {
    if crew.world.sample && crew.sample.is_none() {
        return None;
    }
    let task = task(words)?;
    let project = crew.world.here().and_then(|p| p.project.get());
    Some(Offer {
        label: START.into(),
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
    let project = match project {
        Some(id) => {
            let Some(place) = world.place_of(&id) else {
                world.trouble("That project isn’t shared any more.");
                return;
            };
            Some(place.key)
        }
        None => world.here().filter(|p| !p.desk).map(|p| p.key),
    };
    world.open(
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
        None,
    );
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
                .map(|p| (p.key, p.name.get()))
                .collect::<Vec<_>>()
        })
    });
    let first = match projects.get_untracked().as_slice() {
        [(only, _)] if project.is_none() => Some(*only),
        _ => project,
    };
    let selected = RwSignal::new(first);
    let target = Memo::new(move |_| {
        let key = selected.get()?;
        projects.with(|all| all.iter().find(|(id, _)| *id == key).cloned())
    });
    let only = move || projects.with(Vec::len) == 1 && target.with(Option::is_some);
    let task = RwSignal::new(task);
    let pending = RwSignal::new(false);
    let missing = move || target.get().is_none() || task.with(|s| s.trim().is_empty());
    let press = move || {
        if pending.get_untracked() {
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
        let request = RunStart {
            project_id,
            task,
            about: None,
            may_change: Default::default(),
            with: RunWith::Practice { script: Vec::new() },
        };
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
            let project = run.project.clone();
            crew.runs.update(|runs| {
                if !runs.iter().any(|r| r.run_id == run.run_id) {
                    runs.insert(0, run);
                }
            });
            // If they have already left, completion mustn't move them again.
            if world.thing(thing.key).is_some() {
                world.close(thing);
            }
            world.say(format!("Started a practice agent in {project}."), None);
        });
    };
    let key = move |event: KeyboardEvent| {
        if question::plain(&event) && !event.shift_key() && event.key() == "Enter" {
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
                        <select class="link" aria-label="Project" disabled=pending
                            on:change=move |event| selected.set(event_target_value(&event).parse().ok())>
                            <option value="">"Choose a project"</option>
                            {move || projects.get().into_iter().map(|(key, name)| view! {
                                <option value=key selected=move || selected.get() == Some(key)>{name}</option>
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
            </div>
            <footer class="w-agents-actions">
                <button class="primary" disabled=move || pending.get() || missing()
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { press(); }>
                    <kbd aria-hidden="true">"Enter"</kbd>
                    {move || if pending.get() { "Starting…" } else { "Start practice agent" }}
                </button>
                <button class="secondary w-agents-back" on:click=move |_| world.close(thing)>
                    <kbd aria-hidden="true">"Esc"</kbd>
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
    }
}
