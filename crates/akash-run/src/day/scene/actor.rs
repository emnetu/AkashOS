//! One agent of the day, as things happen to it.

use akash_proto::{
    MessageId, MessageState, QuestionState, Run, RunChange, RunMessage, RunRead, RunReply,
    RunState, RunStep, RunStepKind, RunStuck, Said,
};

use crate::{
    day::{
        clock::Clock,
        events::{Step, What},
        pulls::Change,
    },
    question::choice_of,
};

#[derive(Clone)]
pub struct Actor {
    /// What it counts and lists is worked out when somebody looks.
    pub run: Run,
    pub steps: Vec<RunStep>,
    pub read: Vec<RunRead>,
    pub changed: Vec<RunChange>,
    /// All of them, the oldest first.
    pub messages: Vec<RunMessage>,
    /// The step it is at, as its place in `steps`.
    running: Option<usize>,
    /// What it takes up again when it goes on.
    paused: Option<(Option<RunStuck>, Option<RunStep>)>,
    /// The scene's cursor at its last change.
    pub cursor: u64,
}

impl Actor {
    pub fn new(run: Run) -> Self {
        Self {
            steps: vec![run.last.clone()],
            run,
            read: Vec::new(),
            changed: Vec::new(),
            messages: Vec::new(),
            running: None,
            paused: None,
            cursor: 0,
        }
    }

    /// The step it is at, or the last one when it isn't at any.
    pub fn last(&self) -> &RunStep {
        let last = self.is_at().or(self.steps.last());
        last.unwrap_or(&self.run.last)
    }

    pub fn is_at(&self) -> Option<&RunStep> {
        self.running.and_then(|place| self.steps.get(place))
    }

    /// What it hasn't read yet, the oldest first.
    pub fn waiting(&self) -> Vec<RunMessage> {
        let waits = |message: &&RunMessage| message.state == MessageState::Queued;
        self.messages.iter().filter(waits).cloned().collect()
    }

    pub fn apply(&mut self, what: &What, at_ms: i64, clock: &Clock) {
        match what {
            What::Begins | What::Listens | What::Rests { .. } => {}
            What::Hears {
                id,
                from,
                sent,
                text,
                ..
            } => self.messages.push(RunMessage {
                message_id: MessageId(id.clone()),
                from: from.clone(),
                at_ms: sent.map_or(at_ms, |sent| clock.real(sent)),
                text: text.clone(),
                state: MessageState::Queued,
                pull: None,
            }),
            What::Reads { id } => self.message(id, |_| MessageState::Read { at_ms }),
            What::Answers { id, answer } => self.message(id, |before| MessageState::Answered {
                read_ms: match before {
                    MessageState::Read { at_ms } => *at_ms,
                    _ => at_ms,
                },
                at_ms,
                answer: Said(answer.clone()),
            }),
            What::Works { because } => {
                self.stands(RunState::Working, because, at_ms);
                self.run.report = None;
                self.run.seen = false;
            }
            What::Does(step) => self.does(step, at_ms),
            What::Shows(text) => {
                let running = self.running.and_then(|place| self.steps.get_mut(place));
                if let Some(step) = running {
                    step.shows = Some(text.clone());
                }
            }
            What::Tells(text) => self.run.summary = Some(Said(text.clone())),
            What::Asks => {
                let because = "It asked you something and waits for the answer.";
                self.stands(RunState::NeedsYou, because, at_ms);
            }
            What::Stuck { since, why, same } => {
                self.run.stuck = Some(RunStuck {
                    since_ms: clock.real(*since),
                    why: why.clone(),
                    same: same.clone(),
                });
            }
            What::Ends {
                because,
                report,
                seen,
            } => {
                self.stands(RunState::Reported, because, at_ms);
                self.run.report = report.clone().map(Said);
                self.run.seen = *seen;
            }
            What::Decided { answer, seen } => self.decided(answer, seen, at_ms),
            What::Learns => {
                let question = self.run.question.as_mut();
                if let Some(QuestionState::Answered { read_ms, .. }) =
                    question.map(|question| &mut question.state)
                {
                    *read_ms = Some(at_ms);
                    if self.run.state == RunState::Working {
                        self.run.because = "It has your answer and goes on.".into();
                    }
                }
            }
            What::Stops { text, because } => {
                self.withdraws(at_ms);
                self.paused = Some((self.run.stuck.take(), self.is_at().cloned()));
                self.does(&Step::new(RunStepKind::Stopped, text), at_ms);
                self.stands(RunState::Stopped, because, at_ms);
            }
            What::GoesOn { text } => {
                self.does(&Step::new(RunStepKind::Resumed, text), at_ms);
                self.stands(RunState::Working, "It goes on from where it was.", at_ms);
                self.run.report = None;
                self.run.seen = false;
                let (stuck, step) = self.paused.take().unwrap_or_default();
                self.run.stuck = stuck;
                if let Some(step) = step {
                    self.running = Some(self.steps.len());
                    let seq = self.steps.len() as u32 + 1;
                    self.steps.push(RunStep { seq, at_ms, ..step });
                }
            }
            What::Seen => self.run.seen = true,
            What::Forgets { id } => self.messages.retain(|message| message.message_id.0 != *id),
            What::Pull { number, change } => {
                if let Change::SentBack { message, .. } = change {
                    let mut messages = self.messages.iter_mut();
                    let about = messages.find(|it| it.message_id.0 == *message);
                    about.into_iter().for_each(|it| it.pull = Some(*number));
                }
            }
        }
    }

