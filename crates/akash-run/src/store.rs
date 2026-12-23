//! What a run keeps, and how it stays kept: one `redb` database on a volume of its own.

use std::collections::BTreeMap;

use akash_kernel::Volume;
use akash_proto::{
    CheckpointId, LeftOut, LeftOutWhy, MayChange, PracticeStep, QuestionId, RunAbout, RunAgent,
    RunChangeKind, RunId, RunQuestion, RunState, RunStep, Said,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use redb::{ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition, WriteTransaction};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::{
    Error, Result,
    blocks::{Data, ended_like},
    copy::Changed,
    handover::{Handed, Listed},
    question::Asking,
    reopening::Reopening,
};

const RUNS: TableDefinition<&str, &[u8]> = TableDefinition::new("runs");
const STEPS: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("steps");
const CHANGES: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("changes");
const READS: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("reads");
const LEFT_OUT: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("left_out");
/// Whole versions of files. `true` is the one the agent started from, `false` its own.
const TEXTS: TableDefinition<(&str, &str, bool), &[u8]> = TableDefinition::new("texts");
const NUMBERS: TableDefinition<&str, u64> = TableDefinition::new("numbers");
/// By the project's own lasting name.
const RULES: TableDefinition<&str, &[u8]> = TableDefinition::new("rules");

/// One version of a file, by its contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum Side {
    Missing,
    File {
        digest: String,
        bytes: u64,
        #[serde(default)]
        executable: bool,
    },
}

impl Side {
    pub fn of(data: &[u8], executable: bool) -> Self {
        Self::File {
            digest: digest(data),
            bytes: data.len() as u64,
            executable,
        }
    }

    pub fn digest(&self) -> Option<&str> {
        match self {
            Self::Missing => None,
            Self::File { digest, .. } => Some(digest),
        }
    }

    pub fn bytes(&self) -> u64 {
        match self {
            Self::Missing => 0,
            Self::File { bytes, .. } => *bytes,
        }
    }

    /// The execute bit is the person's and never part of what an agent changes.
    pub fn same(&self, other: &Self) -> bool {
        self.digest() == other.digest()
    }
}

pub(crate) fn digest(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(data))
}

/// The same for a text however its lines end. An agent never sees that, and a checkout
/// can change it.
pub(crate) fn digest_of_text(data: &[u8]) -> String {
    match std::str::from_utf8(data) {
        Ok(text) if text.contains("\r\n") => digest(text.replace("\r\n", "\n").as_bytes()),
        _ => digest(data),
    }
}

/// The same for equal values.
pub(crate) fn digest_of(value: &impl Serialize) -> String {
    digest(&serde_json::to_vec(value).unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    /// What the project had when the agent first changed this file.
    pub start: Side,
    pub agent: Side,
}

impl Change {
    pub fn kind(&self) -> RunChangeKind {
        match (&self.start, &self.agent) {
            (Side::Missing, _) => RunChangeKind::Added,
            (_, Side::Missing) => RunChangeKind::Deleted,
            _ => RunChangeKind::Modified,
        }
    }
}

/// A file the agent changed. `None` is a file that isn't there.
pub(crate) struct Versions {
    pub change: Change,
    pub start: Option<Vec<u8>>,
    pub agent: Option<Vec<u8>>,
}

impl Versions {
    /// Gives both the line ends the file has now.
    pub fn end_like(&mut self, now: Data) {
        for version in [&mut self.start, &mut self.agent] {
            if let Some(other) = ended_like(version.as_deref(), now) {
                *version = Some(other);
            }
        }
    }
}

/// What the agent has seen of a file. A version is a [`digest_of_text`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mark {
    /// When it last received text from this file.
    pub at_ms: i64,
    /// Got lines of it by searching.
    pub found: bool,
    /// Got lines of it by reading.
    pub read: bool,
    /// The version it knows from the first line to the last.
    pub knows: Option<String>,
    /// How many lines of which version it has read without a gap.
    pub so_far: Option<(String, u32)>,
    /// The project's version when it last read from it. Searching doesn't count.
    pub in_project: Option<String>,
}

impl Mark {
    pub fn received(&self) -> bool {
        self.found || self.read
    }
}

