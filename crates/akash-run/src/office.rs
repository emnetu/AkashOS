//! How every run stands, and the one way that changes: on disk first, then for all to see.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use akash_checkpoints::Checkpoints;
use akash_kernel::{Project, SharedKernel};
use akash_proto::{
    ProjectId, QuestionId, QuestionState, Run, RunAgent, RunId, RunReply, RunState, RunStep,
    RunStepKind, RunUpdates, RunWith,
};
use tokio::{
    runtime::Handle,
    sync::{oneshot, watch},
    task::AbortHandle,
};

use crate::{
    Agent, Agents, Brief, Desk, Error, Result,
    answers::Told,
    called,
    outlook::Looks,
    practice::Practice,
    question::{Asked, cause, choice_of, same, told, written},
    store::{Record, Store, Write},
    tools::{Effect, SAID, said},
};

/// Agents working or waiting at the same time.
const AT_ONCE: usize = 16;
/// Cursors are handed out from a block that is on disk, so they grow across a crash too.
const BLOCK: u64 = 1_000_000;
const CURSOR: &str = "cursor";
/// Bytes of a sentence in progress. What a model says beyond that isn't shown.
const SAYING: usize = SAID * 4;

/// A project the person granted.
#[derive(Clone)]
pub struct Place {
    pub id: ProjectId,
    pub project: Arc<dyn Project>,
}

pub(crate) struct Office {
    pub kernel: SharedKernel,
    pub store: Arc<Store>,
    pub places: Vec<Place>,
    pub agents: Arc<dyn Agents>,
    pub checkpoints: Arc<Checkpoints>,
    pub looks: Looks,
    pub runtime: Handle,
    /// One result at a time goes into a project.
    pub applying: Mutex<()>,
    /// Held while a run changes, never while an agent or a file is waited for.
    writer: Mutex<()>,
    shown: Mutex<Shown>,
    changed: watch::Sender<u64>,
}

struct Shown {
    runs: HashMap<RunId, Live>,
    cursor: u64,
    reserved: u64,
    /// Whoever saw less than this doesn't know which runs are gone.
    gone: u64,
    /// AkashOS is about to end, so nobody is set to work any more.
    closed: bool,
}

struct Live {
    record: Record,
    at: u64,
    saying: String,
    worker: Option<Worker>,
    /// The lines of its question were missing at the last look.
    doubted: bool,
}

struct Worker {
    /// Its address also tells this worker from every other one.
    stop: Arc<AtomicBool>,
    task: AbortHandle,
    waits: Option<oneshot::Sender<String>>,
}

/// A run as it will be once it is saved.
#[derive(Clone)]
pub(crate) struct Draft {
    pub record: Record,
    steps: Vec<RunStep>,
    pub now_ms: i64,
    /// How much of what it was saying became a step.
    taken: usize,
}

impl Draft {
    pub fn step(&mut self, kind: RunStepKind, text: impl Into<String>) -> &mut RunStep {
        self.record.steps += 1;
        self.steps.push_mut(RunStep {
            seq: self.record.steps,
            at_ms: self.now_ms,
            kind,
            text: text.into(),
            path: None,
            said: None,
            run: None,
            shows: None,
        })
    }

    pub fn state(&mut self, state: RunState, because: impl Into<String>) {
        if self.record.state != state {
            self.record.since_ms = self.now_ms;
        }
        self.record.state = state;
        self.record.because = because.into();
        (self.record.cut_off, self.record.refused) = (false, false);
    }

    /// A new question, or the same one again after the agent had another look.
    pub fn ask(&mut self, asked: Asked) {
        let Asked {
            mut question,
            asking,
        } = asked;
        self.record.asked += 1;
        question.question_id = QuestionId(self.record.asked.to_string());
        let again = self.record.question.as_ref().filter(|before| {
            matches!(before.state, QuestionState::LookingAgain { .. }) && same(before, &question)
        });
        (question.first, question.asked_ms) = match again {
            Some(before) => (before.first.clone(), before.asked_ms),
            None => (question.question_id.clone(), self.now_ms),
        };
        if again.is_none() {
            self.settle();
            self.put_aside();
        }
        question.cause = cause(&self.record.project, &question);
        self.record.question = Some(question);
        self.record.asking = Some(asking);
        self.state(
            RunState::NeedsYou,
            "It asked you something and waits for the answer.",
        );
    }

