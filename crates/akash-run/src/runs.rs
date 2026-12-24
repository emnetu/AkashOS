//! What the person does with agents, and what they see of them.

use std::{
    sync::{Arc, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_checkpoints::Checkpoints;
use akash_kernel::{Project, SharedKernel};
use akash_proto::{
    CheckpointId, MayChange, QuestionId, QuestionState, Run, RunAgent, RunAnswer, RunChange,
    RunDetail, RunId, RunQuestion, RunRead, RunReply, RunResume, RunStart, RunState, RunStep,
    RunStepKind, RunUpdates, RunWith,
};
use tokio::{sync::watch, task::spawn_blocking, time::sleep};

use crate::{
    Agent, Agents, Before, Brief, Error, Place, Result, called,
    copy::{Copy, Trouble},
    given,
    handover::in_its_copy,
    may,
    office::{Draft, Office, active},
    question::{Look, cause, choice_of, look_again, make},
    random_id, rules,
    store::{Mark, Record, Store},
};

/// Runs that are kept, finished ones included.
pub(crate) const KEPT: usize = 100;
const TASK: usize = 8000;
pub(crate) const WORDS: usize = 4000;
/// How often the lines of open questions are looked at. Tests look themselves, and on a busy
/// computer they would meet this one.
const LOOK: Duration = Duration::from_secs(if cfg!(test) { 3600 } else { 2 });

/// Every agent and its copy. What the person decides goes through here.
///
/// Most of this waits for the disk, so call it away from the threads that serve a window.
/// Dropping it stops every agent.
pub struct Runs(pub(crate) Arc<Office>);

impl Drop for Runs {
    fn drop(&mut self) {
        self.close();
    }
}

impl Runs {
    /// Opens what is stored. Whoever was at work when AkashOS ended has stopped, and
    /// nobody starts by itself. Needs a Tokio runtime around it.
    pub fn open(
        kernel: SharedKernel,
        places: Vec<Place>,
        agents: Arc<dyn Agents>,
        checkpoints: Arc<Checkpoints>,
    ) -> Result<Self> {
        let volume = kernel.volume("runs");
        let store = Store::open(volume.map_err(|error| Error::Store(error.to_string()))?)?;
        let store = Arc::new(store);
        let office = Office::new(kernel, store, places, agents, checkpoints)?;
        let runs = Self(Arc::new(office));
        runs.recover()?;
        runs.0
            .runtime
            .spawn(look_after_questions(Arc::downgrade(&runs.0)));
        Ok(runs)
    }

    /// Ends every agent at once, and none starts after that. Nothing is stored about it, so
    /// the next start finds them cut off.
    pub fn close(&self) {
        self.0.close_down();
    }

    fn recover(&self) -> Result<()> {
        let alone = self.0.alone();
        for record in self.0.records(|record| record.state == RunState::Working) {
            let mut draft = self.0.draft(&record.run_id)?;
            let looking = match record.question.map(|question| question.state) {
                Some(QuestionState::LookingAgain { path, .. }) => Some(path),
                _ => None,
            };
            draft.withdraw(
                "AkashOS was restarted while the agent looked again.",
                looking,
            );
            let why = "AkashOS was restarted while it worked.";
            draft.step(RunStepKind::Stopped, why);
            let what = in_its_copy(draft.record.changed as usize);
            draft.state(RunState::Stopped, format!("{why} {what}"));
            draft.record.cut_off = true;
            self.0.close(draft);
        }
        drop(alone);
        let halfway = |record: &Record| record.applied.as_ref().is_some_and(|a| !a.complete);
        for record in self.0.records(halfway) {
            if let Err(error) = self.settle(&record) {
                tracing::error!(%error, "could not tell how far a run went into its project");
            }
        }
        Ok(())
    }

    pub fn start(&self, request: RunStart) -> Result<Run> {
        let office = &self.0;
        let task = words(&request.task, TASK)
            .ok_or(Error::Invalid("Say in 1 to 8000 characters what to do."))?;
        if request.others > 0 {
            return Err(Error::Invalid("An agent can't start others yet."));
        }
        let place = office.asked_for(&request.project_id)?;
        let agent = office.agent(request.with.clone())?;
        let by = agent.by();
        let run_id = RunId(random_id(&*office.kernel)?);
        let (may_change, about, saved) = {
            // Its copy, before it has one.
            let (may, about) = (&request.may_change, request.about.as_ref());
            let copy = Copy::open(&*place.project, &office.store, &run_id, may, about)?;
            let may_change = may::checked(&copy, request.may_change.clone(), &[]);
            let may_change = may_change.map_err(Error::unstarted)?;
            match request.about {
                Some(about) => {
                    let about = given::about(&copy, about);
                    let (about, saved) = about.map_err(Error::unstarted)?;
                    (may_change, Some(about), saved)
                }
                None => (may_change, None, true),
            }
        };

        // An old run may have to go, and not while it is being undone.
        let _applying = (office.records(|_| true).len() >= KEPT).then(|| self.applying());
        let _alone = office.alone();
        office.room()?;
        let old = self.dispensable()?;
        let now_ms = office.kernel.now_ms();
        let rules = self.rules_for(place.project.identity(), &by)?;
        let (because, first) = match by {
            RunAgent::Practice | RunAgent::Sample => (
                "It follows a script on a copy of your project. No model takes part.",
                "Started a practice run on a copy of your project. No model takes part.",
            ),
            RunAgent::Model { .. } if may_change == MayChange::Nothing => (
                "It looks for the answer in a copy of your project.",
                "Started on a copy of your project.",
            ),
            RunAgent::Model { .. } => (
                "It works on a copy. Your project changes only when you apply the result.",
                "Started on a copy of your project.",
            ),
        };
        let mut draft = office.draft_new(Record {
            run_id: run_id.clone(),
            name: called::name(&office.records(|_| true)),
            project: place.project.identity().into(),
            project_name: place.project.name().into(),
            task: task.clone(),
            about: about.clone(),
            unsaved: !saved,
            may_change: may_change.clone(),
            rules: rules.clone(),
            wanted: Vec::new(),
            by,
            script: match request.with {
                RunWith::Practice { script } => script,
                RunWith::Model { .. } => Vec::new(),
            },
            state: RunState::Working,
            since_ms: now_ms,
            because: because.into(),
            cut_off: false,
            refused: false,
            started_ms: now_ms,
            question: None,
            earlier: Vec::new(),
            asking: None,
            answers: Vec::new(),
            report: None,
            seen: false,
            listed: None,
            handed: None,
            last: RunStep {
                seq: 0,
                at_ms: now_ms,
                kind: RunStepKind::Started,
                text: String::new(),
                path: None,
                said: None,
                run: None,
                shows: None,
            },
            steps: 0,
            read: 0,
            changed: 0,
            left_out: 0,
            asked: 0,
            calls: 0,
            handed_out: {
                let lines = about.iter().flat_map(|about| &about.lines);
                lines.map(|line| line.len() as u64).sum()
            },
            applied: None,
        });
        draft.step(RunStepKind::Started, first);
        if let Some(got) = rules::got(&rules) {
            draft.step(RunStepKind::Started, got);
        }
        if let Some(can) = may::can(&may_change) {
            draft.step(RunStepKind::Started, format!("It {can}"));
        }
        if let Some(about) = about.as_ref().filter(|_| !saved) {
            let step = "Its copy has other lines there than you: the file as it was saved last.";
            draft.step(RunStepKind::Started, step).path = Some(about.path.clone());
        }
        let run = office.save(draft, |write, record| {
            // The lines go to the agent with the task.
            if let Some(about) = about.as_ref().filter(|about| !about.lines.is_empty()) {
                let mark = Mark {
                    at_ms: now_ms,
                    found: true,
                    ..Mark::default()
                };
                record.read += u32::from(write.mark(&run_id, &about.path, &mark)?);
            }
            old.iter().try_for_each(|old| write.remove(&old.run_id))
        })?;
        for old in &old {
            self.forget(old);
        }
        let brief = Brief {
            project: place.project.name().into(),
            rules,
            task,
            about,
            unsaved: !saved,
            may_change,
            before: None,
        };
        office.employ(&run_id, place.project.clone(), agent, brief);
        Ok(run)
    }

    /// The runs that make room for a new one: the oldest that nobody has to look at again.
    pub(crate) fn dispensable(&self) -> Result<Vec<Record>> {
        let too_many = (self.0.records(|_| true).len() + 1).saturating_sub(KEPT);
        if too_many == 0 {
            return Ok(Vec::new());
        }
        let mut old = self.0.records(|record| match record.state {
            RunState::Applied => true,
            RunState::Stopped | RunState::Failed => record.changed == 0 || record.closed(),
            RunState::Ready => record.changed == 0 && record.seen,
            RunState::Working | RunState::NeedsYou | RunState::Reported => false,
        });
        if old.len() < too_many {
            return Err(Error::Full(
                "There are 100 runs already. Remove one that you don't need any more.",
            ));
        }
        old.sort_by_key(|record| record.since_ms);
        old.truncate(too_many);
        Ok(old)
    }

    /// What is left of a run that was removed from the store.
    fn forget(&self, old: &Record) {
        self.0.drop_run(&old.run_id);
        if let Some(applied) = &old.applied {
            self.forget_checkpoint(&applied.checkpoint);
        }
    }

    /// What can't be deleted now only takes room.
    pub(crate) fn forget_checkpoint(&self, checkpoint: &CheckpointId) {
        if self.0.checkpoints.forget(checkpoint).is_err() {
            tracing::warn!("the way back of a run could not be deleted");
        }
    }

    /// Sets an agent to work again if none waits, as after a restart.
    pub fn answer(&self, request: RunAnswer) -> Result<Run> {
        let office = &self.0;
        let (run, id) = (&request.run_id, &request.question_id);
        let mut before = office.record(run)?;
        if before.found(id).is_some() {
            return self.decide(request);
        }
        let question = open_question(before.question.as_ref(), &before.earlier, id)?;
        let answer = checked(question, request.answer)?;
        let project = self.place_of(&before)?.project.clone();

        // Worked out before anyone has to wait for it, because it reads the project.
        let asking = before.asking.as_ref();
        let edits = choice_of(&answer).and_then(|choice| asking?.edits.get(choice));
        let (mut effects, mut made) = (Vec::new(), None);
        if let Some(edits) = edits.filter(|edits| !edits.is_empty()) {
            let (may, about) = (&before.may_change, before.about.as_ref());
            let mut copy = Copy::open(&*project, &office.store, run, may, about)?;
            made = Some(match make(&mut copy, edits) {
                Ok(done) => {
                    effects = done;
                    Ok(())
                }
                Err(Trouble::No(no)) => Err(no.tell),
                Err(Trouble::Broken(error)) => return Err(error),
            });
        }
        let next = match office.works(run) {
            true => None,
            false => Some(office.agent_of(&before)?),
        };

        let _alone = office.alone();
        let mut draft = office.draft(run)?;
        open_question(draft.record.question.as_ref(), &draft.record.earlier, id)?;
        match next {
            Some(_) => office.room()?,
            None if !office.works(run) => {
                return Err(Error::Conflict("This agent was just stopped.".into()));
            }
            None => {}
        }
        let told = draft.answer(answer, &effects, made);
        let next = match next {
            Some(agent) => {
                if let Some(renewed) = self.renew_rules(&mut draft)? {
                    draft.step(RunStepKind::Resumed, renewed);
                }
                Some((agent, self.again(&mut draft, None)?))
            }
            None => None,
        };
        let shown = office.save(draft, |write, record| {
            for effect in &effects {
                effect.store(write, record)?;
            }
            match next {
                Some(_) => {
                    record.listed = None;
                    write.forget_known(run)
                }
                None => Ok(()),
            }
        })?;
        match next {
            Some((agent, brief)) => office.employ(run, project, agent, brief),
            None => office.tell(run, told),
        }
        Ok(shown)
    }

    /// Ends whatever the agent is doing before anything else. The copy stays.
    pub fn stop(&self, run: &RunId) -> Result<Run> {
        let office = &self.0;
        office.interrupt(run);
        let _alone = office.alone();
        // An answer may have set it to work again in between.
        office.interrupt(run);
        let mut draft = office.draft(run)?;
        if !active(draft.record.state) {
            return office.show(run);
        }
        draft.cut_off();
        draft.withdraw("You stopped the agent.", None);
        draft.step(RunStepKind::Stopped, "You stopped it.");
        let what = in_its_copy(draft.record.changed as usize);
        draft.state(RunState::Stopped, format!("You stopped it. {what}"));
        Ok(office.close(draft))
    }

    pub fn resume(&self, request: RunResume) -> Result<Run> {
        let office = &self.0;
        let run = &request.run_id;
        let words = match &request.words {
            Some(text) => Some(words(text, WORDS).ok_or(WORDLESS)?),
            None => None,
        };
        let before = office.record(run)?;
        let project = self.place_of(&before)?.project.clone();
        let agent = office.agent_of(&before)?;
        let may_change = match request.may_change {
            Some(may) => {
                let (now, about) = (&before.may_change, before.about.as_ref());
                let copy = Copy::open(&*project, &office.store, run, now, about)?;
                let may = may::checked(&copy, may, &before.wanted);
                Some(may.map_err(Error::unstarted)?)
            }
            None => None,
        };

        let _applying = self.applying();
        let _alone = office.alone();
        let mut draft = office.draft(run)?;
        let closed = draft.record.closed();
        let why_not = match draft.record.state {
            RunState::Stopped | RunState::Failed if !closed || words.is_some() => None,
            RunState::NeedsYou => Some("It waits for an answer to its question."),
            RunState::Working => Some("It is at work already."),
            RunState::Applied if draft.record.applied.is_some() => {
                Some("Its result is in your project. Undo that first.")
            }
            RunState::Ready | RunState::Reported | RunState::Applied if words.is_some() => None,
            RunState::Ready
            | RunState::Reported
            | RunState::Applied
            | RunState::Stopped
            | RunState::Failed => Some("It is finished. Say what should be different."),
        };
        if let Some(why_not) = why_not {
            return Err(Error::Conflict(why_not.into()));
        }
        office.room()?;
        let may_change = may_change.filter(|may| *may != draft.record.may_change);
        if let Some(may) = &may_change {
            draft.record.may_change = may.clone();
        }
        let renewed = self.renew_rules(&mut draft)?;
        let brief = self.again(&mut draft, words.clone())?;
        let step = match (draft.record.state, words) {
            (_, None) => "You let it go on.".into(),
            (RunState::Stopped | RunState::Failed, Some(words)) if !closed => {
                format!("You let it go on and said: {words}")
            }
            (_, Some(words)) => format!("You sent it back: {words}"),
        };
        draft.step(RunStepKind::Resumed, step);
        if let Some(may) = may_change {
            let can = may::can(&may).unwrap_or("can change everything.".into());
            draft.step(RunStepKind::Resumed, format!("From now on it {can}"));
        }
        if let Some(renewed) = renewed {
            draft.step(RunStepKind::Resumed, renewed);
        }
        draft.state(RunState::Working, "It goes on from where it was.");
        self.go_on(draft, project, agent, brief)
    }

    /// What it had handed over doesn't count any more.
    pub(crate) fn go_on(
        &self,
        mut draft: Draft,
        project: Arc<dyn Project>,
        agent: Arc<dyn Agent>,
        brief: Brief,
    ) -> Result<Run> {
        let run = draft.record.run_id.clone();
        (draft.record.report, draft.record.handed) = (None, None);
        (draft.record.listed, draft.record.seen) = (None, false);
        let shown = self.0.save(draft, |write, _| write.forget_known(&run))?;
        self.0.employ(&run, project, agent, brief);
        Ok(shown)
    }

    /// The person has opened what an agent handed over. Nothing changes if it is at work
    /// again by now.
    pub fn seen(&self, run: &RunId) -> Result<Run> {
        let _alone = self.0.alone();
        let mut draft = self.0.draft(run)?;
        if draft.record.state != RunState::Ready || draft.record.seen {
            return self.0.show(run);
        }
        draft.record.seen = true;
        self.0.save(draft, |_, _| Ok(()))
    }

    /// What an agent hears that goes on with a run in a new conversation.
    pub(crate) fn again(&self, draft: &mut Draft, words: Option<String>) -> Result<Brief> {
        let answered = draft.retell();
        let record = &draft.record;
        Ok(Brief {
            project: record.project_name.clone(),
            rules: record.rules.clone(),
            task: record.task.clone(),
            about: record.about.clone(),
            unsaved: record.unsaved,
            may_change: record.may_change.clone(),
            before: Some(Before {
                steps: self.0.store.steps(&record.run_id)?,
                calls: record.calls,
                answered,
                words,
            }),
        })
    }

    pub fn get(&self, run: &RunId) -> Result<RunDetail> {
        let office = &self.0;
        // So that the lists and the numbers belong together.
        let _alone = office.alone();
        let shown = office.show(run)?;
        let marks = office.store.marks(run)?.into_iter();
        let changes = office.store.changes(run)?.into_iter();
        Ok(RunDetail {
            run: shown,
            rules: office.record(run)?.rules,
            steps: office.store.steps(run)?,
            read: marks
                .filter(|(_, mark)| mark.received())
                .map(|(path, mark)| RunRead {
                    path,
                    at_ms: mark.at_ms,
                    in_part: !mark.read,
                })
                .collect(),
            changed: changes
                .map(|(path, change)| RunChange {
                    path,
                    kind: change.kind(),
                })
                .collect(),
            left_out: office.store.left_out(run)?,
        })
    }

    /// Deletes the run, its copy and its way back. The project stays as it is.
    pub fn remove(&self, run: &RunId) -> Result<()> {
        let _applying = self.applying();
        let _alone = self.0.alone();
        let record = self.0.record(run)?;
        if active(record.state) {
            return Err(Error::Conflict("Stop this agent first.".into()));
        }
        self.0.store.write(|write| write.remove(run))?;
        self.forget(&record);
        Ok(())
    }

    /// What changed after a cursor. This doesn't wait for anything.
    pub fn since(&self, after: u64) -> RunUpdates {
        self.0.since(after)
    }

    /// Wakes up when there is something after the cursor it shows.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.0.subscribe()
    }

    pub(crate) fn applying(&self) -> MutexGuard<'_, ()> {
        let applying = self.0.applying.lock();
        applying.unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn place_of(&self, record: &Record) -> Result<&Place> {
        self.0.place(&record.project).ok_or_else(|| {
            Error::Conflict("AkashOS has no access to this project any more.".into())
        })
    }
}

pub(crate) const WORDLESS: Error = Error::Invalid("Say it in 1 to 4000 characters.");

pub(crate) fn words(text: &str, limit: usize) -> Option<String> {
    let text = text.trim();
    (1..=limit)
        .contains(&text.chars().count())
        .then(|| text.to_owned())
}

pub(crate) fn open_question<'a>(
    question: Option<&'a RunQuestion>,
    earlier: &[RunQuestion],
    id: &QuestionId,
) -> Result<&'a RunQuestion> {
    let Some(question) = question else {
        return Err(Error::Conflict("This agent hasn't asked anything.".into()));
    };
    Err(Error::Conflict(match &question.state {
        QuestionState::Open if question.question_id == *id => return Ok(question),
        _ if earlier.iter().any(|earlier| earlier.question_id == *id) => {
            "This question already has an answer.".into()
        }
        _ if question.question_id != *id => {
            "The agent has asked something else since. Look at it first.".into()
        }
        QuestionState::Open | QuestionState::LookingAgain { .. } => {
            "What it asked about has changed, so the agent looks again first.".into()
        }
        QuestionState::Found { .. } => {
            "The agent has found the answer itself since. Look at it first.".into()
        }
        QuestionState::Answered { .. } => "This question already has an answer.".into(),
        QuestionState::Withdrawn { why, .. } => {
            format!("The agent doesn't need this answer any more. {why}")
        }
    }))
}

