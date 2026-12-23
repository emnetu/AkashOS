//! Keep one open thing through the trip with F8. The frame remembers the original
//! caret and view; the agent area remembers the answers still being written.

mod follow;
mod lines;
mod question;
mod sample;
mod start;

use std::collections::{HashMap, HashSet};

use akash_proto::{
    Deed, Need, NeedFrom, Offer, QuestionId, QuestionState, Run, RunAgent, RunAnswer, RunId,
    RunQuestion, RunRef, RunReply, RunResume, RunState,
};
use akash_space::Size;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    areas::{self, Pressed, Words},
    focus,
    state::{Key, New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use crate::{canvas::cards::format::Clock, live};
use follow::Following;
use question::{Draft, Question};

const ATTENTION: &str = "agents/question";

/// The first id survives a second look. Only the current id can be sent.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Asked {
    run: RunId,
    first: QuestionId,
}

impl Asked {
    fn of(run: &Run) -> Option<Self> {
        Some(Self {
            run: run.run_id.clone(),
            first: run.question.as_ref()?.first.clone(),
        })
    }

    fn find<'a>(&self, runs: &'a [Run]) -> Option<&'a RunQuestion> {
        runs.iter()
            .find(|run| run.run_id == self.run)?
            .question
            .as_ref()
            .filter(|q| q.first == self.first)
    }
}

#[derive(Clone, Copy)]
struct Crew {
    world: World,
    sample: Option<sample::Sample>,
    runs: RwSignal<Vec<Run>>,
    pending: RwSignal<HashSet<RunId>>,
    current: RwSignal<Option<Asked>>,
    drafts: StoredValue<HashMap<Asked, (QuestionId, Draft)>>,
}

impl Crew {
    fn of(world: World) -> Self {
        world.lasting(|| {
            if let Some(crew) = use_context::<Self>() {
                return crew;
            }
            let crew = Self {
                world,
                sample: sample::Sample::of(world),
                runs: RwSignal::new(Vec::new()),
                pending: RwSignal::new(HashSet::new()),
                current: RwSignal::new(None),
                drafts: StoredValue::new(HashMap::new()),
            };
            provide_context(crew);
            crew
        })
    }

    fn clock(self) -> Clock {
        if self.sample.is_some() {
            return sample::CLOCK;
        }
        Clock {
            now_ms: self.world.shell.now_ms.get_untracked(),
            offset_min: self.world.shell.offset_min,
        }
    }

    fn name(self, run: &Run) -> String {
        if self.sample.is_some() {
            return sample::name(run).into();
        }
        match &run.by {
            RunAgent::Practice => "Practice agent".into(),
            RunAgent::Model { model, .. } => model.clone(),
        }
    }

    fn label(self, run: &Run) -> String {
        let name = self.name(run);
        if self.sample.is_some() && name == "Practice agent" {
            format!("{name} · Sample data")
        } else if self.sample.is_some() {
            format!("{name} · Practice · Sample data")
        } else {
            name
        }
    }

    fn in_place(self, run: &Run, place: Place) -> bool {
        if self.world.sample {
            run.project == place.name.get_untracked()
        } else {
            run.project_id.is_some() && run.project_id == place.project.get_untracked()
        }
    }

    fn find(self, id: &RunId) -> Option<Run> {
        self.runs
            .with_untracked(|runs| runs.iter().find(|r| r.run_id == *id).cloned())
    }

    fn follow(self, id: &RunId) {
        if let Some(run) = self.find(id) {
            let new = follow::card(self, &run);
            let place = self
                .world
                .places
                .with_untracked(|all| all.iter().find(|p| self.in_place(&run, **p)).copied());
            if let Some(place) = place {
                self.world.draw_place(place);
                let existing = place.things.with_untracked(|things| {
                    things
                        .iter()
                        .find(|t| t.id.with_value(|own| *own == new.id))
                        .copied()
                });
                if let Some(thing) = existing {
                    self.world
                        .trail
                        .interrupt(self.world, focus::Why::Opened(thing.key));
                    self.world.approach(thing);
                    return;
                }
            }
            self.world.open(new, None);
        } else {
            self.world.trouble("That agent isn’t here any more.");
        }
    }