    /// The agent looked again and went on, so nobody needs to answer any more.
    pub fn settle(&mut self) {
        let question = self.record.question.as_ref();
        if let Some(QuestionState::LookingAgain { path, .. }) = question.map(|q| &q.state) {
            let path = path.clone();
            self.withdraw(
                "This file changed, and then the agent could go on without an answer.",
                Some(path),
            );
        }
    }

    /// The person's answer with the changes that came with it, and what the agent hears.
    pub fn answer(
        &mut self,
        answer: RunReply,
        effects: &[Effect],
        made: Option<std::result::Result<(), String>>,
    ) -> String {
        let Some(mut question) = self.record.question.take() else {
            return String::new();
        };
        let choice = choice_of(&answer);
        let mut told = told(&question, &answer, made);
        let step = match &answer {
            RunReply::Choice { .. } => "You chose this answer.".into(),
            RunReply::Agent => "You left it to the agent, so its first answer counts.".into(),
            RunReply::Words { text } => format!("You answered: {text}"),
        };
        let step = self.step(RunStepKind::Answered, step);
        step.path = question.place.as_ref().map(|place| place.path.clone());
        let chosen = choice.and_then(|choice| question.choices.get(choice));
        step.said = chosen.map(|choice| choice.answer.clone());
        for effect in effects {
            let step = format!("{} This came with your answer.", effect.step);
            self.step(effect.kind, step).path = effect.path.clone();
        }
        for (i, shown) in question.choices.iter_mut().enumerate() {
            if effects.is_empty() || choice != Some(i) {
                shown.writes.clear();
            }
        }
        question.outdated.clear();
        question.state = QuestionState::Answered {
            at_ms: self.now_ms,
            answer,
            read_ms: None,
            used: written(&question, effects),
            seen: None,
        };
        self.keep(Told {
            question: question.question_id.clone(),
            asked: question.sentence(),
            answer: told.clone(),
            sent: true,
        });
        self.record.question = Some(question);
        self.record.asking = None;
        self.state(RunState::Working, "It has your answer and goes on.");
        self.add_unheard(&mut told);
        told
    }

    /// The lines the question shows are gone while the agent waits. It hears the result.
    pub fn look_again(&mut self, gone: &[String]) -> String {
        if let (Some(question), Some(path)) = (&mut self.record.question, gone.first()) {
            question.state = QuestionState::LookingAgain {
                since_ms: self.now_ms,
                path: path.clone(),
            };
            self.record.asking = None;
            let why = "This changed after it had asked you, so it looks again.";
            self.step(RunStepKind::Looked, why).path = Some(path.clone());
            let because = "What it asked about has changed, so it looks again.";
            self.state(RunState::Working, because);
        }
        let mut tell = format!(
            "There is no answer yet. The project has changed in what you asked about: {}. Look \
             again. If the project answers your question now, say so with found_answer. Ask \
             again if you still need the answer, and otherwise go on.",
            gone.join(", ")
        );
        self.add_unheard(&mut tell);
        tell
    }

    /// Takes back a question that is still open. `why` is about `path`, if there is one.
    pub fn withdraw(&mut self, why: &str, path: Option<String>) {
        let Some(question) = &mut self.record.question else {
            return;
        };
        match question.state {
            // This call never got its answer, so an agent that goes on makes it again.
            QuestionState::Open => self.record.calls = self.record.calls.saturating_sub(1),
            QuestionState::LookingAgain { .. } => {}
            QuestionState::Answered { .. }
            | QuestionState::Found { .. }
            | QuestionState::Withdrawn { .. } => return,
        }
        question.state = QuestionState::Withdrawn {
            at_ms: self.now_ms,
            why: why.into(),
            path: path.clone(),
        };
        for choice in &mut question.choices {
            choice.writes.clear();
        }
        self.record.asking = None;
        let step = format!("Took its question back. {why}");
        self.step(RunStepKind::Withdrawn, step).path = path;
    }

