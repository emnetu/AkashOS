//! One POST /api/stream per window. Replace the subscription when the visible
//! set changes, carrying forward each source's last processed cursor.

use serde::{Deserialize, Serialize};

use crate::{
    CheckpointTrouble, CheckpointWork, FileEvent, MachineReading, ProjectId, Remembered, RunCursor,
    RunUpdates, SessionId, TerminalCursor, TerminalEvent, WatchFile,
};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRequest {
    #[serde(default)]
    pub terminals: Vec<TerminalCursor>,
    #[serde(default)]
    pub files: Vec<WatchFile>,
    /// How every place stands.
    #[serde(default)]
    pub world: bool,
    /// Every run at once. Without it, none.
    #[serde(default)]
    pub runs: Option<RunCursor>,
    /// Opt in to the latest reading and, on the first update, the preceding hour.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub machine: bool,
    /// Projects that are being saved or put back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checkpoints: bool,
    /// New automatic saves only. No replay of the person's list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory: bool,
    /// Pull requests of every project. While a window asks for this, AkashOS reads them again
    /// every few minutes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pulls: bool,
}

/// One JSON object per line. Sources advance and end independently.
#[derive(Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum StreamEvent {
    Terminal {
        session_id: SessionId,
        #[serde(flatten)]
        event: TerminalEvent,
    },
    File {
        #[serde(flatten)]
        event: FileEvent,
    },
    /// A place stands differently now. Read `GET /api/world` again. The first one comes at
    /// once, so nothing that happened before the stream began is missed.
    World,
    /// At once, and then whenever something changed.
    Runs(RunUpdates),
    Machine {
        #[serde(flatten)]
        reading: MachineReading,
    },
    /// All of them at once, and then again whenever one moved on. Empty when nothing is
    /// going on.
    Checkpoints {
        works: Vec<CheckpointWork>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        trouble: Vec<CheckpointTrouble>,
    },
    Memory {
        receipt: Remembered,
    },
    /// Every project once at the start, and then whenever something moved on. Read
    /// `POST /api/live/pulls` again when `version` isn't the one the window has.
    Pulls {
        project_id: ProjectId,
        version: u64,
        as_of_ms: Option<i64>,
        looking: bool,
    },
}