    fn show(self, asked: Asked) {
        let Some(run) = self.find(&asked.run) else {
            self.world.trouble("That agent isn’t here any more.");
            return;
        };
        let changed = self.current.with_untracked(|q| q.as_ref() != Some(&asked));
        self.current.set(Some(asked));
        let name = self.label(&run);
        let new = New {
            id: ATTENTION.into(),
            title: name.clone(),
            line: run.project.clone(),
            body: areas::Body::Agents(Body::Question),
        };
        let thing = self.world.open(new, None);
        if changed {
            thing.title.set(name);
            thing.line.set(run.project.clone());
            thing.last.set_value(None);
            self.refocus(thing);
        }
        if let Some(sample) = self.sample {
            sample.opened(self, &run);
        }
    }

    fn refocus(self, thing: Thing) {
        leptos::task::spawn_local(async move {
            leptos::task::tick().await;
            if self.world.at.get_untracked().thing == Some(thing.key)
                && !self.world.asking.is_open()
            {
                thing.last.set_value(None);
                focus::into(self.world, thing);
            }
        });
    }

    fn answer(self, answer: RunAnswer) {
        let valid = self.runs.with_untracked(|runs| {
            runs.iter()
                .find(|r| r.run_id == answer.run_id && r.state == RunState::NeedsYou)
                .and_then(|r| r.question.as_ref())
                .is_some_and(|q| question::valid(q, &answer))
        });
        if !valid {
            self.world
                .trouble("That answer no longer fits the question.");
        } else if let Some(sample) = self.sample {
            sample.answer(self, answer);
        } else {
            self.request(answer.run_id.clone(), async move {
                live::post("/api/run/answer", &answer, None).await
            });
        }
    }

    fn stop(self, id: RunId) {
        if let Some(sample) = self.sample {
            sample.stop(self, &id);
        } else {
            self.request(id.clone(), async move {
                live::post("/api/run/stop", &RunRef { run_id: id }, None).await
            });
        }
    }

    fn resume(self, id: RunId, words: Option<String>) {
        if let Some(sample) = self.sample {
            sample.resume(self, &id);
        } else {
            self.request(id.clone(), async move {
                live::post("/api/run/resume", &RunResume { run_id: id, words }, None).await
            });
        }
    }

    fn request(self, id: RunId, send: impl Future<Output = Result<Run, live::Refused>> + 'static) {
        if self.pending.with_untracked(|busy| busy.contains(&id)) {
            self.world.say("Still waiting for the agent.", None);
            return;
        }
        self.pending.update(|busy| {
            busy.insert(id.clone());
        });
        spawn_local(async move {
            match send.await {
                Ok(run) if run.run_id == id => self.runs.update(|runs| {
                    // The shared stream may already have brought the next step.
                    if let Some(old) = runs.iter_mut().find(|old| old.run_id == id)
                        && old.steps <= run.steps
                    {
                        *old = run;
                    }
                }),
                Ok(_) => self.world.trouble("That reply was for a different agent."),
                Err(error) => self.world.trouble(error.message),
            }
            self.pending.update(|busy| {
                busy.remove(&id);
            });
        });
    }
}

#[derive(Clone)]
pub enum Body {
    Question,
    Following(RunId),
    Prepare { project: Option<Key>, task: String },
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Question => Size { w: 906.0, h: 590.0 },
            Self::Following(_) => Size { w: 516.0, h: 394.0 },
            Self::Prepare { .. } => Size { w: 534.0, h: 438.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        let crew = Crew::of(world);
        match self {
            Self::Question => view! { <Question crew thing /> }.into_any(),
            Self::Following(id) => view! { <Following crew thing id /> }.into_any(),
            Self::Prepare { project, task } => {
                view! { <start::Prepare crew thing project task /> }.into_any()
            }
        }
    }
}

pub fn things_in(world: World, place: Place) -> Vec<New> {
    let crew = Crew::of(world);
    crew.runs.with_untracked(|runs| {
        runs.iter()
            .filter(|run| crew.in_place(run, place))
            .map(|run| follow::card(crew, run))
            .collect()
    })
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    let crew = Crew::of(world);
    match deed {
        Deed::PrepareRun { project, task } => start::prepare(crew, project, task),
        Deed::AnswerRun {
            run,
            question,
            choice,
        } => crew.answer(RunAnswer {
            run_id: run,
            question_id: question,
            answer: RunReply::Choice { choice },
        }),
        Deed::ReviewRun { run } => crew.follow(&run),
        Deed::StopRun { run } => crew.stop(run),
        other => return Some(other),
    }
    None
}

