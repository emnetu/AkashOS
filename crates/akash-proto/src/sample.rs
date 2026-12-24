//! The sample day: invented projects with many agents at work in them, for whoever wants to see
//! AkashOS without a project, an account or a model. It is only there when the service was
//! started for it, and nothing real stands beside it.

use serde::{Deserialize, Serialize};

/// While this is set, everything in the window is invented, and the window has to say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleDay {
    /// When the person was away last, as the day tells it.
    pub away: Option<Away>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Away {
    pub left_ms: i64,
    pub came_ms: i64,
}
