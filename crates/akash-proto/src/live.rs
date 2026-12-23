//! Live placements are references, never instructions. Restoring the canvas
//! cannot start a shell, select a project, supply input or contact a website.

use serde::{Deserialize, Serialize};

use crate::{PlaceId, Video, WebPage};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

/// One reference per kind. Missing references are ended, never a request
/// to create or reopen something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Live {
    Terminal { session_id: SessionId },
    Code { project_id: ProjectId },
    Repository { project_id: ProjectId },
    Video(Video),
    WebPage(WebPage),
}

/// The active ids at boot, independent of the pins that reference them.
/// An empty catalog is the default. No host paths or terminal output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveCatalog {
    pub projects: Vec<GrantedProject>,
    pub terminals: Vec<TerminalSession>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantedProject {
    pub project_id: ProjectId,
    /// The same project after a restart, when it has a new `project_id`.
    pub place: PlaceId,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRef {
    pub project_id: ProjectId,
}

/// A slash-separated path in the selected project. The empty path is its root.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectPath {
    pub project_id: ProjectId,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub name: String,
    pub directory: bool,
    #[serde(default)]
    pub private: bool,
    /// A display name only, not a path to open (e.g. Git metadata or a link).
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub link: bool,
    pub reason: Option<String>,
    /// Byte length of a regular file, not a directory or link.
    pub size: Option<u64>,
    /// None for non-repositories or when a safe comparison wasn't possible.
    pub changed: Option<bool>,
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
    pub project_id: ProjectId,
    pub path: String,
    pub revision: String,
    pub text: String,
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRevision {
    pub project_id: ProjectId,
    pub path: String,
    pub revision: String,
    #[serde(default)]
    pub allow_private: bool,
}

pub type WatchFile = FileRevision;

/// `POST /api/live/repository`. No remote URL, account or author information.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    /// `None` for a detached HEAD.
    pub branch: Option<String>,
    pub changes: Vec<Change>,
    pub commits: Vec<RecentCommit>,
    /// Some tracked files were not safe or small enough to compare.
    pub partial: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
}

/// `POST /api/live/terminal/open` is the only operation that can create a
/// session. It takes a granted project, never a program or a command.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalOpen {
    pub project_id: ProjectId,
    pub size: TerminalSize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSession {
    pub project_id: ProjectId,
    pub session_id: SessionId,
    pub size: TerminalSize,
}

/// `POST /api/live/terminal/resize`. Dimensions are terminal cells, not pixels.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalResize {
    pub session_id: SessionId,
    pub size: TerminalSize,
}

/// `POST /api/live/terminal/close`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalClose {
    pub session_id: SessionId,
}

/// `POST /api/live/terminal/input`. Only the person's keystrokes. A placement,
/// an item, a drill and a view plan cannot carry this operation.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalInput {
    pub session_id: SessionId,
    pub input: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalCursor {
    pub session_id: SessionId,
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
    /// The next byte is not contiguous. Reset the decoder and terminal parser.
    Gap,
    /// Standard padded base64 of PTY text and allowed screen-control bytes.
    /// The service removes control strings and terminal queries before replay.
    /// Feed decoded bytes to one streaming terminal parser, not per-frame UTF-8.
    Output {
        bytes_b64: String,
    },
    Resized {
        size: TerminalSize,
    },
    Ended,
}
