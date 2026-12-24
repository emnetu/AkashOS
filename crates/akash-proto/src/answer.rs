//! What an answer rests on: things that are known, and the parts that show them.
//!
//! Every figure someone sees is a field of a [`Record`], also one that was worked out from
//! others. A [`Part`] only names records and fields. So nobody, not even a model, can show
//! a value that isn't in a record.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Deed, Person, ProjectId, RunId, Unit};

/// The most an answer can hold. The service checks it before it sends one, and the window
/// before it draws one. Whatever is beyond is counted, not listed.
pub const MAX_PARTS: usize = 3;
pub const MAX_RECORDS: usize = 2_000;
/// Of one part.
pub const MAX_ROWS: usize = 200;
pub const MAX_FIELDS: usize = 6;
/// Letters of a title, and of every other sentence AkashOS writes.
pub const MAX_SENTENCE: usize = 240;
pub const MAX_NAME: usize = 300;
/// Letters of a single value.
pub const MAX_VALUE: usize = 1_000;
/// Lines of a file in a single value.
pub const MAX_LINES: usize = 5;
/// Bytes of all names and values together.
pub const MAX_TEXT: usize = 256 * 1024;

/// The proof of a view's title, which is the sentence that answers the question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    /// Only a local needs check that found nothing. The live flag can retire this
    /// status when a need arrives. Other empty answers never set it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_needs: bool,
    /// The main part first, then at most two that support it. None when the sentence is
    /// enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
    /// Words of the sentence that lead to a record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<Mention>,
    /// What was read for it, and when. Nothing only when there are no records either.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Source>,
    /// Somebody else gave the answer, such as an agent. These are their words, paragraph by
    /// paragraph. The first stands as a quotation where the title would. The title is only
    /// the question then, and nothing in it leads anywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reply: Vec<RecordId>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecordId(pub String);

/// One thing that is known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: RecordId,
    pub kind: RecordKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<FieldName, Field>,
    /// What it belongs to: the project of a commit, or of a file that was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<RecordId>,
    /// Where it leads: only ever something to look at. The service writes it, never a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<Deed>,
}

impl Record {
    pub fn new(id: impl Into<String>, kind: RecordKind, name: impl Into<String>) -> Self {
        Self {
            id: RecordId(id.into()),
            kind,
            name: name.into(),
            fields: BTreeMap::new(),
            of: None,
            opens: None,
        }
    }

    pub fn with(mut self, name: FieldName, value: Value) -> Self {
        self.fields.insert(name, Field::Known(value));
        self
    }

    pub fn without(mut self, name: FieldName, why: impl Into<String>) -> Self {
        let why = why.into();
        self.fields.insert(name, Field::Missing { why });
        self
    }

    pub fn of(mut self, whole: &RecordId) -> Self {
        self.of = Some(whole.clone());
        self
    }

    pub fn opens(mut self, deed: Deed) -> Self {
        self.opens = Some(deed);
        self
    }

    pub fn known(&self, name: FieldName) -> Option<&Value> {
        match self.fields.get(&name)? {
            Field::Known(value) => Some(value),
            Field::Missing { .. } => None,
        }
    }

    pub fn time(&self, name: FieldName) -> Option<i64> {
        match self.known(name)? {
            Value::Time { at_ms } => Some(*at_ms),
            _ => None,
        }
    }

    pub fn number(&self, name: FieldName) -> Option<f64> {
        match self.known(name)? {
            Value::Number { value, .. } => Some(*value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Project,
    /// A file that was saved.
    Edit,
    Commit,
    /// An agent at work on one task.
    Run,
    /// Something that takes the computer's time and memory, or all of it together.
    Load,
    /// A paragraph of what somebody else answered.
    Reply,
    /// Something they found out, with the line that shows it. Without one it's a guess.
    Finding,
    /// Something they couldn't find out.
    Unanswered,
    /// Something the person has: a message, a task, an appointment.
    Item,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldName {
    Project,
    Path,
    Line,
    Code,
    When,
    By,
    /// What someone asked for, in their own words.
    Task,
    State,
    Did,
    /// How many files it changed.
    Files,
    Processor,
    Memory,
    /// Somebody else's own words, and in `Why` the reason they give.
    Says,
    Why,
    Took,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Known(Value),
    /// Not known, and why. Never a zero and never a dash.
    Missing {
        why: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// Written by AkashOS.
    Words(String),
    /// Someone else's own words, an agent's too. Only ever a quotation: never a title, a
    /// label or a button.
    Said {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// A line of a file. It is a quotation too.
    Code(String),
    /// Lines of a file that follow each other, with the number of the first. They stand below
    /// each other as they do there, also the empty ones.
    Lines {
        from: u32,
        lines: Vec<String>,
    },
    /// Where a file is in its project.
    Path(String),
    Number {
        value: f64,
        unit: Unit,
        /// It is an estimate, and lies between these two.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        between: Option<[f64; 2]>,
    },
    /// "7.2 of 16 GB".
    Bytes {
        used: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<u64>,
    },
    Time {
        at_ms: i64,
    },
    /// How long something took.
    Span {
        ms: u64,
    },
    Person(Person),
    State(Mark),
}

impl Value {
    pub fn count(of: usize) -> Self {
        Self::Number {
            value: of as f64,
            unit: Unit::Count,
            between: None,
        }
    }

    pub fn at(at_ms: i64) -> Self {
        Self::Time { at_ms }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Done,
    Now,
    Next,
    /// It waits for the person.
    You,
    Failed,
    Stopped,
    Unknown,
}

/// One way to show records. It holds no value of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub shows: Shows,
    /// Its own sentence. The main part's is the title of the view and isn't said twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub says: Option<String>,
    /// Its rows, in this order.
    pub rows: Vec<RecordId>,
    /// What it shows of each row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldName>,
}

/// Only what the window can draw. A new form is added together with its drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    /// Rows with columns.
    Table,
    /// Somebody else's words, one below the other, each with the line of code that shows it.
    Quotes,
}

/// "line 12 of src/board.rs", exactly as these words stand in the sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub words: String,
    pub record: RecordId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Completes "Read at 08:57 from …": "3 agents".
    pub says: String,
    pub read_ms: i64,
}

/// What someone was at when they asked, so that "this" means something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "snake_case", deny_unknown_fields)]
pub enum Beside {
    Line {
        project: ProjectId,
        path: String,
        line: u32,
        /// The word at the caret, or the one that is selected.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

/// The name of the view with what an agent answered when it finished with this step. It's the
/// same however often somebody asks for it.
pub fn reply_id(run: &RunId, step: u32) -> String {
    format!("reply-{}-{step}", run.0)
}
