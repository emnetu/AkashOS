//! One agent of the day, as things happen to it.

use akash_proto::{
    MessageId, MessageState, Run, RunChange, RunMessage, RunRead, RunState, RunStep, RunStepKind,
    RunStuck, Said,
};

use crate::day::{
    clock::Clock,
    events::{Step, What},
};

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
            cursor: 0,
        }
    }

    /// The step it is at, or the last one when it isn't at any.
    pub fn last(&self) -> &RunStep {
        let running = self.running.and_then(|place| self.steps.get(place));
        running.or(self.steps.last()).unwrap_or(&self.run.last)
    }

    pub fn apply(&mut self, what: &What, at_ms: i64, clock: &Clock) {
        match what {
            What::Begins => {}
            What::Hears {
                id,
                from,
                sent,
                text,
            } => self.messages.push(RunMessage {
                message_id: MessageId(id.clone()),
                from: from.clone(),
                at_ms: clock.real(*sent),
                text: text.clone(),
                state: MessageState::Queued,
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
        }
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
        // It draws and writes to others beside what it is at.
        let writes = step.kind == RunStepKind::Said && step.run.is_some();
        if step.running {
            self.running = Some(self.steps.len());
        } else if step.makes.is_empty() && !writes {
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
