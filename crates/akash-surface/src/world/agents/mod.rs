//! Keep one open thing through the trip with F8. The frame remembers the original
//! caret and view; the agent area remembers the answers still being written.

mod lines;
mod question;
mod sample;

use std::collections::{HashMap, HashSet};

use akash_proto::{
    Deed, Need, NeedFrom, Offer, QuestionId, QuestionState, Run, RunAgent, RunAnswer, RunId,
    RunQuestion, RunReply,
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
    sample: Option<sample::Moment>,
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
                sample: sample::moment(world),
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
        if self.sample.is_some() {
            format!("{name} · Practice · Sample data")
        } else {
            name
        }
    }

    fn show(self, asked: Asked) {
        let Some(run) = self
            .runs
            .with_untracked(|runs| runs.iter().find(|run| run.run_id == asked.run).cloned())
        else {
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
        if let Some(moment) = self.sample {
            moment.opened(self, &run);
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
                .find(|r| r.run_id == answer.run_id && r.state == akash_proto::RunState::NeedsYou)
                .and_then(|r| r.question.as_ref())
                .is_some_and(|q| question::valid(q, &answer))
        });
        if !valid {
            self.world
                .trouble("That answer no longer fits the question.");
        } else if self.sample.is_some() {
            sample::answer(self, answer);
        } else {
            self.request(answer.run_id.clone(), async move {
                live::post("/api/run/answer", &answer, None).await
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
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Question => Size { w: 906.0, h: 590.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        let crew = Crew::of(world);
        match self {
            Self::Question => view! { <Question crew thing /> }.into_any(),
        }
    }
}

pub fn things_in(_world: World, _place: Place) -> Vec<New> {
    Vec::new()
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    let crew = Crew::of(world);
    match deed {
        Deed::AnswerRun {
            run,
            question,
            choice,
        } => crew.answer(RunAnswer {
            run_id: run,
            question_id: question,
            answer: RunReply::Choice { choice },
        }),
        Deed::ReviewRun { run } => {
            let asked = crew
                .runs
                .with_untracked(|runs| runs.iter().find(|r| r.run_id == run).and_then(Asked::of));
            if let Some(asked) = asked {
                crew.show(asked);
            } else {
                world.trouble("That question isn’t here any more.");
            }
        }
        Deed::StopRun { run } if crew.sample.is_some() => sample::stop(crew, &run),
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
                    .find(|p| run.project_id.is_some() && p.project.get() == run.project_id)
                    .or_else(|| places.iter().find(|p| p.desk))?;
                let name = crew.label(run);
                let need = Need {
                    id: format!("question:{}:{}", run.run_id.0, q.first.0),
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

pub const KEYS: &[(&str, &str)] = &[];

/// Whether this area took the key.
pub fn press(_world: World, _key: &Pressed) -> bool {
    false
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(_world: World, _words: &Words) -> Vec<Offer> {
    Vec::new()
}

#[component]
pub fn Rail() -> impl IntoView {
    let world = World::expect();
    let crew = Crew::of(world);
    if let Some(moment) = crew.sample {
        Effect::new(move |_| {
            if world.ready.get() {
                moment.begin(crew);
            }
        });
    }
    view! {
        <Show when=move || !crew.runs.with(Vec::is_empty)>
            <button class="w-agents-link" on:click=move |_| { next(world, true); }>
                "Practice agent"
            </button>
        </Show>
    }
}