/// An answer from the person, as the agent hears it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Told {
    pub question: QuestionId,
    pub asked: String,
    pub answer: String,
    /// The agent has heard it. Until then it comes with the next thing the agent hears.
    pub sent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub run_id: RunId,
    #[serde(default)]
    pub name: String,
    /// The project's own lasting name. Its [`ProjectId`](akash_proto::ProjectId) is new after every start.
    pub project: String,
    pub project_name: String,
    pub task: String,
    #[serde(default)]
    pub about: Option<RunAbout>,
    /// The project had other lines there when it started.
    #[serde(default)]
    pub unsaved: bool,
    #[serde(default)]
    pub may_change: MayChange,
    /// The person's rules for every agent in the project, as this one got them.
    #[serde(default)]
    pub rules: Vec<String>,
    /// Files it wanted to change and may not.
    #[serde(default)]
    pub wanted: Vec<String>,
    pub by: RunAgent,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub script: Vec<PracticeStep>,
    pub state: RunState,
    pub since_ms: i64,
    pub because: String,
    /// A restart stopped it, not the person.
    #[serde(default)]
    pub cut_off: bool,
    pub started_ms: i64,
    pub question: Option<RunQuestion>,
    /// Those before it that found their own answer, the oldest first.
    #[serde(default)]
    pub earlier: Vec<RunQuestion>,
    /// Only while the question is open.
    #[serde(default)]
    pub asking: Option<Asking>,
    /// What the person decided, the latest last.
    #[serde(default)]
    pub answers: Vec<Told>,
    pub report: Option<Said>,
    /// The person has opened what it handed over.
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    pub listed: Option<Listed>,
    #[serde(default)]
    pub handed: Option<Handed>,
    pub last: RunStep,
    pub steps: u32,
    pub read: u32,
    pub changed: u32,
    pub left_out: u32,
    /// Questions so far. The next one gets this number as its id.
    pub asked: u32,
    pub calls: u32,
    /// Bytes of project text the agent has received.
    pub handed_out: u64,
    pub applied: Option<Applied>,
}

impl Record {
    /// The person wanted nothing of its result.
    pub fn closed(&self) -> bool {
        self.state == RunState::Stopped && self.report.is_some()
    }
}

/// What was written into the project, and where the earlier versions are.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Applied {
    pub checkpoint: CheckpointId,
    pub files: Vec<AppliedFile>,
    /// Folders that weren't there before, the outer ones first.
    pub folders: Vec<String>,
    /// `false` while files are written, in either direction.
    pub complete: bool,
    /// How the run stood before, for when it is undone.
    pub was: RunState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AppliedFile {
    pub path: String,
    pub before: Side,
    pub after: Side,
    /// The places of this file that went in, counted from 0 within the file.
    pub blocks: Vec<usize>,
}

pub(crate) struct Store {
    db: Reopening,
}

impl Store {
    pub fn open(volume: Box<dyn Volume>) -> Result<Self> {
        let store = Self {
            db: Reopening::new(volume)?,
        };
        store.write(|write| {
            write.0.open_table(RUNS).map_err(broken)?;
            write.0.open_table(STEPS).map_err(broken)?;
            write.0.open_table(CHANGES).map_err(broken)?;
            write.0.open_table(READS).map_err(broken)?;
            write.0.open_table(LEFT_OUT).map_err(broken)?;
            write.0.open_table(TEXTS).map_err(broken)?;
            write.0.open_table(NUMBERS).map_err(broken)?;
            write.0.open_table(RULES).map_err(broken)?;
            Ok(())
        })?;
        Ok(store)
    }

    /// Runs `work` as one change: afterwards all of it is on disk, or none of it. `work` must
    /// not come back to the store.
    pub fn write<T>(&self, work: impl FnOnce(&Write) -> Result<T>) -> Result<T> {
        let db = self.db.get()?;
        let write = Write(db.begin_write().map_err(broken)?);
        let done = work(&write)?;
        write.0.commit().map_err(broken)?;
        Ok(done)
    }

    fn read(&self) -> Result<ReadTransaction> {
        self.db.get()?.begin_read().map_err(broken)
    }

    /// One run that can't be read must not keep the others from the person.
    pub fn runs(&self) -> Result<Vec<Record>> {
        let read = self.read()?;
        let runs = read.open_table(RUNS).map_err(broken)?;
        let mut found = Vec::new();
        for entry in runs.iter().map_err(broken)? {
            let (_, bytes) = entry.map_err(broken)?;
            match serde_json::from_slice(bytes.value()) {
                Ok(record) => found.push(record),
                Err(_) => tracing::warn!("a stored run could not be read and was left out"),
            }
        }
        Ok(found)
    }

