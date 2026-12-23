//! A question about a project. Somebody reads the project for it and may change nothing.
//! Their answer stands where it was asked. Whoever has left by then hears of it in the flag.

use akash_proto::{
    Deed, MayChange, Need, NeedFrom, Notice, NoticeReason, ProjectId, ProviderId, ProviderState,
    Run, RunAgent, RunId, RunRef, RunResume, RunStart, RunState, RunWith, ViewSpec, reply_id,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Asks, Body, State,
    question::{self, Question},
};
use crate::{
    canvas::cards::format::{capital, typeset},
    live::{self, Refused},
    world::{
        agents::reader,
        areas,
        deeds::Said,
        state::{Key, New, Thing, World},
    },
};

#[derive(Clone)]
pub struct Asked {
    project: ProjectId,
    question: String,
    /// Who answered what stood there when this was asked. They know what they read for it.
    before: Option<RunId>,
}

/// Asks, and opens the place where the answer will stand.
pub fn ask(world: World, project: ProjectId, question: String) {
    let Some(place) = world.place_of(&project) else {
        return world.trouble("That project isn't here any more.");
    };
    let at = world.at.get_untracked().thing;
    let at = at
        .and_then(|key| world.thing(key))
        .filter(|thing| thing.place == Some(place.key));
    let before = at.and_then(|thing| match thing.body.get_value() {
        areas::Body::Answer(body) => body.answered_by(world, &project),
        _ => None,
    });
    Question {
        id: question::next(world),
        title: capital(&typeset(&question)),
        asks: Asks::Reader(Asked {
            project,
            question,
            before,
        }),
        about: at.map(|thing| thing.key),
        place: Some(place),
    }
    .put(world);
}

/// Goes to the answer of somebody who read a project, or to where it will stand.
pub fn follow(world: World, run: &Run) {
    let place = run.project_id.as_ref();
    let place = place
        .and_then(|project| world.place_of(project))
        .or_else(|| world.desk());
    let open = world.loose.with_untracked(|loose| {
        let is_it = |thing: &&Thing| match thing.body.get_value() {
            areas::Body::Answer(body) => body.is_of(run),
            _ => false,
        };
        loose.iter().rev().find(is_it).copied()
    });
    let new = match open {
        Some(thing) => New {
            id: thing.id.get_value(),
            title: thing.title.get_untracked(),
            line: String::new(),
            body: thing.body.get_value(),
        },
        None => New {
            id: question::next(world),
            title: capital(&typeset(&run.task)),
            line: String::new(),
            body: areas::Body::Answer(world.lasting(|| Body::read_by(world, run))),
        },
    };
    match place {
        Some(place) => world.open_in(place, new, None),
        None => world.open(new, None),
    };
}

/// The model that reads: the chosen one, or else the first that is connected.
pub fn model(world: World) -> Option<ProviderId> {
    let chosen = world.shell.settings.with(|settings| settings.provider);
    world.shell.providers.with(|all| {
        let connected = all
            .iter()
            .filter(|one| matches!(one.state, ProviderState::Connected { .. }));
        let mut connected = connected.map(|one| one.id);
        let first = connected.clone().next();
        connected.find(|id| Some(*id) == chosen).or(first)
    })
}

pub fn begin(body: Body, world: World, asked: Asked, arrived: impl FnOnce() + 'static) {
    let Some(provider) = untrack(|| model(world)) else {
        let place = world.place_of(&asked.project);
        let name = place.map(|place| place.name.get_untracked());
        body.state.set(State::Nothing(Notice {
            reason: NoticeReason::ProviderUnreachable,
            title: format!(
                "Only a model can read {} for this.",
                name.as_deref().unwrap_or("the project")
            ),
            detail: "None is connected. What it reads goes to its provider.".into(),
            can_compose_locally: false,
        }));
        return arrived();
    };
    body.state.set(State::Reading(None));
    spawn_local(async move {
        let run = asked.send(world, provider).await;
        if let Ok(run) = &run {
            reader::heard(world, run);
        }
        let waits = body
            .state
            .with_untracked(|it| matches!(it, State::Reading(None)));
        match run {
            Ok(run) if waits => body.state.set(State::Reading(Some(run.run_id))),
            Ok(run) => left(world, &run.run_id),
            Err(refused) if waits => body.state.set(State::Nothing(refusal(refused.message))),
            Err(refused) => world.trouble(refused.message),
        }
        arrived();
    });
}

