//! What changed, who changed it, and the way back.
//!
//! A change to an item, a pin or a [`RecordedSetting`] and its entry here are saved in one
//! step, so there is never one without the other. An undo is a change like any other: it
//! gets an entry, and it can be undone. It never overwrites anything newer.

use serde::{Deserialize, Serialize};

use crate::{Item, ItemId, ItemKind, MemoryId, Placement, RunId, Settings};

/// How long a change can be undone, and how long a deleted thing stays in the bin.
pub const HISTORY_DAYS: i64 = 30;
/// When the history needs more room than this, its oldest changes leave early.
pub const HISTORY_BYTES: u64 = 64 << 20;

/// Who made a change. Filled in by the service: a request has no room for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "who", rename_all = "snake_case")]
pub enum Actor {
    /// In the window.
    Person,
    /// A program in a terminal. The person may have started it, but it isn't them.
    Terminal,
    Agent {
        run: RunId,
    },
    AkashOs,
}

impl Actor {
    pub fn who(&self) -> Who {
        match self {
            Self::Person => Who::Person,
            Self::Terminal => Who::Terminal,
            Self::Agent { .. } => Who::Agent,
            Self::AkashOs => Who::AkashOs,
        }
    }
}

/// An [`Actor`] without the details, to ask only for what they did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Person,
    Terminal,
    Agent,
    AkashOs,
}

/// The settings that have a history. Who answers requests isn't one of them, so no undo
/// sends anything to a provider again that the person disconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedSetting {
    Name,
    Appearance,
    Theme,
    Motion,
    TextSize,
    CodeSize,
    WrapLines,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum HistoryTarget {
    Item { id: ItemId, kind: ItemKind },
    Pin { id: String },
    Setting { setting: RecordedSetting },
    Memory { id: MemoryId },
}

/// Something that was changed, once. `DELETE /api/item/{id}` answers with one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastChange {
    /// For `POST /api/history/{seq}/undo`. Goes up with every change and is never reused.
    pub seq: u64,
    pub at_ms: i64,
    pub by: Actor,
    /// "Deleted Lease draft". One line, without who did it.
    pub sentence: String,
    /// "Lease draft", exactly as in the sentence, so it can be set apart there. `None` for
    /// settings and for what has no name.
    pub name: Option<String>,
    pub target: HistoryTarget,
    /// Whether an undo would go through now. It won't after a newer change to the same thing.
    pub can_undo: bool,
    /// Why it can't be undone. `None` exactly when it can.
    pub since: Option<Since>,
    /// Whether it took its thing away: deleted an item or unpinned something.
    pub removed: bool,
    /// The change that this one took back, or the undo of one. However often a change goes
    /// back and forth, it's always the change itself that is undone.
    pub undoes: Option<u64>,
    /// Set while what was deleted or unpinned is still gone: until when it is kept, unless the
    /// history is full before.
    pub bin_until_ms: Option<i64>,
}

/// What became of a thing after a change to it, so that the change can't be undone any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Since {
    /// The change was taken back.
    Undone {
        at_ms: i64,
        /// The undo, for as long as that can be undone itself: then the change is in effect
        /// again.
        by: Option<u64>,
    },
    /// Something newer happened to the thing.
    Changed {
        /// `None` if that has no entry in the history.
        at_ms: Option<i64>,
        /// Whether that took the thing away.
        removed: bool,
    },
}

/// `GET /api/history?bin=true&by=agent&words=lease&before=120&limit=20`, all of them optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistoryQuery {
    /// Only items that were deleted and are still gone.
    pub bin: bool,
    /// Leaves out undos, because the changes they took back say so themselves. In the bin
    /// they stay: what was deleted, brought back and deleted again is in there by an undo.
    pub without_undos: bool,
    pub by: Option<Who>,
    /// Only changes whose sentence contains each of these words. A part of a word is enough.
    pub words: String,
    /// [`History::next`] of the page before this one.
    pub before: Option<u64>,
    /// 0 means the default of 50. At most 200.
    pub limit: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// The newest first.
    pub entries: Vec<HistoryEntry>,
    /// `None` on the last page.
    pub next: Option<u64>,
    /// Set when the history was full and older changes had to leave early. Everything after
    /// this moment is still there, some of what came before is not.
    pub complete_after_ms: Option<i64>,
}

/// Checkpoints of project files and agents' runs will join the list as kinds of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HistoryEntry {
    Change(PastChange),
}

/// A thing as it is or was, ready to be shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum HistoryVersion {
    Item {
        item: Item,
    },
    Pin {
        placement: Placement,
    },
    /// All settings as they are now, except for the one in question.
    Settings {
        settings: Settings,
    },
    /// Neither a sentence nor a key belongs in the history.
    Memory {
        id: MemoryId,
    },
}

/// `POST /api/history/{seq}/undo`. A refusal is an answer, not an error. A `None` below
/// means there is or was no such thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum UndoOutcome {
    Done {
        /// The undo itself. To undo that, use its number.
        change: PastChange,
        /// What was undone, as the history shows it from now on.
        undone: PastChange,
        /// `None` also for a pin with nothing left to show. The canvas leaves it out as
        /// well, until what it shows is back.
        now: Option<HistoryVersion>,
    },
    /// Something newer happened, so everything stayed as it is. When both versions are the
    /// same, the thing already is what it was before the change.
    ChangedSince {
        now: Option<HistoryVersion>,
        before: Option<HistoryVersion>,
    },
}
