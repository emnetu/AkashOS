//! Where an agent works: its tools and its voice, for one run only.

use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use akash_kernel::Project;
use akash_proto::{QuestionState, RunId, RunState, RunStepKind};
use serde_json::Value;
use tokio::{sync::oneshot, task::spawn_blocking, time::sleep};

use crate::{
    Answer, Error,
    copy::{Copy, No, Trouble},
    given,
    handover::{Finished, Listed, in_its_copy},
    office::{Draft, Office},
    question::used,
    store::Record,
    tools::{Effect, SAID, Then, call, said},
};

/// Tools one run can use. Afterwards an agent can only finish.
const CALLS: u32 = 400;
/// An agent that goes on asking after that isn't going to finish.
const CALLS_TOO_MANY: u32 = 10;
/// What one run can hand to an agent, and so to its provider.
const HANDED_OUT: u64 = 600 << 10;
/// How long an agent may take to return after it finished.
const GRACE: Duration = Duration::from_secs(10);

/// Everything an agent can do in its run. It holds no key, and its copies all act for the
/// same agent: once the run is over, nothing it does counts.
#[derive(Clone)]
pub struct Desk {
    office: Arc<Office>,
    run: RunId,
    project: Arc<dyn Project>,
    stop: Arc<AtomicBool>,
    turn: Arc<tokio::sync::Mutex<()>>,
}

enum Done {
    Answer(Answer),
    Asked(oneshot::Receiver<String>),
}

