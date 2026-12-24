//! An offer can only prepare. The request is made from the confirmation itself.

mod preview;

use akash_proto::{
    Deed, MayChange, Offer, ProjectId, ProviderId, Run, RunAbout, RunAgent, RunPlan, RunStart,
    RunState, RunWith,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{Body, Crew, Key, New, Place, Thing, Words, World, areas, follow, question};
use crate::{
    live,
    world::{
        keys::{self, Keys},
        system::connect::connected,
        work::diff::source_text,
    },
};

const START: &str = "Start a practice agent";
const WAY: &str = "Have an agent do something";
const NO_START: &str = "You can’t start an agent in the sample day.";

fn refused(world: World) -> bool {
    if world.sample_day.get_untracked().is_some() {
        world.trouble(NO_START);
        return true;
    }
    false
}

#[component]
pub fn StartWay(place: Place) -> impl IntoView {
    let world = World::expect();
    view! {
        <Show when=move || world.sample_day.get().is_none()>
            <button class="link" aria-keyshortcuts=keys::spoken("Ctrl Shift Enter")
                title="Choose an agent and see what it may do before it starts"
                on:mousedown=|event| event.prevent_default()
                on:keydown=|event| if super::held_enter(&event) { event.prevent_default(); }
                on:click=move |event| if event.is_trusted() && event.detail() < 2 {
                    begin(world, Some(place));
                }>
                {WAY} " " <Keys of="Ctrl Shift Enter" attr:aria-hidden="true" />
            </button>
        </Show>
    }
}

pub(super) fn begin(world: World, place: Option<Place>) {
    if refused(world) {
        return;
    }
    world.run(Deed::PrepareRun {
        project: place.and_then(|p| p.project.get_untracked()),
        task: String::new(),
        practice: false,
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
fn task(words: &Words) -> Option<(&str, bool)> {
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
            return Some((
                rest.strip_prefix("to ").unwrap_or(rest),
                opening.contains("practice"),
            ));
        }
    }
    if words.fit(WAY) {
        Some(("", false))
    } else {
        words.fit(START).then_some(("", true))
    }
}

pub(super) fn offer(crew: Crew, words: &Words) -> Option<Offer> {
    if crew.world.sample_day.get().is_some() || (crew.world.sample && crew.sample.is_none()) {
        return None;
    }
    let (task, practice) = task(words)?;
    let project = crew.world.here().and_then(|p| p.project.get());
    let start = if practice || crew.world.sample {
        START
    } else {
        WAY
    };
    Some(Offer {
        label: if task.is_empty() {
            start.into()
        } else if practice || crew.world.sample {
            format!("{START} to {task}")
        } else {
            format!("Have an agent {task}")
        },
        effect: "See who will read the copy and what they may change before starting.".into(),
        way_back: true,
        deed: Deed::PrepareRun {
            project,
            task: task.into(),
            practice,
        },
    })
}

fn copilot_model(world: World) -> Option<String> {
    connected(world, ProviderId::Copilot).filter(|_| ProviderId::Copilot.works_on_projects())
}

const STAND_IN: &str = "Local test stand-in (no model)";

pub(super) fn stand_in(agent: &RunAgent) -> bool {
    matches!(agent, RunAgent::Model { provider: ProviderId::Copilot, model } if model == STAND_IN)
}

pub(super) fn prepare(crew: Crew, project: Option<ProjectId>, task: String, practice: bool) {
    let world = crew.world;
    if refused(world) {
        return;
    }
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
    let about = match place.filter(|_| !world.sample) {
        Some(place) => match areas::selected(world, place) {
            Ok(about) => about,
            Err(why) => return world.trouble(why),
        },
        None => None,
    };
    let copilot = !practice && untrack(|| copilot_model(world)).is_some();
    let form = Form {
        project: place.map(|place| place.key),
        task: RwSignal::new(task),
        copilot: RwSignal::new(copilot),
        about: StoredValue::new(about),
        include: RwSignal::new(true),
        only: RwSignal::new(false),
        paths: RwSignal::new(String::new()),
        pending: RwSignal::new(false),
    };
    form.open(crew, place);
}

/// Keep the person's choices, even if they visit Connections or change projects.
#[derive(Clone, Copy)]
pub struct Form {
    project: Option<Key>,
    task: RwSignal<String>,
    copilot: RwSignal<bool>,
    about: StoredValue<Option<RunAbout>>,
    include: RwSignal<bool>,
    only: RwSignal<bool>,
    paths: RwSignal<String>,
    pending: RwSignal<bool>,
}

impl Form {
    fn open(self, crew: Crew, place: Option<Place>) {
        let world = crew.world;
        let title = place.map_or_else(
            || "New agent".into(),
            |p| format!("New agent in {}", untrack(|| p.called())),
        );
        crew.open(
            place,
            New {
                id: format!("agents/prepare/{}", world.key()),
                title,
                line: if world.sample {
                    "Sample data".into()
                } else {
                    String::new()
                },
                body: areas::Body::Agents(Body::Prepare(self)),
            },
        );
    }

    fn plan(self, project_id: ProjectId) -> RunPlan {
        let with = if self.copilot.get() {
            RunWith::Model {
                provider: ProviderId::Copilot,
            }
        } else {
            RunWith::Practice { script: Vec::new() }
        };
        let may_change = if self.only.get() {
            let paths = self.paths.with(|text| {
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect()
            });
            MayChange::Only { paths }
        } else {
            MayChange::Everything
        };
        RunPlan {
            project_id,
            with: Some(with),
            may_change,
            others: 0,
            about: if self.include.get() {
                self.about.get_value()
            } else {
                None
            },
        }
    }
}

fn confirmed(with: &RunWith, by: &RunAgent) -> bool {
    match (with, by) {
        (RunWith::Practice { .. }, RunAgent::Practice) => true,
        (
            RunWith::Model { provider },
            RunAgent::Model {
                provider: actual, ..
            },
        ) => provider == actual,
        _ => false,
    }
}

#[component]
pub(super) fn Prepare(crew: Crew, thing: Thing, form: Form) -> impl IntoView {
    // A refresh can replace the project while its preview or confirmation is open.
    // Dispose the preview with the form so its reply cannot authorize a later start.
    let world = crew.world;
    view! {
        <Show when=move || world.sample_day.get().is_none() fallback=move || view! {
            <p role="status">{NO_START}</p>
            <button class="secondary" on:click=move |_| world.close(thing)>"Back"</button>
        }>
            <Confirmation crew thing form />
        </Show>
    }
}

#[component]
fn Confirmation(crew: Crew, thing: Thing, form: Form) -> impl IntoView {
    let world = crew.world;
    let Form {
        project,
        task,
        pending,
        copilot,
        only,
        paths,
        ..
    } = form;
    let projects = Memo::new(move |_| {
        world.places.with(|all| {
            all.iter()
                .filter(|p| !p.desk)
                .filter_map(|p| {
                    let id = if world.sample {
                        ProjectId(p.id.get_value().0)
                    } else {
                        p.project.get()?
                    };
                    Some((p.key, p.called(), id))
                })
                .collect::<Vec<_>>()
        })
    });
    let target = Memo::new(move |_| {
        let key = project?;
        projects.with(|all| all.iter().find(|(id, ..)| *id == key).cloned())
    });
    let single = move || projects.with(Vec::len) == 1 && target.with(Option::is_some);
    let model = Memo::new(move |_| copilot_model(world));
    let test = move || model.with(|name| name.as_deref() == Some(STAND_IN));
    let plan = Memo::new(move |_| {
        if copilot.get() && model.with(Option::is_none) {
            return None;
        }
        let (_, _, id) = target.get()?;
        Some(form.plan(id))
    });
    let (ready, reconnect, details) = preview::check(plan, world);
    let missing = move || !ready.get() || task.with(|s| s.trim().is_empty());
    let choose = move |event| {
        if refused(world) {
            return;
        }
        let selected = event_target_value(&event).parse().ok();
        if selected != project && !pending.get_untracked() {
            form.about.set_value(None);
            world.close(thing);
            Form {
                project: selected,
                ..form
            }
            .open(crew, selected.and_then(|key| world.place(key)));
        }
    };
    let press = move || {
        if refused(world) || pending.get_untracked() || !ready.get_untracked() {
            return;
        }
        let Some((_, name, _)) = target.get_untracked() else {
            world.trouble("Choose a project first.");
            return;
        };
        let Some(RunPlan {
            project_id,
            about,
            may_change,
            others,
            with: Some(with),
        }) = plan.get_untracked()
        else {
            world.trouble("Choose a project and an available agent first.");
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
            about,
            may_change,
            others,
            with,
        };
        pending.set(true);
        spawn_local(async move {
            if refused(world) {
                pending.try_set(false);
                return;
            }
            let run = if let Some(sample) = crew.sample {
                sample.start(crew, name, request)
            } else {
                match live::post::<Run>("/api/run/start", &request, None).await {
                    Ok(run)
                        if confirmed(&request.with, &run.by)
                            && run.project_id.as_ref() == Some(&request.project_id) =>
                    {
                        run
                    }
                    Ok(_) => {
                        pending.try_set(false);
                        world.trouble("The service didn’t confirm the agent and project you chose. Check the agents before starting another.");
                        return;
                    }
                    Err(error) => {
                        pending.try_set(false);
                        world.trouble(error.message);
                        return;
                    }
                }
            };
            let text = match run.by {
                RunAgent::Practice => format!("Started a practice agent in {}.", run.project),
                RunAgent::Sample => format!("Started {} in {}.", run.name, run.project),
                RunAgent::Model { .. } if stand_in(&run.by) => {
                    format!("Started a local test in {}.", run.project)
                }
                RunAgent::Model { .. } => format!("Started Copilot in {}.", run.project),
            };
            super::reader::heard(world, &run);
            // If they have already left, completion mustn't move them again.
            let here = world.at.get_untracked().thing == Some(thing.key);
            if world.thing(thing.key).is_some() {
                world.close(thing);
            }
            if here && let Some(place) = crew.project(&run) {
                follow::started(crew, place, &run);
            }
            crew.started
                .set(Some((run.run_id, world.at.get_untracked(), text.clone())));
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
    let task_id = format!("agent-task-{}", thing.key);
    view! {
        <section class="w-agents-follow w-agents-prepare" aria-label="Before the agent starts">
            <div class="w-agents-roll w-agents-stack">
                <div class="w-agents-field">
                    <div class="w-agents-project">
                        <label for=task_id.clone()>"Task"</label>
                        <Show when=move || !single()>
                            <select class="link" aria-label="Project" disabled=pending on:change=choose>
                                <option value="">"Choose a project"</option>
                                {move || projects.get().into_iter().map(|(key, name, _)| view! {
                                    <option value=key selected=project == Some(key)>{name}</option>
                                }).collect_view()}
                            </select>
                        </Show>
                    </div>
                    <input id=task_id class="field" type="text" data-first data-field="task"
                        aria-label="What should the agent do?" autocomplete="off" maxlength="8000" readonly=pending prop:value=task
                        on:input=move |e| task.set(event_target_value(&e)) on:keydown=key />
                </div>
                {selection(form)}
                <Show when=move || !world.sample>
                    <div class="line w-agents-options">
                        <div class="line w-agents-options" role="radiogroup" aria-label="Agent" on:keydown=key>
                            <Show when=move || model.with(Option::is_some) || copilot.get()>
                                <label>
                                    <input type="radio" name=format!("agent-{}", thing.key) prop:checked=copilot
                                        disabled=move || pending.get() || model.with(Option::is_none)
                                        on:change=move |_| copilot.set(true) />
                                    {move || if test() { STAND_IN } else { "Copilot" }}
                                </label>
                            </Show>
                            <label>
                                <input type="radio" name=format!("agent-{}", thing.key) prop:checked=move || !copilot.get()
                                    disabled=pending on:change=move |_| copilot.set(false) />
                                "Practice agent"
                            </label>
                        </div>
                        <Show when=move || copilot.get() && !test()>
                            <small>{move || model.get()}</small>
                        </Show>
                        <Show when=move || model.with(Option::is_none) || (copilot.get() && reconnect.get())>
                            <button class="link word" disabled=pending on:click=move |_| world.run(Deed::Connect { provider: ProviderId::Copilot })>
                                "Connect Copilot"
                            </button>
                        </Show>
                    </div>
                    {move || answers_only(world).map(|note| view! { <small>{note}</small> })}
                </Show>
                <p>{move || match target.with(Option::is_some) {
                    true if copilot.get() && test() => "Nothing goes to GitHub.",
                    true if copilot.get() => "Your task and what it reads in the copy go to GitHub Copilot.",
                    true => "Runs a script, not your task. No model.",
                    false if projects.with(Vec::is_empty) => "Share a project first.",
                    false => "Choose the project the agent may read.",
                }}</p>
                <Show when=move || !world.sample fallback=|| view! {
                    <p>"It asks one question and can add practice files to the copy."</p>
                }>
                    <div class="line w-agents-options" role="radiogroup" aria-label="May change" on:keydown=key>
                        "May change"
                        <label>
                            <input type="radio" name=format!("scope-{}", thing.key) prop:checked=move || !only.get()
                                disabled=pending on:change=move |_| only.set(false) />
                            "Everything in the copy"
                        </label>
                        <label>
                            <input type="radio" name=format!("scope-{}", thing.key) prop:checked=only
                                disabled=pending on:change=move |_| only.set(true) />
                            "Only named files"
                        </label>
                    </div>
                    <Show when=move || only.get()>
                        <label class="w-agents-field">
                            "One path per line. End folders with / to include everything inside."
                            <textarea class="field" rows="2" data-field="paths" aria-label="Files the agent may change"
                                readonly=pending spellcheck="false" prop:value=paths
                                on:input=move |e| paths.set(event_target_value(&e)) />
                        </label>
                    </Show>
                </Show>
                <p>"May read text throughout the copy. No commands. You decide what goes in."</p>
                {details}
            </div>
            <footer class="w-agents-actions">
                <button class="primary" disabled=move || pending.get() || missing() on:keydown=key
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { press(); }>
                    <Keys of="Enter" attr:class="w-agents-enter" attr:aria-hidden="true" />
                    {move || match (pending.get(), copilot.get(), test()) {
                        (true, ..) => "Starting…",
                        (_, false, _) => "Start practice agent",
                        (_, true, true) => "Start local test",
                        _ => "Start Copilot",
                    }}
                </button>
                <button class="secondary w-agents-back" on:click=move |_| world.close(thing)>
                    {move || if pending.get() { "Back to your line" } else { "Cancel" }}
                </button>
            </footer>
        </section>
    }
}

fn answers_only(world: World) -> Option<&'static str> {
    let claude = connected(world, ProviderId::Claude).is_some();
    let gpt = connected(world, ProviderId::Gpt).is_some();
    match (claude, gpt) {
        (true, true) => Some("Claude and GPT can answer questions but can’t be agents yet."),
        (true, false) => Some("Claude can answer questions but can’t be an agent yet."),
        (false, true) => Some("GPT can answer questions but can’t be an agent yet."),
        _ => None,
    }
}

fn selection(form: Form) -> Option<impl IntoView> {
    let about = form.about.get_value()?;
    let first = about.line;
    let lines = match about.lines.len() {
        0 => None,
        1 => Some(format!("line {first}")),
        n => Some(format!("lines {first} to {}", first as usize + n - 1)),
    };
    let label = lines
        .as_ref()
        .map(|lines| format!("Include {lines} of {} with the task", about.path));
    let whole_file = lines.is_none();
    Some(view! {
        <div>
            <label class="w-agents-reason">
                <input type="checkbox" aria-label=label disabled=form.pending prop:checked=form.include
                    on:change=move |e| form.include.set(event_target_checked(&e)) />
                "Include " <bdi>{about.path}</bdi> {lines.map(|lines| format!(", {lines}"))}
            </label>
            <pre class="w-agents-selection" hidden=move || !form.include.get() || whole_file tabindex="0">
                <code dir="ltr">{source_text(&about.lines.join("\n"))}</code>
            </pre>
        </div>
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_keeps_case_and_paths_without_taking_over_unrelated_asks() {
        let words = Words::new("Start a practice agent to Check docs/Deck.md");
        assert_eq!(task(&words), Some(("Check docs/Deck.md", true)));
        assert_eq!(
            task(&Words::new("agent: Rename Étoile")),
            Some(("Rename Étoile", false))
        );
        assert_eq!(task(&Words::new("agent.rs")), None);
        assert_eq!(task(&Words::new("How many agents are working?")), None);
        assert_eq!(
            task(&Words::new("Have an agent do something")),
            Some(("", false))
        );
    }

    #[test]
    fn a_start_confirms_only_the_agent_chosen() {
        let request = RunWith::Model {
            provider: ProviderId::Copilot,
        };
        let practice = RunWith::Practice { script: vec![] };
        let model = |provider| RunAgent::Model {
            provider,
            model: "Local test stand-in".into(),
        };
        assert!(confirmed(&request, &model(ProviderId::Copilot)));
        assert!(confirmed(&practice, &RunAgent::Practice));
        assert!(!confirmed(&request, &model(ProviderId::Gpt)));
        assert!(!confirmed(&request, &RunAgent::Practice));
        assert!(!confirmed(&practice, &model(ProviderId::Copilot)));
        assert!(!stand_in(&model(ProviderId::Copilot)));
        let local = |provider| RunAgent::Model {
            provider,
            model: STAND_IN.into(),
        };
        assert!(stand_in(&local(ProviderId::Copilot)));
        assert!(!stand_in(&local(ProviderId::Gpt)));
    }
}
