//! A question about a project. Somebody reads the project for it and may change nothing.
//! Their answer stands where it was asked. Whoever has left by then hears of it in the flag.

use akash_proto::{
    Deed, MayChange, Need, NeedFrom, Notice, NoticeReason, ProjectId, ProviderId, Run, RunAgent,
    RunId, RunRef, RunResume, RunStart, RunState, RunWith, ViewSpec, reply_id,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Asks, Body, Out, State,
    question::{self, Question},
    whom,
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

pub(super) const NO_FILES: &str = "The sample day has no project files.";

/// The day can change while an offer is on screen. A project action must never
/// fall through to an ordinary question or a different project.
pub(super) fn unavailable(world: World) -> bool {
    if world.sample_day.get_untracked().is_none() {
        return false;
    }
    world.asking.no_match(NO_FILES.into());
    true
}

pub(super) fn no_files() -> Notice {
    Notice {
        reason: NoticeReason::NothingFound,
        title: NO_FILES.into(),
        detail: String::new(),
        can_compose_locally: false,
        next: None,
    }
}

#[derive(Clone)]
pub struct Asked {
    project: ProjectId,
    pub question: String,
    /// Who answered what stood there when this was asked. They know what they read for it.
    before: Option<RunId>,
    /// Who may read for it, although no model was chosen.
    pub allowed: Option<ProviderId>,
}

/// Asks, and opens the place where the answer will stand.
pub fn ask(world: World, project: ProjectId, question: String) {
    if unavailable(world) {
        return;
    }
    let Some(place) = world.place_of(&project) else {
        return world.trouble("That project isn't here any more.");
    };
    let at = world.at.get_untracked().thing;
    let at = at
        .and_then(|key| world.thing(key))
        .filter(|thing| thing.place == Some(place.key));
    let asked = at.and_then(|thing| match thing.body.get_value() {
        areas::Body::Answer(body) => Some(body),
        _ => None,
    });
    let before = asked.and_then(|body| body.answered_by(world, &project));
    // Whoever may read for a question may also read for the next one to them.
    let allowed = asked.filter(|_| before.is_some()).and_then(Body::allowed);
    Question {
        id: question::next(world),
        title: capital(&typeset(&question)),
        asks: Asks::Reader(Asked {
            project,
            question,
            before,
            allowed,
        }),
        about: at.map(|thing| thing.key),
        place: Some(place),
    }
    .put(world);
}

/// Goes to the answer of somebody who read a project, or to where it will stand.
pub fn follow(world: World, run: &Run) {
    if unavailable(world) {
        return;
    }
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

pub fn begin(body: Body, world: World, asked: Asked, arrived: impl FnOnce() + 'static) {
    if world.sample_day.get_untracked().is_some() {
        body.state.set(State::Nothing(no_files()));
        return arrived();
    }
    let Some(provider) = untrack(|| whom::reads(world, asked.allowed)) else {
        let place = world.place_of(&asked.project);
        let name = place.map(|place| place.name.get_untracked());
        body.state.set(State::Nothing(Notice {
            reason: NoticeReason::ProviderUnreachable,
            title: format!(
                "Only a model can read {} for this.",
                name.as_deref().unwrap_or("the project")
            ),
            detail: untrack(|| whom::why(world)),
            can_compose_locally: false,
            next: None,
        }));
        return arrived();
    };
    body.state.set(State::Reading(None));
    body.out.set_value(Some(Out::new(world)));
    spawn_local(async move {
        let run = asked.send(world, provider).await;
        let waits = body
            .state
            .with_untracked(|it| matches!(it, State::Reading(None)));
        if world.sample_day.get_untracked().is_some() {
            if waits {
                body.state.set(State::Nothing(no_files()));
            }
            body.out.set_value(None);
            return arrived();
        }
        if let Ok(run) = &run {
            reader::heard(world, run);
        }
        match run {
            Ok(run) if waits => body.state.set(State::Reading(Some(run.run_id))),
            Ok(run) => left(world, &run.run_id),
            Err(refused) if waits => body.state.set(State::Nothing(refusal(refused.message))),
            Err(refused) => world.trouble(refused.message),
        }
        arrived();
        // From here on the run itself says whether they are at work.
        if waits {
            body.out.set_value(None);
        }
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
            allowed: None,
        }
    }

    /// Whoever answered before goes on from there. If they can't, somebody new begins.
    async fn send(&self, world: World, provider: ProviderId) -> Result<Run, Refused> {
        if world.sample_day.get_untracked().is_some() {
            return Err(NO_FILES.into());
        }
        let before = self.before.as_ref();
        let before = before.and_then(|id| untrack(|| reader::one(world, id)));
        let same = |run: &Run| match &run.by {
            RunAgent::Model { provider: by, .. } => *by == provider,
            RunAgent::Practice | RunAgent::Sample => true,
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
            // A refresh during the resume must not start another reader.
            if world.sample_day.get_untracked().is_some() {
                return Err(NO_FILES.into());
            }
        }
        let start = RunStart {
            project_id: self.project.clone(),
            task: self.question.clone(),
            about: None,
            may_change: MayChange::Nothing,
            others: 0,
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
        next: None,
    }
}

/// Somebody went back before there was an answer. It's still read for.
pub fn left(world: World, id: &RunId) {
    if world.sample_day.get_untracked().is_some() {
        return;
    }
    let of = id.clone();
    let state = move || reader::one(world, &of).map(|run| run.state);
    let was = untrack(&state);
    let text = match was {
        Some(RunState::Working) => "The reading goes on. Its answer will wait at the top.",
        Some(RunState::NeedsYou) => "Its question waits at the top.",
        _ => return,
    };
    let said = Said {
        text: text.into(),
        more: vec![("Stop".into(), Deed::StopRun { run: id.clone() })],
        ..Said::default()
    };
    world.said.set(Some(said.clone()));
    // None of that is true for longer than this lasts.
    world.lasting(|| {
        Effect::new(move |over: Option<bool>| {
            let over = over == Some(true) || world.sample_day.get().is_some() || state() != was;
            if over && world.said.with_untracked(|now| now.as_ref() == Some(&said)) {
                world.said.set(None);
            }
            over
        })
    });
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
