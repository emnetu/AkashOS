//! Off until the person opts in, including to automatic noticing. No screen
//! capture or activity log. The trusted window distinguishes typed submissions
//! from pastes; the service cannot prove physical keystrokes. A provider can
//! select a submitted line, never write a memory or supply its words.
//! Secret detection can miss things. Forgetting removes the record and its undo
//! history, not exported files, backups or words already sent to a provider.
//! A planned key change needs the old key; losing it is not a rotation.

use serde::{Deserialize, Serialize};

use crate::{ItemId, Offer, PlaceId};

/// Answers cite the few memories sent, chosen locally. That does not prove a
/// model relied on any one of them or that an ambiguous question matched.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MemoryId(pub String);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryConsent {
    pub enabled: bool,
}

/// Also the response to an attempt to save without consent. It carries no draft.
#[derive(Serialize, Deserialize)]
pub struct MemoryStatus {
    pub enabled: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer: Option<Offer>,
}

/// A missing field must never turn a project's memory into a general one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Project(PlaceId),
    Everywhere,
}

/// Only on a submitted ask. The window marks the whole line pasted if any
/// of it came from elsewhere. Missing context never means typed or global.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskMemory {
    pub input: MemoryInput,
    pub scope: MemoryScope,
    #[serde(default)]
    pub related: Vec<ItemId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryInput {
    Typed,
    Pasted,
}

/// The person's words. A correction replaces the same id, not a second entry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remember {
    /// One line, at most 280 characters.
    pub sentence: String,
    pub scope: MemoryScope,
    #[serde(default)]
    pub related: Vec<ItemId>,
    /// When present, the next read at or after this time retires all revisions.
    pub expires_ms: Option<i64>,
}

/// Supplied by the service. An imported guess must stay a guess.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum MemorySource {
    RememberThis,
    Correction,
    /// A guess until confirmed. Exactly the submitted line, not a paraphrase.
    Noticed {
        words: String,
    },
    ConfirmedGuess,
    Import {
        guessed: bool,
    },
}

impl MemorySource {
    pub fn guessed(&self) -> bool {
        matches!(self, Self::Noticed { .. } | Self::Import { guessed: true })
    }
}

/// Confirms an existing guess. No new words or changes of scope.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmGuess {
    pub id: MemoryId,
}

/// Plain JSON for the person to read, search or export. Not a model instruction.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Memory {
    pub id: MemoryId,
    pub at_ms: i64,
    pub source: MemorySource,
    pub fact: Remember,
}

/// "Remembered: ..." and the sequence for `POST /api/history/{seq}/undo`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Remembered {
    pub memory: Memory,
    pub message: String,
    pub undo: u64,
}

/// Neither an absent id nor an empty request can mean "everything".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Forget {
    One(MemoryId),
    All,
}

/// The target and revision from the offer the person accepted.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmForget {
    pub target: Forget,
    pub seen: String,
}

/// The person's own list, not what a model receives. Empty lists everything.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MemoryQuery {
    pub words: String,
    pub scope: Option<MemoryScope>,
}
