//! Live placements are references, never instructions. Restoring the canvas
//! cannot start a shell, select a project, supply input or contact a website.

use serde::{Deserialize, Serialize};

use crate::{DevServer, PlaceId, Video, WebPage};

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
    DevServer(DevServer),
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
    /// Preserve the presence or absence of a final newline instead of following the draft.
    #[serde(default)]
    pub keep_final_newline: bool,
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
    /// Working files excluded by Git's assume-unchanged or skip-worktree flags.
    #[serde(default)]
    pub skipped: usize,
    /// The inspection was incomplete for reasons other than Git's exclusions.
    pub partial: bool,
}

/// Shared by the project heading, its standing and the comparison.
pub fn git_skipped(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("Git was told to leave out 1 file".into()),
        n => Some(format!("Git was told to leave out {n} files")),
    }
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
///
/// The first terminal of a project opens when all of the project is saved, so the answer can
/// take a while. [`StreamEvent::Checkpoints`](crate::StreamEvent::Checkpoints) says how far
/// that is. The answer is 424 when the project can't be saved.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalOpen {
    pub project_id: ProjectId,
    pub size: TerminalSize,
    /// Opens it at once and saves the project meanwhile. Only for a person who was told that
    /// there is no way back from what happens in it until that is done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without_checkpoint: bool,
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

/// HTTP 408 on a short write. Offsets count UTF-8 bytes, not characters.
/// Never retry the whole input: its prefix may already have taken effect.
#[derive(Serialize, Deserialize)]
pub struct PartialInput {
    pub written: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalCursor {
    pub session_id: SessionId,
    #[serde(default)]
    pub after: u64,
}
