//! Earlier versions of a project's files.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Files of one project as they were at one moment. It also says which project, stays the
/// same after a restart and is never used twice.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CheckpointId(pub String);

impl fmt::Display for CheckpointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
