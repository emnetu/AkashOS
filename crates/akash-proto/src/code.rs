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