pub fn wants(_world: World, _request: &mut StreamRequest) {}

pub fn hears(_world: World, _event: &StreamEvent) {}

pub fn needs(world: World) -> Vec<(Need, Key)> {
    let crew = Crew::of(world);
    let places = world.places.get();
    crew.runs.with(|runs| {
        runs.iter()
            .filter_map(|run| {
                let q = run
                    .question
                    .as_ref()
                    .filter(|q| q.state == QuestionState::Open)?;
                let place = places
                    .iter()
                    .find(|p| crew.in_place(run, **p))
                    .or_else(|| places.iter().find(|p| p.desk))?;
                let name = crew.label(run);
                let need = Need {
                    id: format!("run:{}:{}", run.run_id.0, q.first.0),
                    asks: format!("1 needs you, in {}", run.project),
                    since_ms: q.asked_ms,
                    by_ms: None,
                    holds_up: vec![name],
                    from: NeedFrom::Run {
                        run: run.run_id.clone(),
                    },
                    offers: Vec::new(),
                };
                Some((need, place.key))
            })
            .collect()
    })
}

pub fn open_need(world: World, need: &Need) -> bool {
    let NeedFrom::Run { run } = &need.from else {
        return false;
    };
    let crew = Crew::of(world);
    if let Some(asked) = crew.find(run).as_ref().and_then(Asked::of) {
        crew.show(asked);
        return true;
    }
    false
}

pub fn next(world: World, backwards: bool) -> bool {
    let crew = Crew::of(world);
    let mut open = crew.runs.with_untracked(|runs| {
        runs.iter()
            .filter_map(|run| {
                let q = run.question.as_ref()?;
                (q.state == QuestionState::Open || backwards)
                    .then_some((q.asked_ms, Asked::of(run)?))
            })
            .collect::<Vec<_>>()
    });
    if open.is_empty() {
        return false;
    }
    open.sort_by_key(|(time, _)| *time);
    if backwards {
        open.reverse();
    }
    let here = world
        .at
        .get_untracked()
        .thing
        .and_then(|key| world.thing(key));
    let at = here
        .filter(|t| t.id.with_value(|id| id == ATTENTION))
        .and_then(|_| crew.current.get_untracked())
        .and_then(|asked| open.iter().position(|(_, other)| *other == asked))
        .map_or(0, |i| (i + 1) % open.len());
    crew.show(open.swap_remove(at).1);
    true
}

pub const KEYS: &[(&str, &str)] = &[("F9", "Stop an agent or let it go on")];

pub fn press(world: World, key: &Pressed) -> bool {
    let event = key.event;
    if event.key() != "F9" || event.shift_key() || !question::plain(event) {
        return false;
    }
    let crew = Crew::of(world);
    let Some(id) = key.thing.and_then(|thing| {
        thing.body.with_value(|body| match body {
            areas::Body::Agents(Body::Following(id)) => Some(id.clone()),
            areas::Body::Agents(Body::Question) => crew.current.get_untracked().map(|q| q.run),
            _ => None,
        })
    }) else {
        return false;
    };
    if event.repeat() {
        return true;
    }
    match crew.find(&id).map(|run| run.state) {
        Some(RunState::Working | RunState::NeedsYou) => world.run(Deed::StopRun { run: id }),
        Some(RunState::Stopped | RunState::Failed) => crew.resume(id, None),
        _ => return false,
    }
    true
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    start::offer(Crew::of(world), words).into_iter().collect()
}

#[component]
pub fn Rail() -> impl IntoView {
    let world = World::expect();
    let crew = Crew::of(world);
    if let Some(sample) = crew.sample {
        Effect::new(move |_| {
            if world.ready.get() {
                sample.begin(crew);
            }
        });
    }
    follow::furnish(crew);
    let label = Memo::new(move |_| {
        crew.runs.with(|runs| match runs.as_slice() {
            [] => String::new(),
            [run] if run.by == RunAgent::Practice => "Practice agent".into(),
            [run] => crew.label(run),
            all => format!("{} agents", all.len()),
        })
    });
    let show = move |_| {
        if let Some(id) = crew
            .runs
            .with_untracked(|runs| runs.first().map(|r| r.run_id.clone()))
        {
            crew.follow(&id);
        }
    };
    view! {
        <Show when=move || !crew.runs.with(Vec::is_empty)>
            <button class="w-agents-link" on:click=show>{label}</button>
        </Show>
    }
}