    fn take_saying(&mut self, saying: &str) {
        self.taken = saying.len();
        let words = said(saying, SAID);
        if !words.0.is_empty() {
            self.step(RunStepKind::Said, "Said something.").said = Some(words);
        }
    }

    /// What it was saying never got to its end.
    pub fn cut_off(&mut self) {
        if let Some(step) = self.steps.first_mut().filter(|_| self.taken > 0) {
            step.text = "Was in the middle of saying this.".into();
        }
    }
}

pub(crate) fn active(state: RunState) -> bool {
    matches!(state, RunState::Working | RunState::NeedsYou)
}

impl crate::runs::Runs {
    /// The run's own name, only within the requested project. A glance needs
    /// neither steps nor the text of the task or question.
    pub fn name_in(&self, project: &ProjectId, run: &RunId) -> Option<String> {
        let place = self.0.asked_for(project).ok()?;
        let shown = self.0.shown();
        let record = &shown.runs.get(run)?.record;
        (record.project == place.project.identity()).then(|| record.name.clone())
    }
}

impl Office {
    pub fn new(
        kernel: SharedKernel,
        store: Arc<Store>,
        places: Vec<Place>,
        agents: Arc<dyn Agents>,
        checkpoints: Arc<Checkpoints>,
    ) -> Result<Self> {
        let cursor = store.number(CURSOR)?.max(1);
        let reserved = cursor + BLOCK;
        store.write(|write| write.number(CURSOR, reserved))?;
        let live = |record: Record| {
            let live = Live {
                at: cursor,
                saying: String::new(),
                worker: None,
                doubted: false,
                record,
            };
            (live.record.run_id.clone(), live)
        };
        let mut runs = store.runs()?;
        // They are from before agents had names.
        while let Some(at) = runs.iter().position(|run| run.name.is_empty()) {
            runs[at].name = called::name(&runs);
        }
        let runs = runs.into_iter().map(live).collect();
        Ok(Self {
            kernel,
            store,
            looks: Looks::new(&places),
            places,
            agents,
            checkpoints,
            runtime: Handle::current(),
            applying: Mutex::new(()),
            writer: Mutex::new(()),
            shown: Mutex::new(Shown {
                runs,
                cursor,
                reserved,
                gone: cursor,
                closed: false,
            }),
            changed: watch::Sender::new(cursor),
        })
    }

    pub fn alone(&self) -> MutexGuard<'_, ()> {
        self.writer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub fn asked_for(&self, project: &ProjectId) -> Result<&Place> {
        let mut places = self.places.iter();
        let place = places.find(|place| place.id == *project);
        place.ok_or(Error::Missing("This project isn't there any more."))
    }

    pub fn place(&self, identity: &str) -> Option<&Place> {
        let mut places = self.places.iter();
        places.find(|place| place.project.identity() == identity)
    }

    pub fn records(&self, wanted: impl Fn(&Record) -> bool) -> Vec<Record> {
        let shown = self.shown();
        let records = shown.runs.values().map(|live| &live.record);
        records.filter(|record| wanted(record)).cloned().collect()
    }

    /// As the window sees them.
    pub fn views(&self, wanted: impl Fn(&Record) -> bool) -> Vec<Run> {
        let shown = self.shown();
        let runs = shown.runs.values().filter(|live| wanted(&live.record));
        runs.map(|live| self.view(live)).collect()
    }

    pub fn record(&self, run: &RunId) -> Result<Record> {
        let shown = self.shown();
        let live = shown.runs.get(run).ok_or(GONE)?;
        Ok(live.record.clone())
    }

    pub fn show(&self, run: &RunId) -> Result<Run> {
        let shown = self.shown();
        Ok(self.view(shown.runs.get(run).ok_or(GONE)?))
    }

