//! Direct requests from the person's editor. Never part of a view plan.

use serde::{Deserialize, Serialize};

use crate::ProjectId;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenFile {
    pub project_id: ProjectId,
    pub path: String,
    /// Set only after the person chooses to open this private path.
    #[serde(default)]
    pub allow_private: bool,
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
