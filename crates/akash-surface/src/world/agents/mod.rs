//! Keep one open thing through the trip with F8. The frame remembers the original
//! caret and view; the agent area remembers the answers still being written.

mod attention;
mod follow;
mod lines;
mod messages;
mod pictures;
mod question;
pub mod reader;
mod record;
mod review;
mod sample;
mod sample_answer;
mod start;
mod together;
mod tree;

use std::collections::{HashMap, HashSet};

use akash_proto::{
    AskedBy, Deed, Need, NeedFrom, Offer, QuestionId, QuestionState, Run, RunAgent, RunAnswer,
    RunAnswerUndo, RunCursor, RunId, RunQuestion, RunRef, RunReply, RunResume, RunState,
    RunUpdates, in_short,
};
use akash_space::Size;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{
    answers,
    areas::{self, Pressed, Words},
    focus,
    keys::{self, Keys},
    state::{At, Key, New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use crate::{canvas::cards::format::Clock, live};
use follow::Following;
pub use follow::ProjectLine;
pub(crate) use messages::Interrupted;
pub use messages::{Messages, address_key as address, take_back};
use question::{Draft, Question};
pub use record::open_agent;
pub(crate) use sample_answer::NextAnswer;
pub use start::StartWay;
use together::Group;
pub use tree::open_tree;

const ATTENTION: &str = "agents/decision";

// The project can extend beyond a narrow window. The two pictures have to fit together.
fn panel_width(world: World) -> f64 {
    let room = world.room.get_untracked();
    world
        .widest()
        .min(room.size().w)
        .min(room.sky.w - 2.0 * super::layout::GAP)
        .max(super::layout::ASIDE + 1.0)
}

fn fit_panel(world: World, thing: Thing) {
    Effect::watch(
        move || world.room.with(|room| room.sky.w),
        move |_, _, _| world.becomes(thing, panel_width(world)),
        false,
    );
}

#[derive(Clone, PartialEq, Eq)]
enum Decision {
    Question(Group),
    Review(RunId),
    Agent(RunId),
}

fn held_enter(event: &KeyboardEvent) -> bool {
    event.repeat() && event.key() == "Enter"
}

fn model(agent: &RunAgent) -> Option<impl IntoView + use<>> {
    let RunAgent::Model { model, .. } = agent else {
        return None;
    };
    let label = if start::stand_in(agent) {
        ""
    } else {
        "Model: "
    };
    Some(view! { <small class="w-agents-quiet">{label} <bdi>{model.clone()}</bdi></small> })
}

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
    cursor: StoredValue<u64>,
    restored: RwSignal<u64>,
    answer_undo: RwSignal<Option<RunAnswerUndo>>,
    runs: RwSignal<Vec<Run>>,
    is_known: RwSignal<bool>,
    mail: messages::Mail,
    pending: RwSignal<HashSet<RunId>>,
    started: RwSignal<Option<(RunId, At, String)>>,
    current: RwSignal<Option<Decision>>,
    drafts: StoredValue<HashMap<Asked, (QuestionId, Draft)>>,
    send_back: StoredValue<HashMap<RunId, String>>,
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
                cursor: StoredValue::new(0),
                restored: RwSignal::new(0),
                answer_undo: RwSignal::new(None),
                runs: RwSignal::new(Vec::new()),
                is_known: RwSignal::new(world.sample),
                mail: messages::Mail::new(),
                pending: RwSignal::new(HashSet::new()),
                started: RwSignal::new(None),
                current: RwSignal::new(None),
                drafts: StoredValue::new(HashMap::new()),
                send_back: StoredValue::new(HashMap::new()),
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
        match run.by {
            RunAgent::Practice => format!("Practice run {}", run.name),
            RunAgent::Model { .. } | RunAgent::Sample => run.name.clone(),
        }
    }

    fn label(self, run: &Run) -> String {
        let name = self.name(run);
        if run.by == RunAgent::Sample {
            format!("{name} · Sample day")
        } else if self.sample.is_some() && name == "Practice agent" {
            format!("{name} · Sample data")
        } else if self.sample.is_some() {
            format!("{name} · Practice · Sample data")
        } else {
            name
        }
    }

    fn task(self, run: &Run) -> impl IntoView + use<> {
        let who = run
            .under
            .as_ref()
            .and_then(|id| self.find(id))
            .map(|parent| format!("{}: ", parent.name));
        view! { <p>{who}<bdi>{task_words(run, &run.task)}</bdi></p> }
    }

    fn in_place(self, run: &Run, place: Place) -> bool {
        if self.world.sample {
            run.project == place.name.get_untracked()
        } else {
            run.project_id.is_some() && run.project_id == place.project.get_untracked()
        }
    }

    fn project(self, run: &Run) -> Option<Place> {
        self.world
            .places
            .with_untracked(|all| all.iter().find(|p| self.in_place(run, **p)).copied())
    }

    fn open(self, project: Option<Place>, new: New) -> Thing {
        let world = self.world;
        let Some(place) = project.or_else(|| world.desk()) else {
            return world.open(new, None);
        };
        // There is one question sheet, even when F8 crosses projects.
        let elsewhere = world.loose.with_untracked(|all| {
            all.iter()
                .find(|t| t.place != Some(place.key) && t.id.with_value(|id| *id == new.id))
                .copied()
        });
        if let Some(there) = elsewhere {
            world.close(there);
        }
        let at = world.at.get_untracked();
        let about = at.thing.filter(|_| at.place == Some(place.key));
        world.open_in(place, new, about)
    }

    fn find(self, id: &RunId) -> Option<Run> {
        self.runs
            .with_untracked(|runs| runs.iter().find(|r| r.run_id == *id).cloned())
    }

    fn agents(self) {
        if self
            .runs
            .with_untracked(|runs| runs.iter().any(tree::belongs))
        {
            return tree::open(self, None);
        }
        let only = self
            .runs
            .with_untracked(|runs| match reader::without_read(runs).as_slice() {
                [run] => Some(run.run_id.clone()),
                _ => None,
            });
        if let Some(id) = only {
            self.follow(&id);
        } else {
            self.world.open(
                New {
                    id: "agents/all".into(),
                    title: if self.world.sample {
                        "Agents · Sample data"
                    } else {
                        "Agents"
                    }
                    .into(),
                    line: String::new(),
                    body: areas::Body::Agents(Body::All),
                },
                None,
            );
        }
    }

    fn shift_f9(self, event: &KeyboardEvent) -> bool {
        if !keys::pressed("Shift F9", event) || !question::trusted(event) {
            return false;
        }
        if !event.repeat() {
            self.agents();
        }
        true
    }

    fn follow(self, id: &RunId) {
        if let Some(run) = self.find(id) {
            if tree::belongs(&run)
                || self
                    .runs
                    .with_untracked(|all| all.iter().any(|r| r.under.as_ref() == Some(id)))
            {
                return open_agent(self.world, id.clone(), None);
            }
            if reader::only_reads(&run) {
                return answers::follow(self.world, &run);
            }
            let new = follow::card(self, &run);
            let place = self.project(&run);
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
            self.open(place, new);
        } else {
            self.world.trouble("That agent isn’t here any more.");
        }
    }

    fn show(self, asked: Asked) {
        let group = self
            .runs
            .with_untracked(|runs| Group::for_question(runs, asked));
        let Some(run) = self.find(&group.lead.run) else {
            self.world.trouble("That agent isn’t here any more.");
            return;
        };
        let name = if group.count() == 1 {
            self.label(&run)
        } else {
            let practice = if group.members().all(|member| {
                self.find(&member.run)
                    .is_some_and(|r| r.by == RunAgent::Practice)
            }) {
                " practice"
            } else {
                ""
            };
            let sample = if self.sample.is_some() {
                " · Sample data"
            } else {
                ""
            };
            format!("{}{practice} agents{sample}", group.count())
        };
        self.decide(&run, name, Decision::Question(group));
        if let Some(sample) = self.sample {
            sample.opened(self, &run);
        }
    }

    fn decide(self, run: &Run, name: String, decision: Decision) {
        let world = self.world;
        let place = self.project(run).or_else(|| world.desk());
        // A sheet can change decisions in place, but its frame belongs to one project.
        let sheet = reader::sheet(world).filter(|thing| thing.place == place.map(|p| p.key));
        if let Some(thing) = sheet
            && self
                .current
                .with_untracked(|open| open.as_ref() == Some(&decision))
        {
            focus::into(world, thing);
            return;
        }
        let wide = world.widest();
        let width = match &decision {
            // Leave the editor beside the review when a clear column can hold it.
            Decision::Review(_) => wide.clamp(super::layout::READING, 1320.0),
            Decision::Agent(_) => panel_width(world),
            Decision::Question(_) => wide.max(1100.0),
        };
        let body = areas::Body::Agents(Body::Decision { width });
        self.current.set(Some(decision));
        let thing = if let Some(thing) = sheet {
            // The receipt borrows this sheet, then restores this decision's width.
            thing.body.set_value(body);
            thing
        } else {
            self.open(
                place,
                New {
                    id: ATTENTION.into(),
                    title: name.clone(),
                    line: run.project.clone(),
                    body,
                },
            )
        };
        thing.title.set(name);
        thing.line.set(run.project.clone());
        world.becomes(thing, width);
        thing.last.set_value(None);
        self.refocus(thing);
    }

    fn back(self, thing: Thing) {
        if !self.world.flag.back_to_draft(self.world) {
            self.world.close(thing);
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
        } else if self.world.sample_day.get_untracked().is_some() {
            sample_answer::answer(self, answer);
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

    fn toggle(self, id: RunId) -> bool {
        let Some(run) = self.find(&id) else {
            return false;
        };
        match run.state {
            RunState::Working | RunState::NeedsYou => self.world.run(Deed::StopRun { run: id }),
            RunState::Stopped | RunState::Failed if !follow::closed(&run) => self.resume(id, None),
            _ => return false,
        }
        true
    }

    fn toggle_question(self) {
        let Some(Decision::Question(group)) = self.current.get_untracked() else {
            return;
        };
        let Some(lead) = self.find(&group.lead.run) else {
            return;
        };
        if lead.state != RunState::Stopped
            && !lead
                .question
                .as_ref()
                .is_some_and(|q| q.state == QuestionState::Open)
        {
            return;
        }
        for member in group.members() {
            if let Some(run) = self.find(&member.run)
                && Asked::of(&run).as_ref() == Some(member)
                && run.state == lead.state
            {
                self.toggle(member.run.clone());
            }
        }
    }

    fn resume(self, id: RunId, words: Option<String>) {
        if let Some(sample) = self.sample {
            sample.resume(self, &id);
        } else {
            self.request(id.clone(), async move {
                let request = RunResume {
                    run_id: id,
                    words,
                    may_change: None,
                };
                live::post("/api/run/resume", &request, None).await
            });
        }
    }

    fn begin(self, id: &RunId) -> bool {
        if self.pending.with_untracked(|busy| busy.contains(id)) {
            self.world.say("Still waiting for the agent.", None);
            return false;
        }
        self.pending.update(|busy| {
            busy.insert(id.clone());
        });
        true
    }

    fn received(self, id: &RunId, run: &Run) -> Result<(), String> {
        if run.run_id != *id {
            return Err("That reply was for a different agent.".into());
        }
        self.runs.update(|runs| {
            // The shared stream may already have brought the next step.
            if let Some(old) = runs.iter_mut().find(|old| old.run_id == *id)
                && old.steps < run.steps
            {
                old.clone_from(run);
            }
        });
        Ok(())
    }

    fn end(self, id: &RunId) {
        self.pending.update(|busy| {
            busy.remove(id);
        });
    }

    fn request(self, id: RunId, send: impl Future<Output = Result<Run, live::Refused>> + 'static) {
        if !self.begin(&id) {
            return;
        }
        let revision = self.restored.get_untracked();
        spawn_local(async move {
            let reply = send.await;
            self.end(&id);
            if self.restored.get_untracked() != revision {
                return;
            }
            if let Err(message) = reply
                .map_err(|e| e.message)
                .and_then(|run| self.received(&id, &run))
            {
                self.world.trouble(message);
            }
        });
    }

    fn update(self, updates: &RunUpdates) {
        let after = self.cursor.get_value();
        let day = self.world.sample_day.get_untracked().is_some();
        // A full restore can arrive by POST before the old stream has drained.
        if day && self.restored.get_untracked() != 0 && updates.cursor <= after {
            return;
        }
        self.cursor.set_value(updates.cursor);
        if updates.cursor < after {
            self.drafts.update_value(HashMap::clear);
            self.send_back.update_value(HashMap::clear);
        }
        if updates.cursor < after || updates.present.is_some() || !updates.runs.is_empty() {
            let restore =
                day && after != 0 && updates.cursor > after && sample_answer::full_day(updates);
            if restore || updates.cursor < after {
                self.restored.update(|revision| *revision += 1);
            }
            self.mail.hear(updates, after);
            self.runs.update(|runs| receive(runs, after, updates));
        }
        self.is_known
            .maybe_update(|known| !std::mem::replace(known, true));
    }
}

fn task_words(run: &Run, task: &str) -> String {
    if run.under.is_some() {
        format!("“{task}”")
    } else {
        task.to_owned()
    }
}

#[derive(Clone)]
pub enum Body {
    Decision {
        width: f64,
    },
    Tree {
        width: f64,
        place: Option<Place>,
    },
    Record {
        width: f64,
        id: RunId,
        step: Option<u32>,
    },
    All,
    Following(RunId),
    Prepare(start::Form),
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Decision { width } | Self::Tree { width, .. } | Self::Record { width, .. } => {
                Size { w: width, h: 0.0 }
            }
            Self::All => Size { w: 966.0, h: 622.0 },
            Self::Following(_) => Size { w: 516.0, h: 394.0 },
            Self::Prepare(_) => Size { w: 534.0, h: 468.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        let crew = Crew::of(world);
        match self {
            Self::Decision { .. } => (move || {
                crew.current.get().map(|decision| match decision {
                    Decision::Question(group) => view! { <Question crew thing group /> }.into_any(),
                    Decision::Review(id) => view! { <review::Review crew thing id /> }.into_any(),
                    Decision::Agent(id) => {
                        view! { <record::Record crew thing id step=None /> }.into_any()
                    }
                })
            })
            .into_any(),
            Self::Tree { place, .. } => view! { <tree::Tree crew thing place /> }.into_any(),
            Self::Record { id, step, .. } => {
                view! { <record::Record crew thing id step /> }.into_any()
            }
            Self::All => view! { <follow::All crew thing /> }.into_any(),
            Self::Following(id) => view! { <Following crew thing id /> }.into_any(),
            Self::Prepare(form) => view! { <start::Prepare crew thing form /> }.into_any(),
        }
    }
}

pub fn things_in(world: World, place: Place) -> Vec<New> {
    let crew = Crew::of(world);
    crew.runs.with_untracked(|runs| {
        runs.iter()
            .filter(|run| {
                !tree::belongs(run) && !reader::only_reads(run) && crew.in_place(run, place)
            })
            .map(|run| follow::card(crew, run))
            .collect()
    })
}

/// Every run the window knows of.
pub fn runs(world: World) -> ReadSignal<Vec<Run>> {
    Crew::of(world).runs.read_only()
}

pub fn are_known(world: World) -> ReadSignal<bool> {
    Crew::of(world).is_known.read_only()
}

/// The other addressed field (a public reply) must leave its draft out of sight.
pub fn is_writing(world: World) -> bool {
    Crew::of(world).mail.is_writing()
}

/// Call after a confirmed change outside History, such as saving a project file.
/// `how` tells the person where that change can be taken back.
pub fn undo_elsewhere(world: World, how: impl Into<String>) {
    spawn_local(undo_elsewhere_first(world, how.into()));
}

/// Register immediately, but let an automatic follow-up save wait until we know
/// which History entries came before this action.
pub fn undo_elsewhere_first(world: World, how: impl Into<String>) -> impl Future<Output = ()> {
    elsewhere(world, how.into(), None)
}

/// While this change's own Undo is on the shared line, Ctrl Z runs it.
/// Once the line is gone, say how to take the change back instead.
pub fn undo_on_the_line(world: World, by: Deed, how: impl Into<String>) {
    spawn_local(elsewhere(world, how.into(), Some(by)));
}

fn elsewhere(world: World, how: String, by: Option<Deed>) -> impl Future<Output = ()> {
    // An older line would still promise Ctrl Z for the change before this one.
    if world
        .said
        .with_untracked(|line| line.as_ref().is_some_and(|s| s.undo.is_some()))
    {
        world.said.set(None);
    }
    Crew::of(world).mail.elsewhere(world.key(), how, by)
}

/// Name the next Undo only after the line is ready to be shown.
pub(crate) fn next_undo(world: World, history: Option<&akash_proto::PastChange>) -> NextAnswer {
    match sample_answer::next_answer(world, history) {
        NextAnswer::History
            if history.is_some_and(|next| !Crew::of(world).mail.history_is_next(next.seq)) =>
        {
            NextAnswer::Expired
        }
        next => next,
    }
}

pub fn say_to(world: World, run: RunId, pull: u64) -> ReadSignal<Option<akash_proto::RunSaid>> {
    messages::say_to(world, run, pull)
}

pub fn receipt(world: World, run: &RunId, pull: u64) -> Option<String> {
    messages::receipt_for(world, run, pull)
}

#[component]
pub fn Attention(
    place: Place,
    #[prop(optional)] beside: Option<Signal<Vec<u64>>>,
) -> impl IntoView {
    view! { <attention::Attention place beside=beside /> }
}

#[cfg(test)]
pub fn example() -> Run {
    sample::kite()
}

pub fn picture_choices(world: World, place: Place) -> Vec<(RunId, u32, akash_proto::Made)> {
    pictures::picture_choices(world, place)
}

pub fn picture_key(world: World, event: &KeyboardEvent) -> bool {
    pictures::picture_key(world, event)
}

#[component]
pub fn PictureAnswer(run: RunId, choice: u32, made: akash_proto::MadeId) -> impl IntoView {
    view! { <pictures::PictureAnswer run choice made /> }
}

/// One outcome, even when an earlier run changed after the newest one finished.
pub fn last(world: World, place: Place) -> Option<String> {
    let crew = Crew::of(world);
    place.project.track();
    place.name.track();
    crew.runs.with(|runs| {
        let here = runs.iter().filter(|run| crew.in_place(run, place));
        let run = follow::latest(here)?;
        let when = crew.clock().stamp(run.last.at_ms.max(run.since_ms));
        Some(format!(
            "{} · {} · {when}",
            crew.label(run),
            follow::status(run)
        ))
    })
}

/// Whether an agent is done and nothing of it waits for anybody.
pub fn rests(world: World, body: &Body) -> bool {
    let Body::Following(id) = body else {
        return false;
    };
    Crew::of(world).runs.with_untracked(|runs| {
        runs.iter()
            .find(|run| run.run_id == *id)
            .is_some_and(follow::settled)
    })
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    let crew = Crew::of(world);
    match deed {
        Deed::PrepareRun {
            project,
            task,
            practice,
        } => start::prepare(crew, project, task, practice),
        Deed::AnswerRun {
            run,
            question,
            choice,
            also,
        } => {
            let all = std::iter::once(AskedBy { run, question }).chain(also);
            all.for_each(|asked| {
                crew.answer(RunAnswer {
                    run_id: asked.run,
                    question_id: asked.question,
                    answer: RunReply::Choice { choice },
                })
            });
        }
        Deed::UndoSampleAnswer { run, question } => sample_answer::undo(crew, run, question),
        Deed::ReviewRun { run } => review::open(crew, &run),
        Deed::StopRun { run } => crew.stop(run),
        Deed::SayToRuns { to, text } => messages::tell(crew, to, text),
        other => return Some(other),
    }
    None
}

pub fn wants(world: World, request: &mut StreamRequest) {
    if !world.sample {
        request.runs = Some(RunCursor {
            after: Crew::of(world).cursor.get_value(),
        });
    }
}

pub fn hears(world: World, event: &StreamEvent) {
    if !world.sample
        && let StreamEvent::Runs(updates) = event
    {
        Crew::of(world).update(updates);
    }
}

fn receive(runs: &mut Vec<Run>, after: u64, updates: &RunUpdates) {
    if updates.cursor < after || (updates.cursor > after && sample_answer::full_day(updates)) {
        // A new store or a restored sample day can have fewer steps than before.
        runs.clear();
    }
    for run in &updates.runs {
        match runs.iter_mut().find(|r| r.run_id == run.run_id) {
            None => runs.push(run.clone()),
            // A posted answer can arrive ahead of a step already on the stream.
            // Words in progress and read receipts can change within one step.
            Some(old) if old.steps <= run.steps => old.clone_from(run),
            Some(_) => {}
        }
    }
    if let Some(present) = &updates.present {
        runs.retain(|r| present.contains(&r.run_id));
    }
    runs.sort_by(|a, b| (b.started_ms, &b.run_id.0).cmp(&(a.started_ms, &a.run_id.0)));
}

fn question_id(run: &RunId, q: &RunQuestion) -> String {
    format!("run:{}:{}", run.0, q.first.0)
}

pub(crate) fn stuck(need: &Need) -> bool {
    matches!(&need.from, NeedFrom::Run { run } if need.id == format!("run:{}:stuck", run.0))
}

pub(crate) fn action_label(world: World, need: &Need) -> Option<String> {
    if let NeedFrom::PullRequest { number, .. } = &need.from {
        return Some(format!("Look at {number}"));
    }
    let NeedFrom::Run { run } = &need.from else {
        return None;
    };
    if need
        .offers
        .iter()
        .any(|offer| matches!(&offer.deed, Deed::ReviewRun { run: id } if id == run))
        && let Some(run) = Crew::of(world).find(run)
    {
        return Some(format!("Review {}", run.name));
    }
    super::flag::run_action(need).map(str::to_owned)
}

fn question_line(task: &str, names: &[String], q: &RunQuestion) -> String {
    let (last, others) = names.split_last().expect("a question has an agent");
    let who = if others.is_empty() {
        format!("“{}”: {last} asks", in_short(task))
    } else {
        format!("{} and {last} ask the same:", others.join(", "))
    };
    format!("{who} “{}”", q.sentence())
}

/// Use the stream's checked groups for the flag as well as the answer. It
/// includes questions for runs that no longer have a project on the sheet.
pub fn needs(world: World, all: &mut Vec<(Need, Key)>, history: bool) {
    let crew = Crew::of(world);
    let places = world.places.get();
    crew.runs.with(|runs| {
        let mut waiting = HashMap::new();
        all.retain(|(need, _)| {
            if let NeedFrom::Run { run } = &need.from
                && !stuck(need)
                && runs
                    .iter()
                    .any(|r| r.run_id == *run && r.question.is_some())
                && need
                    .offers
                    .iter()
                    .all(|offer| matches!(offer.deed, Deed::AnswerRun { .. }))
            {
                waiting.insert(need.id.clone(), need.clone());
                return false;
            }
            true
        });
        let mut groups = together::waiting(runs);
        if history {
            groups.extend(
                runs.iter()
                    .filter(|r| {
                        r.question
                            .as_ref()
                            .is_some_and(|q| q.state != QuestionState::Open)
                    })
                    .map(|run| vec![run]),
            );
        }
        all.extend(groups.into_iter().filter_map(|group| {
            let run = group[0];
            let q = run.question.as_ref()?;
            let place = places
                .iter()
                .find(|p| crew.in_place(run, **p))
                .or_else(|| places.iter().find(|p| p.desk))?;
            let id = question_id(&run.run_id, q);
            if let Some(need) = waiting.remove(&id) {
                return Some((need, place.key));
            }
            let names: Vec<_> = group.iter().map(|r| crew.label(r)).collect();
            let need = Need {
                asks: question_line(&run.task, &names, q),
                holds_up: names,
                id,
                since_ms: q.asked_ms,
                by_ms: None,
                from: NeedFrom::Run {
                    run: run.run_id.clone(),
                },
                offers: Vec::new(),
            };
            Some((need, place.key))
        }));
    });
}

pub fn open_need(world: World, need: &Need, previous: Option<Thing>) -> Option<Key> {
    let NeedFrom::Run { run } = &need.from else {
        return None;
    };
    let crew = Crew::of(world);
    let run = crew.find(run)?;
    let review = need
        .offers
        .iter()
        .any(|offer| matches!(&offer.deed, Deed::ReviewRun { run: id } if *id == run.run_id));
    let blocked = stuck(need) && run.stuck.is_some();
    if !review && !blocked && need.id != question_id(&run.run_id, run.question.as_ref()?) {
        return None;
    }
    if let Some(thing) = previous
        && (reader::only_reads(&run) && review || !thing.id.with_value(|id| id == ATTENTION))
    {
        super::flag::leave(world, thing);
    }
    if world.trail.is(focus::Why::Needs) {
        world.trail.back_to(world, focus::Why::Needs);
    }
    if review {
        review::open(crew, &run.run_id);
    } else if blocked || pictures::pictured(&run).is_some() {
        crew.decide(&run, crew.label(&run), Decision::Agent(run.run_id.clone()));
    } else {
        crew.show(Asked::of(&run)?);
    }
    world.at.get_untracked().thing
}

pub const KEYS: &[(&str, &str)] = &[
    ("Ctrl Shift Enter", "Have an agent do something"),
    ("F9", "Stop an agent or let it go on"),
    ("Shift F9", "Everyone who works for you"),
];

pub fn press(world: World, key: &Pressed) -> bool {
    let event = key.event;
    if !question::trusted(event) {
        return false;
    }
    if key.is("Ctrl Shift Enter") {
        if !event.repeat() {
            start::begin(world, world.here());
        }
        return true;
    }
    if key.is("Shift F9") {
        return Crew::of(world).shift_f9(event);
    }
    if !key.is("F9") {
        return false;
    }
    let crew = Crew::of(world);
    match key.thing.map(|thing| thing.body.get_value()) {
        Some(areas::Body::Agents(Body::Following(id) | Body::Record { id, .. })) => {
            event.repeat() || crew.toggle(id)
        }
        Some(areas::Body::Answer(body)) => body
            .reads()
            .is_some_and(|id| event.repeat() || crew.toggle(id)),
        Some(areas::Body::Agents(Body::Decision { .. })) => match crew.current.get_untracked() {
            Some(Decision::Question(_)) => {
                if !event.repeat() {
                    crew.toggle_question();
                }
                true
            }
            Some(Decision::Agent(id)) => event.repeat() || crew.toggle(id),
            _ => false,
        },
        None | Some(areas::Body::Work(_))
            if world.inside.get_untracked() && !world.asking.is_open() =>
        {
            world
                .here()
                .and_then(|place| untrack(|| follow::project_agent(crew, place)))
                .is_some_and(|id| event.repeat() || crew.toggle(id))
        }
        _ => false,
    }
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
    start::watch(crew);
    sample_answer::watch(crew);
    let label = Memo::new(move |_| {
        crew.runs
            .with(|runs| match reader::without_read(runs).as_slice() {
                [] => String::new(),
                [run] => crew.label(run),
                all if all.iter().all(|r| r.by == RunAgent::Practice) => {
                    format!("{} practice agents", all.len())
                }
                all => format!("{} agents", all.len()),
            })
    });
    view! {
        <Show when=move || !label.with(String::is_empty)>
            <button class="link" aria-keyshortcuts=keys::spoken("Shift F9")
                on:mousedown=|event| event.prevent_default() on:click=move |_| crew.agents()>
                {label} <Keys of="Shift F9" attr:aria-hidden="true" />
            </button>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_question_leads_with_its_task() {
        let runs = sample::twelve();
        let group = together::waiting(&runs).remove(0);
        let names: Vec<_> = group.iter().map(|r| r.name.clone()).collect();
        let q = group[0].question.as_ref().unwrap();
        assert_eq!(
            question_line("Check\n  the prices.", &names[..1], q),
            "“Check the prices”: Moss asks “On an invoice, prices are shown ….”"
        );
        assert_eq!(
            question_line(
                "Check the prices printed on international invoices.",
                &names[..1],
                q
            ),
            "“Check the prices printed on …”: Moss asks “On an invoice, prices are shown ….”"
        );
        assert_eq!(
            question_line(&group[0].task, &names, q),
            "Moss, Wren and Pip ask the same: “On an invoice, prices are shown ….”"
        );
    }

    #[test]
    fn stream_changes_one_agent_in_place_and_drops_only_removed_runs() {
        let mut runs = sample::twelve();
        let mut one = runs[0].clone();
        one.steps += 1;
        let mut update = RunUpdates {
            cursor: 7,
            runs: vec![one.clone()],
            present: None,
        };
        receive(&mut runs, 6, &update);
        assert_eq!(runs.len(), 12);
        update.runs[0].saying = Some(akash_proto::Said("Still writing".into()));
        update.present = Some(vec![one.run_id.clone()]);
        receive(&mut runs, 7, &update);
        assert_eq!(runs, update.runs);
        update.runs[0].steps -= 1;
        receive(&mut runs, 7, &update);
        assert_eq!(runs[0].steps, one.steps);
        receive(
            &mut runs,
            7,
            &RunUpdates {
                cursor: 0,
                runs: vec![],
                present: None,
            },
        );
        assert!(runs.is_empty());
    }
}