    pub fn since(&self, after: u64) -> RunUpdates {
        let shown = self.shown();
        // From another store, or from before this one was lost.
        let after = if after > shown.cursor { 0 } else { after };
        let mut runs: Vec<Run> = shown
            .runs
            .values()
            .filter(|live| live.at > after)
            .map(|live| self.view(live))
            .collect();
        runs.sort_by(|a, b| (b.started_ms, &b.run_id.0).cmp(&(a.started_ms, &a.run_id.0)));
        RunUpdates {
            cursor: shown.cursor,
            runs,
            present: (after < shown.gone).then(|| shown.runs.keys().cloned().collect()),
        }
    }

    fn view(&self, live: &Live) -> Run {
        let record = &live.record;
        let place = self.place(&record.project);
        let saying = said(&live.saying, SAID);
        Run {
            run_id: record.run_id.clone(),
            name: record.name.clone(),
            part: None,
            project_id: place.map(|place| place.id.clone()),
            project: record.project_name.clone(),
            under: None,
            shares: None,
            task: record.task.clone(),
            about: record.about.clone(),
            may_change: record.may_change.clone(),
            others: 0,
            seen: record.seen,
            by: record.by.clone(),
            state: record.state,
            cut_off: record.cut_off,
            refused: record.closed(),
            stuck: None,
            since_ms: record.since_ms,
            because: record.because.clone(),
            started_ms: record.started_ms,
            question: record.question.clone(),
            earlier: record.earlier.clone(),
            messages: Vec::new(),
            saying: (!saying.0.is_empty()).then_some(saying),
            summary: None,
            report: record.report.clone(),
            last: record.last.clone(),
            steps: record.steps,
            read: record.read,
            changed: record.changed,
            left_out: record.left_out,
            made: 0,
            newest: None,
            can_undo: record.state == RunState::Applied
                && place.is_some()
                && record.applied.as_ref().is_some_and(|a| a.complete),
        }
    }

    pub fn draft_new(&self, record: Record) -> Draft {
        Draft {
            now_ms: record.started_ms,
            record,
            steps: Vec::new(),
            taken: 0,
        }
    }

    /// The run as it is, to be changed. Only while [`alone`](Self::alone).
    pub fn draft(&self, run: &RunId) -> Result<Draft> {
        let shown = self.shown();
        Ok(self.draft_of(shown.runs.get(run).ok_or(GONE)?))
    }

    /// As [`draft`](Self::draft), but `None` when this worker isn't the run's any more.
    pub fn draft_by(&self, run: &RunId, stop: &Arc<AtomicBool>) -> Option<Draft> {
        let mut shown = self.shown();
        let live = shown.employing(run, stop)?;
        Some(self.draft_of(live))
    }

    fn draft_of(&self, live: &Live) -> Draft {
        let mut draft = Draft {
            record: live.record.clone(),
            steps: Vec::new(),
            now_ms: self.kernel.now_ms(),
            taken: 0,
        };
        draft.take_saying(&live.saying);
        draft
    }

    /// Everything about a run changes here. Only while [`alone`](Self::alone).
    pub fn save(
        &self,
        mut draft: Draft,
        more: impl FnOnce(&Write, &mut Record) -> Result<()>,
    ) -> Result<Run> {
        draft.finish_steps();
        let reserve = {
            let shown = self.shown();
            (shown.reserved - shown.cursor < BLOCK / 2).then_some(shown.cursor + BLOCK)
        };
        self.store.write(|write| {
            more(write, &mut draft.record)?;
            for step in &draft.steps {
                write.step(&draft.record.run_id, step)?;
            }
            if let Some(reserve) = reserve {
                write.number(CURSOR, reserve)?;
            }
            write.run(&draft.record)
        })?;
        if let Some(reserve) = reserve {
            self.shown().reserved = reserve;
        }
        Ok(self.publish(draft))
    }

