//! Live placements are references, never instructions. Restoring the canvas
//! cannot start a shell, select a project or supply input to a running session.

use serde::{Deserialize, Serialize};

use crate::Placement;

/// `GET /api/canvas?live=true` or `Boot<CanvasPlacement>`. Without the opt-in
/// the service sends only the original [`Placement`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CanvasPlacement {
    View(Placement),
    Live(LivePlacement),
}

impl CanvasPlacement {
    pub fn id(&self) -> &str {
        match self {
            Self::View(p) => &p.id,
            Self::Live(p) => &p.id,
        }
    }

    pub fn z(&self) -> i32 {
        match self {
            Self::View(p) => p.z,
            Self::Live(p) => p.z,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivePlacement {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub z: i32,
    pub live: LiveKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveKind {
    Terminal,
    Code,
    Repository,
}

/// A slash-separated path in the selected project. The empty path is its root.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectPath {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub name: String,
    pub directory: bool,
}

/// `POST /api/live/read`. Save and watch use the revision returned here.
#[derive(Clone, Serialize, Deserialize)]
pub struct ProjectFile {
    pub text: String,
    pub revision: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveFile {
    pub path: String,
    pub revision: String,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchFile {
    pub path: String,
    pub revision: String,
}

/// `POST /api/live/repository`. No remote URL, account or author information.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    /// `None` for a detached HEAD.
    pub branch: Option<String>,
    pub changes: Vec<Change>,
    pub commits: Vec<RecentCommit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub staged: Option<ChangeKind>,
    pub unstaged: Option<ChangeKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Untracked,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentCommit {
    pub id: String,
    pub subject: String,
}

/// Deliberately not part of a placement, an item, a drill or a view plan.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalInput {
    pub input: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalCursor {
    #[serde(default)]
    pub after: u64,
}

/// `POST /api/live/terminal/stream`: newline-delimited events. Reconnect
/// after the last sequence number, or from zero for all retained scrollback.
#[derive(Clone, Serialize, Deserialize)]
pub struct TerminalEvent {
    pub seq: u64,
    #[serde(flatten)]
    pub event: TerminalOutput,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalOutput {
    Gap,
    Running,
    Output { text: String },
    Finished { status: i32 },
    Stopped { message: String },
}