impl Desk {
    pub(crate) fn new(
        office: Arc<Office>,
        run: RunId,
        project: Arc<dyn Project>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            office,
            run,
            project,
            stop,
            turn: Default::default(),
        }
    }

    /// More of what the agent is saying, as it comes. Untrusted, and shown as its words.
    pub fn saying(&self, piece: &str) {
        self.heard();
        self.office.saying(&self.run, &self.stop, piece);
    }

    /// The agent has everything the tools answered so far. A model has shown that as soon
    /// as its next reply begins. The person then sees that their answer was read.
    pub fn heard(&self) {
        self.office.heard(&self.run, &self.stop);
    }

    /// The end of what it was saying. It becomes a step of the run.
    pub async fn said(&self) {
        self.blocking(|desk| {
            let _alone = desk.office.alone();
            if let Some(draft) = desk.office.draft_by(&desk.run, &desk.stop)
                && let Err(error) = desk.office.save(draft, |_, _| Ok(()))
            {
                desk.broken(&error);
            }
        })
        .await;
    }

    /// What it thought, if its program shows that. It becomes a step of the run.
    pub async fn thought(&self, text: &str) {
        let words = said(text, SAID);
        if words.0.is_empty() {
            return;
        }
        self.blocking(move |desk| {
            let _alone = desk.office.alone();
            let Some(mut draft) = desk.office.draft_by(&desk.run, &desk.stop) else {
                return;
            };
            draft.step(RunStepKind::Thought, "Thought about it.").said = Some(words);
            if let Err(error) = desk.office.save(draft, |_, _| Ok(())) {
                desk.broken(&error);
            }
        })
        .await;
    }

    /// What it was saying broke off and will be said again. Nobody keeps these words.
    pub async fn unsaid(&self) {
        self.blocking(|desk| {
            let _alone = desk.office.alone();
            desk.office.unsaid(&desk.run, &desk.stop);
        })
        .await;
    }

    /// Something about this run that the person has to know, also when it is over by now.
    pub async fn note(&self, what: &'static str) {
        self.blocking(move |desk| {
            let _alone = desk.office.alone();
            // Without a run, they removed it.
            if let Ok(mut draft) = desk.office.draft(&desk.run) {
                draft.step(RunStepKind::Failed, what);
                if let Err(error) = desk.office.save(draft, |_, _| Ok(())) {
                    tracing::error!(%error, what, "a run could not take a note");
                }
            }
        })
        .await;
    }

    /// Uses a tool and waits for what it says, for a question until the person answers.
    /// Calls of one run come one after the other, in whatever way they are made.
    pub async fn call(&self, name: &str, input: Value) -> Answer {
        let _turn = self.turn.lock().await;
        let name = name.to_owned();
        let done = self
            .blocking(move |desk| desk.call_now(&name, &input))
            .await;
        match done {
            Some(Done::Answer(answer)) => answer,
            Some(Done::Asked(answer)) => match answer.await {
                Ok(text) => Answer {
                    text,
                    refused: false,
                    over: false,
                },
                Err(_) => Answer::over(),
            },
            None => Answer::over(),
        }
    }

    /// Goes through the project once and lists what stays out of the copy.
    pub(crate) async fn set_up(&self) -> Result<(), String> {
        self.blocking(|desk| {
            let Ok(record) = desk.office.record(&desk.run) else {
                return;
            };
            let named = given::named(record.about.as_ref(), &record.may_change);
            let looks = &desk.office.looks;
            let kept = looks.at(&*desk.project, &named, &desk.stop);
            let _alone = desk.office.alone();
            let Some(mut draft) = desk.office.draft_by(&desk.run, &desk.stop) else {
                return;
            };
            let mut text = match kept.count {
                0 => "Set up its copy.".into(),
                1 => "Set up its copy. One entry stays out of it.".into(),
                count => format!("Set up its copy. {count} entries stay out of it."),
            };
            if !kept.whole {
                text.push_str(
                    " AkashOS hasn't looked at every file yet, so more can still stay out.",
                );
            }
            draft.step(RunStepKind::Looked, text);
            draft.record.left_out = kept.count;
            let saved = desk.office.save(draft, |write, _| {
                for left in &kept.listed {
                    write.left_out(&desk.run, left)?;
                }
                Ok(())
            });
            if let Err(error) = saved {
                desk.broken(&error);
            }
        })
        .await;
        Ok(())
    }

    /// The agent returned. Nothing happens if its run was over before.
    pub(crate) async fn ended(&self, how: Result<(), String>) {
        self.blocking(move |desk| desk.end(how)).await;
    }

    fn end(&self, how: Result<(), String>) {
        let _alone = self.office.alone();
        let Some(mut draft) = self.office.draft_by(&self.run, &self.stop) else {
            return;
        };
        draft.withdraw("The agent isn't waiting for the answer any more.", None);
        match how {
            Ok(()) => {
                let unheard = draft.unheard();
                let listed = draft.record.listed.take().filter(|_| !unheard);
                if let Some(done) = listed.map(Listed::finished) {
                    let step = "Finished and handed over its work.";
                    let step = draft.step(RunStepKind::Finished, step);
                    step.said = Some(done.report.clone());
                    hand_over(&mut draft, &done);
                } else {
                    draft.step(RunStepKind::Finished, "Ended its work without a report.");
                    let what = in_its_copy(draft.record.changed as usize);
                    let how = match unheard {
                        true => "It ended before it had heard your decision.",
                        false => "It ended without saying that it was finished.",
                    };
                    draft.state(RunState::Ready, format!("{how} {what}"));
                }
            }
            Err(why) => {
                draft.cut_off();
                draft.step(RunStepKind::Failed, why.clone());
                let what = in_its_copy(draft.record.changed as usize);
                draft.state(RunState::Failed, format!("{why} {what}"));
            }
        }
        self.office.close(draft);
    }

    fn broken(&self, error: &Error) {
        tracing::error!(%error, "a run can't go on");
        let office = self.office.clone();
        let desk = self.clone();
        // The caller may hold the lock that ending needs.
        office.runtime.spawn(async move {
            let why = "AkashOS could not store what the agent did.";
            desk.ended(Err(why.into())).await;
        });
    }

    /// `None` when it broke. The run has failed then.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Option<T> {
        let desk = self.clone();
        match spawn_blocking(move || work(&desk)).await {
            Ok(done) => Some(done),
            Err(_) => {
                let desk = self.clone();
                let why = "Something in AkashOS broke while the agent was at work.";
                let _ = spawn_blocking(move || desk.end(Err(why.into()))).await;
                None
            }
        }
    }

    fn call_now(&self, name: &str, input: &Value) -> Done {
        let over = || Done::Answer(Answer::over());
        let Some(before) = self.office.draft_by(&self.run, &self.stop) else {
            return over();
        };
        let effect = match self.effect(name, input, &before.record) {
            Ok(effect) => effect,
            Err(Trouble::No(no)) => (*no).into(),
            Err(Trouble::Broken(error)) => {
                self.broken(&error);
                return over();
            }
        };
        let hands_out = matches!(effect.kind, RunStepKind::Looked | RunStepKind::Read)
            && !matches!(effect.then, Then::Listed(_));
        let handed_out = before.record.handed_out + effect.tell.len() as u64;
        let effect = if hands_out && handed_out > HANDED_OUT {
            No {
                tell: "You have read as much as one run can. Finish with what you know, and say \
                       what you did not look at."
                    .into(),
                step: "Reached the limit of what one run can read.".into(),
                ..No::default()
            }
            .into()
        } else {
            effect
        };
        match self.commit(effect) {
            Ok(done) => done.unwrap_or_else(over),
            Err(error) => {
                self.broken(&error);
                over()
            }
        }
    }

    fn effect(&self, name: &str, input: &Value, record: &Record) -> Result<Effect, Trouble> {
        if record.calls >= CALLS && name != "finish" {
            return Err(No {
                tell: "You have used as many tools as one run can. Use finish now, and say what \
                       is left."
                    .into(),
                step: "Reached the limit of what one run can do.".into(),
                ..No::default()
            }
            .into());
        }
        let (may, about) = (&record.may_change, record.about.as_ref());
        let copy = Copy::open(&*self.project, &self.office.store, &self.run, may, about)?;
        let now_ms = self.office.kernel.now_ms();
        call(&copy, name, input, record, now_ms, &self.stop)
    }

    /// Everything a call did becomes true at once, unless the run ended meanwhile.
    fn commit(&self, effect: Effect) -> crate::Result<Option<Done>> {
        let office = &self.office;
        let _alone = office.alone();
        let Some(mut draft) = office.draft_by(&self.run, &self.stop) else {
            return Ok(None);
        };
        let mut effect = draft.after_news(effect);
        // The list of its changes is the first half of finishing, not a tool it used.
        draft.record.calls += u32::from(!matches!(effect.then, Then::Listed(_)));
        draft.record.handed_out += effect.tell.len() as u64;
        let step = draft.step(effect.kind, &*effect.step);
        step.path = effect.path.clone();
        step.said = effect.said.clone();

        if let Some(changed) = &effect.changed {
            draft.settle();
            for question in draft.record.heard() {
                if let Some(place) = used(question, changed)
                    && let QuestionState::Answered { used, .. } = &mut question.state
                {
                    used.get_or_insert(place);
                }
            }
        }
        draft.add_unheard(&mut effect.tell);
        let refused = matches!(effect.then, Then::Refused);
        let (mut over, mut asked) = (false, false);
        match &effect.then {
            Then::GoOn => {}
            Then::Refused if draft.record.calls > CALLS + CALLS_TOO_MANY => {
                over = true;
                let why = "It used more tools than one run can, and didn't finish.";
                draft.step(RunStepKind::Failed, why);
                let what = in_its_copy(draft.record.changed as usize);
                draft.state(RunState::Failed, format!("{why} {what}"));
            }
            Then::Refused => {}
            Then::Ask(question) => {
                asked = true;
                draft.ask((**question).clone());
            }
            Then::Found(answer, place) => draft.found(answer, place),
            Then::Listed(listed) => draft.record.listed = Some(listed.clone()),
            Then::Finish(done) => {
                over = true;
                draft.settle();
                hand_over(&mut draft, done);
            }
        }
        // Its task would otherwise live on if the agent didn't return.
        let task = office.task_of(&self.run).filter(|_| over);
        office.save(draft, |write, record| effect.store(write, record))?;
        if let Some(task) = task {
            office.runtime.spawn(async move {
                sleep(GRACE).await;
                task.abort();
            });
        }
        if asked {
            return Ok(Some(Done::Asked(office.wait_for_answer(&self.run))));
        }
        Ok(Some(Done::Answer(Answer {
            text: effect.tell,
            refused,
            over,
        })))
    }
}

fn hand_over(draft: &mut Draft, done: &Finished) {
    draft.record.listed = None;
    draft.record.report = Some(done.report.clone());
    draft.record.handed = Some(done.handed.clone());
    draft.state(RunState::Ready, &*done.because);
}
