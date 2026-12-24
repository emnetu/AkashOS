//! Which questions AkashOS answers from its own records. What someone means by their words is
//! found out in `akash_agent::about`.

use crate::Day;

/// What a question is about, when it isn't about mail, notes, tasks and the like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// "Where did I stop yesterday?"
    Stopped(Day),
    /// "What did the agents do last night?" Without a day: "What are the agents doing?"
    Agents(Option<Day>),
    /// "What needs me?" and, only for somebody and no thing, "Who is waiting for me?"
    Needs { who: bool },
    /// "Why is my computer slow?"
    Computer,
    /// "Where is this name used?" Without a name it's the one at the caret.
    Uses(Option<String>),
    /// "Which test failed?" It is surely about this, and nothing AkashOS keeps answers it.
    Unseen(Subject),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// This computer and what runs on it.
    Computer,
    /// What the person did, and what builds and tests said.
    Work,
    Agents,
    /// A project as it is: its files, its history.
    Project,
}