pub(crate) fn checked(question: &RunQuestion, answer: RunReply) -> Result<RunReply> {
    match answer {
        RunReply::Words { text } => Ok(RunReply::Words {
            text: words(&text, WORDS).ok_or(WORDLESS)?,
        }),
        RunReply::Choice { choice } if choice as usize >= question.choices.len() => {
            Err(Error::Invalid("This question has no such answer."))
        }
        RunReply::Agent if question.suggestion.is_none() => Err(Error::Invalid(
            "The agent has nothing to suggest here. Only you can answer this.",
        )),
        RunReply::Choice { .. } | RunReply::Agent => Ok(answer),
    }
}

async fn look_after_questions(office: Weak<Office>) {
    for round in 0u32.. {
        sleep(LOOK).await;
        let Some(office) = office.upgrade() else {
            return;
        };
        // Lines only count as gone when two looks in a row miss them.
        let all = round % 10 < 2;
        let _ = spawn_blocking(move || office.check_questions(all)).await;
    }
}

impl Office {
    /// Whether the project still has what open questions show. Without `all`, only those
    /// that an agent waits with.
    pub(crate) fn check_questions(&self, all: bool) {
        for record in self.records(|record| record.asking.is_some()) {
            let run = &record.run_id;
            let (Some(place), true) = (self.place(&record.project), all || self.works(run)) else {
                continue;
            };
            let (Some(question), Some(asking)) = (&record.question, &record.asking) else {
                continue;
            };
            let (may, about) = (&record.may_change, record.about.as_ref());
            let looked = Copy::open(&*place.project, &self.store, run, may, about)
                .map(|copy| look_again(&copy, question, asking))
                .and_then(|look| {
                    let missing = matches!(look, Look::Gone(_));
                    if self.doubt(run, missing) == missing {
                        self.looked(&record, look)?;
                    }
                    Ok(())
                });
            if let Err(error) = looked {
                tracing::warn!(%error, "could not look after a question");
            }
        }
    }

    fn looked(&self, before: &Record, look: Look) -> Result<()> {
        let run = &before.run_id;
        let _alone = self.alone();
        let mut draft = self.draft(run)?;
        // It may have been answered or taken back since.
        if draft.record.asking.is_none() || draft.record.asked != before.asked {
            return Ok(());
        }
        let Some(question) = &mut draft.record.question else {
            return Ok(());
        };
        let mut told = None;
        match look {
            Look::Holds if question.outdated.is_empty() => return Ok(()),
            Look::Holds => question.outdated.clear(),
            Look::Moved(moved, asking) => {
                *question = *moved;
                question.outdated.clear();
                question.cause = cause(&before.project, question);
                draft.record.asking = Some(asking);
            }
            Look::Gone(gone) if self.works(run) => told = Some(draft.look_again(&gone)),
            Look::Gone(gone) if question.outdated == gone => return Ok(()),
            Look::Gone(gone) => question.outdated = gone,
        }
        self.save(draft, |_, _| Ok(()))?;
        if let Some(told) = told {
            self.tell(run, told);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
