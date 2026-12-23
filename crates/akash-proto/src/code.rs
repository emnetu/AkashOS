//! Direct requests from the person's editor. Never part of a view plan.

use serde::{Deserialize, Serialize};

use crate::{ProjectFile, ProjectId};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenFile {
    pub project_id: ProjectId,
    pub path: String,
    /// Set only after the person chooses to open this private path.
    #[serde(default)]
    pub allow_private: bool,
}

/// A 409 from save. Do not discard the proposed editor buffer.
#[derive(Serialize, Deserialize)]
pub struct SaveConflict {
    pub message: String,
    pub current: ProjectFile,
    pub proposed: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatePath {
    pub project_id: ProjectId,
    pub path: String,
    #[serde(default)]
    pub directory: bool,
    pub text: Option<String>,
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenamePath {
    pub project_id: ProjectId,
    pub path: String,
    pub to: String,
    #[serde(default)]
    pub directory: bool,
    /// Required for files and forbidden for folders.
    pub revision: Option<String>,
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeletePath {
    pub project_id: ProjectId,
    pub path: String,
    #[serde(default)]
    pub directory: bool,
    /// Only after the person confirms deleting the folder and its contents.
    #[serde(default)]
    pub recursive: bool,
    pub revision: Option<String>,
    #[serde(default)]
    pub allow_private: bool,
}

/// A notification is not permission to send the file's text.
#[derive(Serialize, Deserialize)]
pub struct FileEvent {
    pub project_id: ProjectId,
    pub path: String,
    #[serde(flatten)]
    pub state: FileState,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileState {
    Changed { revision: String },
    Missing,
    Unavailable,
    Ended,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSearch {
    pub project_id: ProjectId,
    pub kind: SearchKind,
    pub query: String,
    #[serde(default)]
    pub include_ignored: bool,
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    Name,
    Text,
    Regex,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchMore {
    pub project_id: ProjectId,
    pub cursor: u64,
}

#[derive(Serialize, Deserialize)]
pub struct SearchPage {
    pub matches: Vec<SearchHit>,
    /// Single-use. Continue even after an empty page while this is present.
    pub cursor: Option<u64>,
    /// Some entries were inaccessible or a resource limit was reached.
    pub partial: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchHit {
    Name {
        path: String,
        private: bool,
        /// Higher scores first, also across pages.
        score: u8,
        /// Zero-based Unicode scalar offsets in the full path.
        positions: Vec<u32>,
    },
    Text {
        path: String,
        /// One-based line and Unicode scalar column in the file.
        line: u32,
        column: u32,
        length: u32,
        snippet: String,
        /// The visible part of the match in the snippet.
        highlight: TextSpan,
    },
}

/// Zero-based, half-open Unicode scalar offsets, not byte indexes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpan {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    /// One-based first lines, including context.
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    /// The terminator is represented separately, including a missing final LF.
    pub text: String,
    pub ending: LineEnding,
    pub changed: Vec<TextSpan>,
    /// The replacement is shown in full, but comparing its words exceeded the limit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub words_omitted: bool,
}

impl DiffLine {
    /// One-based line numbers. A line on both sides is unchanged context.
    pub fn new(
        text: &str,
        ending: LineEnding,
        old_line: Option<u32>,
        new_line: Option<u32>,
    ) -> Self {
        Self {
            kind: match (old_line, new_line) {
                (Some(_), Some(_)) => DiffLineKind::Context,
                (Some(_), None) => DiffLineKind::Removal,
                (None, Some(_)) => DiffLineKind::Addition,
                (None, None) => panic!("A diff line must belong to at least one version"),
            },
            old_line,
            new_line,
            text: text.into(),
            ending,
            changed: Vec::new(),
            words_omitted: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Removal,
    Addition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    Lf,
    CrLf,
    None,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareProject {
    pub project_id: ProjectId,
    pub path: Option<String>,
    pub comparison: Comparison,
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Comparison {
    /// Index to working files.
    Unstaged,
    /// Last commit to index.
    Staged,
    /// Last commit to working files.
    Working,
    /// Full local commit IDs, never revision expressions.
    Commits { from: String, to: String },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProjectDiff {
    pub files: Vec<FileDiff>,
    /// Working files Git excluded within this comparison, independently of `partial`.
    #[serde(default)]
    pub skipped: usize,
    pub partial: bool,
    pub reasons: Vec<DiffIssue>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: DiffKind,
    pub old_executable: Option<bool>,
    pub new_executable: Option<bool>,
    pub hunks: Vec<DiffHunk>,
    pub issue: Option<DiffIssue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Added,
    Deleted,
    Modified,
    /// LF/CRLF changes only. No lines to mark; the comparison is complete.
    LineEndings,
    Renamed,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffIssue {
    /// Request this file separately to see its hunks.
    FileRequired,
    Private,
    Link,
    Submodule,
    Conflict,
    Binary,
    NotUtf8,
    TooLarge,
    Inaccessible,
    ScanLimit,
}

/// First-parent history, starting at HEAD or an inclusive full commit ID.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectHistory {
    pub project_id: ProjectId,
    pub start: Option<String>,
    pub path: Option<String>,
    /// One-based in the working file, or in `start` when supplied.
    pub line: Option<u32>,
    #[serde(default)]
    pub allow_private: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct HistoryPage {
    pub commits: Vec<GitCommit>,
    /// Use all three fields on the next request, even after an empty page.
    pub next: Option<HistoryCursor>,
    /// This working line has changes not yet in a commit.
    pub uncommitted: bool,
    /// The checkout does not contain the earlier history.
    pub shallow: bool,
}

#[derive(Serialize, Deserialize)]
pub struct HistoryCursor {
    pub start: String,
    pub path: Option<String>,
    pub line: Option<u32>,
}

#[derive(Serialize, Deserialize)]
pub struct GitCommit {
    pub id: String,
    pub parent: Option<String>,
    pub author: String,
    pub authored_ms: i64,
    pub message: String,
    /// Location at this commit, before walking further back through edits.
    pub path: Option<String>,
    pub line: Option<u32>,
}

#[derive(Serialize, Deserialize)]
pub struct BranchList {
    pub current: Option<String>,
    pub branches: Vec<GitBranch>,
}

#[derive(Serialize, Deserialize)]
pub struct GitBranch {
    pub name: String,
    pub id: String,
}
