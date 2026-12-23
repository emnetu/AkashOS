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

/// One way back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: CheckpointId,
    pub at_ms: i64,
    /// One line that says what was about to happen.
    pub note: String,
    pub covers: Covers,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Covers {
    /// Only what was about to change.
    Files { paths: Vec<String> },
    /// All of the project, with its hidden files and its Git history.
    Project {
        files: u64,
        bytes: u64,
        /// Always show this: there is no way back to what is in here. At most the first
        /// 1,000 of them.
        not_saved: Vec<NotSaved>,
        not_saved_count: u64,
    },
}

/// A file or a folder that is missing in a checkpoint of a whole project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotSaved {
    /// With names as they can be shown, which isn't always how they are.
    pub path: String,
    pub why: NotSavedWhy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotSavedWhy {
    /// Installed packages, which can be installed again.
    Packages,
    /// The folder says itself that it only holds what can be made again.
    Cache,
    /// Over 100 MB.
    TooLarge,
    /// AkashOS may not read it, or it is on another disk.
    Unreadable,
    /// Neither a file nor a folder nor a link.
    Special,
    /// Git was in the middle of something, and this only says so.
    Busy,
    /// It was saved, but it kept changing meanwhile. So it can be a mixture of two versions.
    Changing,
}