    pub fn number(&self, name: &str) -> Result<u64> {
        let read = self.read()?;
        let numbers = read.open_table(NUMBERS).map_err(broken)?;
        let found = numbers.get(name).map_err(broken)?;
        Ok(found.map_or(0, |number| number.value()))
    }

    pub fn rules(&self, project: &str) -> Result<Vec<String>> {
        let read = self.read()?;
        let rules = read.open_table(RULES).map_err(broken)?;
        let found = rules.get(project).map_err(broken)?;
        found.map_or(Ok(Vec::new()), |rules| parse(rules.value()))
    }

    pub fn steps(&self, run: &RunId) -> Result<Vec<RunStep>> {
        let read = self.read()?;
        let steps = read.open_table(STEPS).map_err(broken)?;
        steps
            .range((run.0.as_str(), 0)..=(run.0.as_str(), u32::MAX))
            .map_err(broken)?
            .map(|entry| parse(entry.map_err(broken)?.1.value()))
            .collect()
    }

    pub fn changes(&self, run: &RunId) -> Result<BTreeMap<String, Change>> {
        self.below(CHANGES, run)
    }

    pub fn marks(&self, run: &RunId) -> Result<BTreeMap<String, Mark>> {
        self.below(READS, run)
    }

    pub fn left_out(&self, run: &RunId) -> Result<Vec<LeftOut>> {
        let found: BTreeMap<String, LeftOutWhy> = self.below(LEFT_OUT, run)?;
        let listed = found.into_iter().map(|(path, why)| LeftOut { path, why });
        Ok(listed.collect())
    }

    pub fn mark(&self, run: &RunId, path: &str) -> Result<Mark> {
        let read = self.read()?;
        let marks = read.open_table(READS).map_err(broken)?;
        let found = marks.get((run.0.as_str(), path)).map_err(broken)?;
        found.map_or(Ok(Mark::default()), |mark| parse(mark.value()))
    }

    /// The version the agent started from, or its own.
    pub fn text(&self, run: &RunId, path: &str, start: bool) -> Result<Vec<u8>> {
        let read = self.read()?;
        let texts = read.open_table(TEXTS).map_err(broken)?;
        let found = texts.get((run.0.as_str(), path, start)).map_err(broken)?;
        let found = found.ok_or_else(|| broken("a stored version of a file is missing"))?;
        Ok(found.value().to_vec())
    }

    /// `None` when the agent didn't change this file.
    pub fn versions(&self, run: &RunId, path: &str) -> Result<Option<Versions>> {
        let read = self.read()?;
        let changes = read.open_table(CHANGES).map_err(broken)?;
        let Some(change) = changes.get((run.0.as_str(), path)).map_err(broken)? else {
            return Ok(None);
        };
        let texts = read.open_table(TEXTS).map_err(broken)?;
        let text = |start: bool| -> Result<Option<Vec<u8>>> {
            let found = texts.get((run.0.as_str(), path, start)).map_err(broken)?;
            Ok(found.map(|text| text.value().to_vec()))
        };
        Ok(Some(Versions {
            change: parse(change.value())?,
            start: text(true)?,
            agent: text(false)?,
        }))
    }

    fn below<T: DeserializeOwned>(
        &self,
        table: TableDefinition<(&str, &str), &[u8]>,
        run: &RunId,
    ) -> Result<BTreeMap<String, T>> {
        let read = self.read()?;
        let table = read.open_table(table).map_err(broken)?;
        let mut found = BTreeMap::new();
        for entry in table.range((run.0.as_str(), "")..).map_err(broken)? {
            let (key, value) = entry.map_err(broken)?;
            let (of, path) = key.value();
            if of != run.0 {
                break;
            }
            found.insert(path.to_owned(), parse(value.value())?);
        }
        Ok(found)
    }
}

/// A change in progress. Dropping it without finishing leaves the store as it was.
pub(crate) struct Write(WriteTransaction);

impl Write {
    pub fn run(&self, record: &Record) -> Result<()> {
        let mut runs = self.0.open_table(RUNS).map_err(broken)?;
        runs.insert(record.run_id.0.as_str(), bytes(record)?.as_slice())
            .map_err(broken)?;
        Ok(())
    }

    pub fn number(&self, name: &str, value: u64) -> Result<()> {
        let mut numbers = self.0.open_table(NUMBERS).map_err(broken)?;
        numbers.insert(name, value).map_err(broken)?;
        Ok(())
    }

    pub fn rules(&self, project: &str, rules: &[String]) -> Result<()> {
        let mut table = self.0.open_table(RULES).map_err(broken)?;
        let rules = bytes(&rules)?;
        table.insert(project, rules.as_slice()).map_err(broken)?;
        Ok(())
    }

