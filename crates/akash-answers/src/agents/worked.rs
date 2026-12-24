//! How an agent's work on one task stands, and what it did for it.

use std::ops::Range;

use akash_proto::{
    Deed, FieldName, Mark, MayChange, Record, RecordKind, Run, RunAgent, RunState, RunStep,
    RunStepKind, Value,
};

use crate::name;

/// How much of a task a row has room for.
const TASK: usize = 240;

/// An agent at work on one task, and all it did for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Worked {
    pub run: Run,
    pub steps: Vec<RunStep>,
}

/// How a task stands, with what concerns the person most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    Asks,
    Changed,
    Failed,
    Stopped,
    Answered,
    Works,
    Idle,
    /// To the agent that started it.
    Reported,
    Done,
}

impl Stands {
    fn mark(self) -> Mark {
        match self {
            Self::Asks | Self::Changed => Mark::You,
            Self::Works => Mark::Now,
            Self::Failed => Mark::Failed,
            Self::Stopped => Mark::Stopped,
            Self::Answered | Self::Idle | Self::Reported | Self::Done => Mark::Done,
        }
    }

    /// "One needs you", "two need you".
    pub fn said(self, one: bool) -> &'static str {
        match (self, one) {
            (Self::Asks, true) => "needs you",
            (Self::Asks, false) => "need you",
            (Self::Changed, true) => "is ready to review",
            (Self::Changed, false) => "are ready to review",
            (Self::Failed, _) => "failed",
            (Self::Stopped, true) => "was stopped",
            (Self::Stopped, false) => "were stopped",
            (Self::Answered, true) => "has answered you",
            (Self::Answered, false) => "have answered you",
            (Self::Works, true) => "is at work",
            (Self::Works, false) => "are at work",
            (Self::Idle, _) => "changed nothing",
            (Self::Reported, true) => "has reported to its agent",
            (Self::Reported, false) => "have reported to their agent",
            (Self::Done, true) => "is done",
            (Self::Done, false) => "are done",
        }
    }
}

impl Worked {
    pub fn stands(&self) -> Stands {
        match self.run.state {
            RunState::NeedsYou => Stands::Asks,
            RunState::Ready if self.run.changed > 0 => Stands::Changed,
            RunState::Ready if self.run.may_change == MayChange::Nothing => Stands::Answered,
            RunState::Ready => Stands::Idle,
            RunState::Working => Stands::Works,
            RunState::Reported if self.run.under.is_some() => Stands::Reported,
            RunState::Reported | RunState::Applied => Stands::Done,
            RunState::Stopped => Stands::Stopped,
            RunState::Failed => Stands::Failed,
        }
    }

    /// No model took part in it, so nothing may count it as an agent.
    pub fn is_practice(&self) -> bool {
        self.run.by == RunAgent::Practice
    }

    /// When it did something itself. What the person did with its work isn't part of that.
    pub fn at_work(&self) -> impl Iterator<Item = i64> {
        use RunStepKind::{Answered, Applied, Resumed, Stopped, Undone};
        let persons = [Answered, Applied, Resumed, Stopped, Undone];
        let own = self.steps.iter();
        own.filter(move |step| !persons.contains(&step.kind))
            .map(|step| step.at_ms)
    }

    pub fn worked_in(&self, span: &Range<i64>, now_ms: i64) -> bool {
        let thinks = self.run.state == RunState::Working && span.contains(&now_ms);
        thinks || self.at_work().any(|at| span.contains(&at))
    }

    /// Somebody still has to do something about it, or wants to know.
    pub fn is_open(&self, today: &Range<i64>) -> bool {
        match self.stands() {
            Stands::Asks | Stands::Changed | Stands::Failed | Stands::Works => true,
            Stands::Answered | Stands::Idle => !self.run.seen,
            Stands::Stopped => today.contains(&self.run.since_ms),
            Stands::Reported | Stands::Done => false,
        }
    }

    fn did(&self) -> String {
        match self.stands() {
            Stands::Asks => "Waits for your answer".into(),
            Stands::Changed if self.run.changed == 1 => "1 file to review".into(),
            Stands::Changed => format!("{} files to review", self.run.changed),
            Stands::Failed => "Failed".into(),
            Stands::Stopped => "Stopped".into(),
            Stands::Answered => "Answered your question".into(),
            Stands::Works => "At work".into(),
            Stands::Idle => "Changed nothing".into(),
            Stands::Reported => "Reported to its agent".into(),
            Stands::Done if self.run.state == RunState::Applied => "In your project".into(),
            Stands::Done => "Done".into(),
        }
    }

    pub fn record(&self) -> Record {
        let run = &self.run;
        let called = match self.is_practice() {
            true => name(&format!("Practice run {}", run.name), "Practice run"),
            false => name(&run.name, "An agent"),
        };
        let task = Value::Said {
            text: akash_cards::in_one_line(&run.task, TASK),
            by: None,
        };
        let project = name(&run.project, "A project");
        Record::new(format!("run-{}", run.run_id.0), RecordKind::Run, called)
            .with(FieldName::Task, task)
            .with(FieldName::Project, Value::Words(project))
            .with(FieldName::State, Value::State(self.stands().mark()))
            .with(FieldName::Did, Value::Words(self.did()))
            .with(FieldName::Files, Value::count(run.changed as usize))
            .with(FieldName::When, Value::at(run.since_ms))
            .opens(Deed::ReviewRun {
                run: run.run_id.clone(),
            })
    }
}
