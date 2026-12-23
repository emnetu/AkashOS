//! One POST /api/stream per window. Replace the subscription when the visible
//! set changes, carrying forward each source's last processed cursor.

use serde::{Deserialize, Serialize};

use crate::{
    FileEvent, RunCursor, RunUpdates, SessionId, TerminalCursor, TerminalEvent, WatchFile,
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
}