impl Asked {
    /// What somebody is asked already.
    pub fn of(run: &Run) -> Self {
        let project = run.project_id.clone();
        Self {
            project: project.unwrap_or(ProjectId(String::new())),
            question: run.task.clone(),
            before: None,
        }
    }

    /// Whoever answered before goes on from there. If they can't, somebody new begins.
    async fn send(&self, world: World, provider: ProviderId) -> Result<Run, Refused> {
        let before = self.before.as_ref();
        let before = before.and_then(|id| untrack(|| reader::one(world, id)));
        let same = |run: &Run| match &run.by {
            RunAgent::Model { provider: by, .. } => *by == provider,
            RunAgent::Practice => true,
        };
        if let Some(run) = before.filter(same) {
            let again = RunResume {
                run_id: run.run_id,
                words: Some(self.question.clone()),
                may_change: None,
            };
            if let Ok(run) = live::post("/api/run/resume", &again, None).await {
                return Ok(run);
            }
        }
        let start = RunStart {
            project_id: self.project.clone(),
            task: self.question.clone(),
            about: None,
            may_change: MayChange::Nothing,
            with: RunWith::Model { provider },
        };
        live::post("/api/run/start", &start, None).await
    }
}

/// What they answered.
pub async fn answer(run_id: RunId) -> Result<ViewSpec, String> {
    let view: ViewSpec = live::post("/api/run/reply", &RunRef { run_id }, None)
        .await
        .map_err(|refused| refused.message)?;
    match akash_cards::check_view(&view) {
        Ok(()) => Ok(view),
        Err(_) => Err("This answer can't be shown. Nothing in the project was changed.".into()),
    }
}

/// Why there is no answer, in one sentence.
pub fn refusal(title: String) -> Notice {
    Notice {
        reason: NoticeReason::Internal,
        title,
        detail: String::new(),
        can_compose_locally: false,
    }
}

/// Somebody went back before there was an answer. It's still read for.
pub fn left(world: World, id: &RunId) {
    let run = untrack(|| reader::one(world, id));
    let at_work = |run: &Run| matches!(run.state, RunState::Working | RunState::NeedsYou);
    if run.as_ref().is_some_and(at_work) {
        world.said.set(Some(Said {
            text: "The reading goes on. Its answer will wait at the top.".into(),
            more: vec![("Stop".into(), Deed::StopRun { run: id.clone() })],
            ..Said::default()
        }));
    }
}

/// Who gave this answer, if it was somebody who read for it.
pub fn author(view: &ViewSpec) -> Option<RunId> {
    let evidence = view.evidence.as_ref()?;
    let first = evidence.reply.first()?;
    let record = evidence.records.iter().find(|record| record.id == *first)?;
    match record.opens.as_ref()? {
        Deed::ReviewRun { run } => Some(run.clone()),
        _ => None,
    }
}

/// Whether this is what they answered last, and not to a question before that.
pub fn is_last(view: &ViewSpec, run: &Run) -> bool {
    run.state == RunState::Ready && view.id == reply_id(&run.run_id, run.last.seq)
}

/// An answer in front of somebody, or one they wait for there, needs no flag.
pub fn needs(world: World, all: &mut Vec<(Need, Key)>) {
    world.answers.attended.with(|attended| {
        all.retain(|(need, _)| match &need.from {
            NeedFrom::Run { run } if need.id.ends_with(":answer") => {
                !attended.iter().any(|(_, at)| at == run)
            }
            _ => true,
        });
    });
}