    /// For an end the person has to see even when it can't be stored. After a restart the
    /// run then counts as stopped by it.
    pub fn close(&self, mut draft: Draft) -> Run {
        draft.finish_steps();
        self.save(draft.clone(), |_, _| Ok(()))
            .unwrap_or_else(|error| {
                tracing::error!(%error, "the end of a run could not be stored");
                self.publish(draft)
            })
    }

    fn publish(&self, draft: Draft) -> Run {
        let mut shown = self.shown();
        shown.cursor += 1;
        let cursor = shown.cursor;
        let run = draft.record.run_id.clone();
        let live = shown.runs.entry(run).or_insert_with(|| Live {
            record: draft.record.clone(),
            at: cursor,
            saying: String::new(),
            worker: None,
            doubted: false,
        });
        live.at = cursor;
        live.record = draft.record;
        live.saying.drain(..draft.taken);
        live.doubted = false;
        if !active(live.record.state) {
            live.worker = None;
        }
        let run = self.view(live);
        drop(shown);
        self.changed.send_replace(cursor);
        run
    }

    pub fn drop_run(&self, run: &RunId) {
        let mut shown = self.shown();
        shown.runs.remove(run);
        shown.cursor += 1;
        shown.gone = shown.cursor;
        let cursor = shown.cursor;
        drop(shown);
        self.changed.send_replace(cursor);
    }

    /// More of a sentence.
    pub fn saying(&self, run: &RunId, stop: &Arc<AtomicBool>, piece: &str) {
        self.touch(run, stop, |live| {
            let room = SAYING.saturating_sub(live.saying.len());
            let piece = &piece[..piece.floor_char_boundary(room)];
            live.saying.push_str(piece);
            !piece.is_empty()
        });
    }

    /// Forgets the sentence. Only for who works alone, since a step may be taking its words.
    pub fn unsaid(&self, run: &RunId, stop: &Arc<AtomicBool>) {
        self.touch(run, stop, |live| {
            !std::mem::take(&mut live.saying).is_empty()
        });
    }

    /// The agent has shown that it knows the latest answer.
    pub fn heard(&self, run: &RunId, stop: &Arc<AtomicBool>) {
        let now = self.kernel.now_ms();
        self.touch(run, stop, |live| {
            let mut news = false;
            for question in live.record.heard() {
                if let QuestionState::Answered { read_ms, .. } = &mut question.state {
                    news |= read_ms.is_none();
                    read_ms.get_or_insert(now);
                }
            }
            news
        });
    }

    /// Changes what isn't stored until the next step. `change` says whether it did.
    fn touch(&self, run: &RunId, stop: &Arc<AtomicBool>, change: impl FnOnce(&mut Live) -> bool) {
        let mut shown = self.shown();
        let cursor = shown.cursor + 1;
        // More is reserved with the next step, and a cursor may never be used twice.
        let used_up = cursor >= shown.reserved;
        let Some(live) = shown.employing(run, stop).filter(|_| !used_up) else {
            return;
        };
        if !change(live) {
            return;
        }
        live.at = cursor;
        shown.cursor = cursor;
        drop(shown);
        self.changed.send_replace(cursor);
    }

    /// Room for one more agent at work.
    pub fn room(&self) -> Result<()> {
        let shown = self.shown();
        let working = shown.runs.values().filter(|live| live.worker.is_some());
        if working.count() >= AT_ONCE {
            return Err(Error::Full(
                "16 agents are at work, the most there can be. Stop one, or wait.",
            ));
        }
        Ok(())
    }

    pub fn agent(&self, with: RunWith) -> Result<Arc<dyn Agent>> {
        match with {
            RunWith::Practice { script } => Ok(Arc::new(Practice::new(script)?)),
            RunWith::Model { provider } => self.agents.find(provider).map_err(Error::Conflict),
        }
    }

    /// The agent that can go on with this run.
    pub fn agent_of(&self, record: &Record) -> Result<Arc<dyn Agent>> {
        self.agent(match &record.by {
            RunAgent::Practice => RunWith::Practice {
                script: record.script.clone(),
            },
            RunAgent::Model { provider, .. } => RunWith::Model {
                provider: *provider,
            },
            RunAgent::Sample => return Err(Error::Missing("Nobody is behind this agent.")),
        })
    }

