//! One POST /api/stream per window. Replace the subscription when the visible
//! set changes, carrying forward each source's last processed cursor.

use serde::{Deserialize, Serialize};

use crate::{MachineReading, SessionId, TerminalCursor, TerminalEvent};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRequest {
    /// Opt in to the latest reading and, on the first update, the preceding hour.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub machine: bool,
    #[serde(default)]
    pub terminals: Vec<TerminalCursor>,
}

/// One JSON object per line. Sources advance and end independently.
#[derive(Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum StreamEvent {
    Machine {
        #[serde(flatten)]
        reading: MachineReading,
    },
    Terminal {
        session_id: SessionId,
        #[serde(flatten)]
        event: TerminalEvent,
    },
}
