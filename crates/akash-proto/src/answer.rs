//! What an answer rests on: things that are known, and the parts that show them.
//!
//! Every figure someone sees is a field of a [`Record`], also one that was worked out from
//! others. A [`Part`] only names records and fields. So nobody, not even a model, can show
//! a value that isn't in a record.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Deed, Person, ProjectId, Unit};

/// The proof of a view's title, which is the sentence that answers the question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    /// The main part first, then at most two that support it. None when the sentence is
    /// enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
    /// Words of the sentence that lead to a record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<Mention>,
    /// What was read for it, and when. There is always something.
    pub from: Vec<Source>,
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
    /// What it belongs to: the run of a step, the project of a place in the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<RecordId>,
    /// Where it leads. The service writes it, never a model.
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
            Value::Time { at_ms, .. } => Some(*at_ms),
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
    /// One thing an agent did.
    Step,
    /// A place in the code where a name stands.
    Hit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldName {
    Project,
    Path,
    Line,
    Code,
    When,
    Until,
    State,
    Did,
    Count,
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
    /// Someone else's own words, an agent's too. Only ever a quotation.
    Said {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// A name, a path or a line of a file, exactly as it stands there.
    Code(String),
    Number {
        value: f64,
        unit: Unit,
        /// It is an estimate, and lies between these two.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        between: Option<[f64; 2]>,
    },
    Time {
        at_ms: i64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        whole_day: bool,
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
        Self::Time {
            at_ms,
            whole_day: false,
        }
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
    /// What its grains and lines stand for: "One grain is one thing an agent did".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Its rows, lanes or threads, in this order. The records that belong to one of them
    /// are its grains.
    pub rows: Vec<RecordId>,
    /// What it shows of each row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldName>,
    /// From when to when, for everything that lies along a day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<[i64; 2]>,
    /// What it would have been, had enough been known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<Shows>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    /// Rows with columns. Every other part can fall back to it.
    Table,
    /// One lane for everyone who did something, with their grains when it happened.
    Lanes,
    /// One thing, and a thread to everything it touches.
    Connects,
}

/// "line 12 of src/board.rs", exactly as these words stand in the sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub words: String,
    pub record: RecordId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Completes "Read at 08:57 from …": "300 steps of 9 agents".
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