    /// Sets an agent to work on a run. Only while [`alone`](Self::alone).
    pub fn employ(
        self: &Arc<Self>,
        run: &RunId,
        project: Arc<dyn Project>,
        agent: Arc<dyn Agent>,
        brief: Brief,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let desk = Desk::new(self.clone(), run.clone(), project, stop.clone());
        // Whatever the agent does first has to wait until it is the run's worker.
        let mut shown = self.shown();
        if shown.closed {
            return;
        }
        let work = self.runtime.spawn({
            let desk = desk.clone();
            async move {
                if brief.before.is_none() {
                    desk.set_up().await?;
                }
                agent.work(brief, desk).await
            }
        });
        if let Some(live) = shown.runs.get_mut(run) {
            live.worker = Some(Worker {
                stop,
                task: work.abort_handle(),
                waits: None,
            });
        }
        drop(shown);
        self.runtime.spawn(async move {
            match work.await {
                Ok(how) => desk.ended(how).await,
                Err(error) if error.is_cancelled() => {}
                Err(_) => {
                    let why = "Something in AkashOS broke while the agent was at work.";
                    desk.ended(Err(why.into())).await;
                }
            }
        });
    }

    /// Ends whatever the agent is doing, at once and before anything is stored.
    pub fn interrupt(&self, run: &RunId) {
        let mut shown = self.shown();
        if let Some(worker) = shown.runs.get_mut(run).and_then(|live| live.worker.take()) {
            worker.end();
        }
    }

    /// Ends whatever anybody is doing. From then on nobody is set to work.
    pub fn close_down(&self) {
        let mut shown = self.shown();
        shown.closed = true;
        for live in shown.runs.values_mut() {
            if let Some(worker) = live.worker.take() {
                worker.end();
            }
        }
    }

    /// The agent waits from now on. What comes out is the answer, or nothing when the run
    /// is over.
    pub fn wait_for_answer(&self, run: &RunId) -> oneshot::Receiver<String> {
        let (answer, waits) = oneshot::channel();
        let mut shown = self.shown();
        let live = shown.runs.get_mut(run);
        if let Some(worker) = live.and_then(|live| live.worker.as_mut()) {
            worker.waits = Some(answer);
        }
        waits
    }

    pub fn works(&self, run: &RunId) -> bool {
        let shown = self.shown();
        shown
            .runs
            .get(run)
            .is_some_and(|live| live.worker.is_some())
    }

    pub fn tell(&self, run: &RunId, answer: String) {
        let mut shown = self.shown();
        let live = shown.runs.get_mut(run);
        if let Some(waits) = live.and_then(|live| live.worker.as_mut()?.waits.take()) {
            let _ = waits.send(answer);
        }
    }

    pub fn task_of(&self, run: &RunId) -> Option<AbortHandle> {
        let shown = self.shown();
        let worker = shown.runs.get(run)?.worker.as_ref()?;
        Some(worker.task.clone())
    }

    /// `true` when the lines were missing at the last look too. An editor that is saving a
    /// file can leave it empty for a moment.
    pub fn doubt(&self, run: &RunId, missing: bool) -> bool {
        let mut shown = self.shown();
        let Some(live) = shown.runs.get_mut(run) else {
            return false;
        };
        std::mem::replace(&mut live.doubted, missing) && missing
    }
}

impl Draft {
    fn finish_steps(&mut self) {
        if let Some(step) = self.steps.last() {
            self.record.last = step.clone();
        }
    }
}

impl Shown {
    fn employing(&mut self, run: &RunId, stop: &Arc<AtomicBool>) -> Option<&mut Live> {
        let live = self.runs.get_mut(run)?;
        let worker = live.worker.as_ref()?;
        Arc::ptr_eq(&worker.stop, stop).then_some(live)
    }
}

impl Worker {
    fn end(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.task.abort();
    }
}

pub(crate) const GONE: Error = Error::Missing("This run isn't there any more.");