    pub fn step(&self, run: &RunId, step: &RunStep) -> Result<()> {
        let mut steps = self.0.open_table(STEPS).map_err(broken)?;
        steps
            .insert((run.0.as_str(), step.seq), bytes(step)?.as_slice())
            .map_err(broken)?;
        Ok(())
    }

    /// `true` when the agent receives text from this file for the first time.
    pub fn mark(&self, run: &RunId, path: &str, mark: &Mark) -> Result<bool> {
        let before: Option<Mark> = self.put(READS, run, path, mark)?;
        Ok(mark.received() && !before.is_some_and(|before| before.received()))
    }

    /// A new conversation doesn't know what the one before had read.
    pub fn forget_known(&self, run: &RunId) -> Result<()> {
        let mut marks = self.0.open_table(READS).map_err(broken)?;
        let mut forgotten = Vec::new();
        let range = (run.0.as_str(), "")..=(run.0.as_str(), LAST);
        for entry in marks.range(range).map_err(broken)? {
            let (key, mark) = entry.map_err(broken)?;
            let mark = Mark {
                knows: None,
                so_far: None,
                ..parse(mark.value())?
            };
            forgotten.push((key.value().1.to_owned(), bytes(&mark)?));
        }
        for (path, mark) in forgotten {
            marks
                .insert((run.0.as_str(), path.as_str()), mark.as_slice())
                .map_err(broken)?;
        }
        Ok(())
    }

    /// `true` when it wasn't listed yet.
    pub fn left_out(&self, run: &RunId, left: &LeftOut) -> Result<bool> {
        let before: Option<LeftOutWhy> = self.put(LEFT_OUT, run, &left.path, &left.why)?;
        Ok(before.is_none())
    }

    pub fn change(&self, run: &RunId, changed: &Changed) -> Result<()> {
        let key = (run.0.as_str(), changed.path.as_str());
        let (start, own) = ((key.0, key.1, true), (key.0, key.1, false));
        let mut texts = self.0.open_table(TEXTS).map_err(broken)?;
        let Some(change) = &changed.change else {
            let mut changes = self.0.open_table(CHANGES).map_err(broken)?;
            changes.remove(key).map_err(broken)?;
            texts.remove(start).map_err(broken)?;
            texts.remove(own).map_err(broken)?;
            return Ok(());
        };
        self.put(CHANGES, run, &changed.path, change)?;
        if let Some(was) = changed.was.as_deref().filter(|_| changed.first) {
            texts.insert(start, was).map_err(broken)?;
        }
        match changed.now.as_deref() {
            Some(now) => texts.insert(own, now).map_err(broken)?,
            None => texts.remove(own).map_err(broken)?,
        };
        Ok(())
    }

    pub fn remove(&self, run: &RunId) -> Result<()> {
        let id = run.0.as_str();
        let mut runs = self.0.open_table(RUNS).map_err(broken)?;
        runs.remove(id).map_err(broken)?;
        let mut steps = self.0.open_table(STEPS).map_err(broken)?;
        steps
            .retain_in((id, 0)..=(id, u32::MAX), |_, _| false)
            .map_err(broken)?;
        for table in [CHANGES, READS, LEFT_OUT] {
            let mut table = self.0.open_table(table).map_err(broken)?;
            table
                .retain_in((id, "")..=(id, LAST), |_, _| false)
                .map_err(broken)?;
        }
        let mut texts = self.0.open_table(TEXTS).map_err(broken)?;
        texts
            .retain_in((id, "", false)..=(id, LAST, true), |_, _| false)
            .map_err(broken)
    }

    /// Answers with what was there before.
    fn put<T: Serialize + DeserializeOwned>(
        &self,
        table: TableDefinition<(&str, &str), &[u8]>,
        run: &RunId,
        path: &str,
        value: &T,
    ) -> Result<Option<T>> {
        let mut table = self.0.open_table(table).map_err(broken)?;
        let before = table
            .insert((run.0.as_str(), path), bytes(value)?.as_slice())
            .map_err(broken)?;
        before.map(|before| parse(before.value())).transpose()
    }
}

/// Sorts behind every path.
const LAST: &str = "\u{10ffff}";

fn bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(broken)
}

/// The reason would repeat what is stored, so it stays out of the error.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| broken("a stored entry could not be read"))
}

fn broken(error: impl std::fmt::Display) -> Error {
    Error::Store(error.to_string())
}