    fn decided(&mut self, answer: &RunReply, seen: &str, at_ms: i64) {
        let text = match answer {
            RunReply::Agent => "You left it to the agent, so its first answer counts.",
            _ => "You chose this answer.",
        };
        let mut step = Step::new(RunStepKind::Answered, text);
        if let Some(question) = &mut self.run.question {
            let chosen = choice_of(answer).and_then(|choice| question.choices.get(choice));
            step.said = chosen.map(|choice| choice.answer.0.clone());
            question.state = QuestionState::Answered {
                at_ms,
                answer: answer.clone(),
                read_ms: None,
                used: None,
                seen: Some(seen.into()),
            };
        }
        self.does(&step, at_ms);
        self.stands(RunState::Working, "It hasn't read your answer yet.", at_ms);
    }

    /// Nobody waits for an answer any more when it is stopped.
    fn withdraws(&mut self, at_ms: i64) {
        let open = |state: &QuestionState| matches!(state, QuestionState::Open);
        let question = self.run.question.as_mut();
        let Some(question) = question.filter(|question| open(&question.state)) else {
            return;
        };
        let why = "You stopped the agent.";
        question.state = QuestionState::Withdrawn {
            at_ms,
            why: why.into(),
            path: None,
        };
        let text = format!("Took its question back. {why}");
        self.does(&Step::new(RunStepKind::Withdrawn, text), at_ms);
    }

    fn stands(&mut self, state: RunState, because: &str, at_ms: i64) {
        self.run.state = state;
        self.run.because = because.into();
        self.run.since_ms = at_ms;
        self.run.stuck = None;
        if state != RunState::Working {
            self.running = None;
        }
    }

    fn message(&mut self, id: &str, state: impl Fn(&MessageState) -> MessageState) {
        let mut messages = self.messages.iter_mut();
        if let Some(message) = messages.find(|message| message.message_id.0 == id) {
            message.state = state(&message.state);
        }
    }

    fn does(&mut self, step: &Step, at_ms: i64) {
        // It draws, reads its messages and writes to others beside what it is at.
        let beside = match step.kind {
            RunStepKind::Told => true,
            RunStepKind::Said => step.run.is_some(),
            _ => !step.makes.is_empty(),
        };
        if step.running {
            self.running = Some(self.steps.len());
        } else if !beside {
            self.running = None;
        }
        if step.kind == RunStepKind::Read
            && let Some(path) = &step.path
            && !self.read.iter().any(|read| read.path == *path)
        {
            self.read.push(RunRead {
                path: path.clone(),
                at_ms,
                in_part: false,
            });
        }
        for change in &step.writes {
            if !self.changed.iter().any(|it| it.path == change.path) {
                self.changed.push(change.clone());
            }
        }
        let seq = self.steps.len() as u32 + 1;
        self.steps.push(step.at(seq, at_ms));
    }
}

impl Step {
    pub fn at(&self, seq: u32, at_ms: i64) -> RunStep {
        RunStep {
            seq,
            at_ms,
            kind: self.kind,
            text: self.text.clone(),
            path: self.path.clone(),
            said: self.said.clone().map(Said),
            run: self.run.clone(),
            shows: self.shows.clone(),
        }
    }
}
