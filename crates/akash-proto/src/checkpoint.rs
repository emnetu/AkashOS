//! Earlier versions of a project's files.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ProjectId;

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

/// One way back. With a [`ProjectRef`](crate::ProjectRef), `POST /api/live/checkpoints`
/// answers with all of them, the newest first, and `POST /api/live/checkpoints/save` makes
/// one of the whole project, by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: CheckpointId,
    pub at_ms: i64,
    /// One line that says what was about to happen.
    pub note: String,
    pub covers: Covers,
    /// The person made or kept it, so it stays until they say otherwise, see
    /// [`KeepCheckpoint`]. All others go when room is needed, the oldest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// Someone looked at earlier versions, and nothing has followed from it so far.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_look: bool,
    /// Older ones than this had to go, to make room. At most one says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub older_gone: bool,
    /// Going back from here was interrupted, so the project can be a mixture of both. Offer
    /// to finish it, to come back here, and to leave it like that. The last one is
    /// `POST /api/live/checkpoints/dismiss` with a [`ProjectRef`](crate::ProjectRef).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<Interrupted>,
}

/// `POST /api/live/checkpoints/keep` sets [`Checkpoint::by_hand`]. Without it, a checkpoint
/// goes like all others, but not before room is needed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepCheckpoint {
    pub project_id: ProjectId,
    pub checkpoint: CheckpointId,
    pub keep: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interrupted {
    pub to: CheckpointId,
    pub scope: RestoreScope,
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

/// A project that is being saved or put back right now, at most one for each project. When
/// it is done or failed, it is gone from the stream, and whoever asked for it has the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointWork {
    pub project_id: ProjectId,
    pub doing: CheckpointDoing,
    /// How many files are saved so far, or have come back, changed back or gone away.
    pub files: u64,
    /// How many there are in all. Missing while they are being counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    /// How much of the work is done. It also moves within a large file, when `files` doesn't.
    pub percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointDoing {
    /// Other projects have their turn first.
    Waiting,
    /// What is there now. Lists and going back begin with it too.
    Saving,
    GoingBack {
        to: CheckpointId,
    },
}

/// A project that couldn't be saved as a whole the last time, so what changed since the
/// newest checkpoint has no way back. It is gone from the stream when a save works again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointTrouble {
    pub project_id: ProjectId,
    pub at_ms: i64,
    /// A sentence that says why.
    pub message: String,
}

/// How much of a project goes back to a checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreScope {
    /// All files the checkpoint covers. Commits made since stay, and Git shows the
    /// difference as changes. A Git folder that is missing comes back too.
    Files,
    /// Also undoes commits, branches and stashes made since.
    FilesAndHistory,
    File {
        path: String,
    },
}

/// `POST /api/live/checkpoints/preview` answers with a [`RestorePreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRestore {
    pub project_id: ProjectId,
    pub to: CheckpointId,
    pub scope: RestoreScope,
}

/// `POST /api/live/checkpoints/restore` answers with [`Restored`], or with 409 and a sentence
/// while a terminal of this project is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreProject {
    pub project_id: ProjectId,
    pub to: CheckpointId,
    pub scope: RestoreScope,
    /// [`RestorePreview::seen`] of the lists the person said yes to.
    pub seen: CheckpointId,
}

/// What going back would do. Nothing has changed yet, so show all of it and ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePreview {
    /// What is there now, as it was when these lists were made. Goes along with the answer,
    /// so that nothing happens that wasn't shown here.
    pub seen: CheckpointId,
    pub comes_back: RestoreList,
    pub changes_back: RestoreList,
    pub goes_away: RestoreList,
    /// These can't go back. At most the first 1,000 of them.
    pub blocked: Vec<RestoreSkipped>,
    pub blocked_count: u64,
    /// What one of the two sides doesn't hold. All of it stays as it is, and only what is
    /// [`NotSavedWhy::Changing`] can come back, where nothing is any more. At most the first
    /// 1,000 of them.
    pub not_covered: Vec<NotSaved>,
    pub not_covered_count: u64,
    /// There are other commits, branches or stashes than back then. Offer
    /// [`RestoreScope::FilesAndHistory`].
    pub history_changed: bool,
    /// Hardly any file is in both, so this folder can hold another project by now. Ask
    /// about that first.
    pub other_project: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreList {
    /// At most the first 1,000 of them.
    pub entries: Vec<RestoreEntry>,
    pub entries_count: u64,
    /// All files in all of them.
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreEntry {
    /// Ends with `/` when it is a whole folder. What Git stores is always one entry.
    pub path: String,
    /// 1 for a file, and 0 for an empty folder.
    pub files: u64,
}

/// What going back did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restored {
    /// What was there right before. Going back to it undoes this.
    pub undo: CheckpointId,
    /// How many files came back, changed back or went away.
    pub files: u64,
    /// These stayed as they were. At most the first 1,000 of them.
    pub skipped: Vec<RestoreSkipped>,
    pub skipped_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreSkipped {
    pub path: String,
    pub why: RestoreSkippedWhy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreSkippedWhy {
    /// Somebody changed it after the lists were made, so theirs stays.
    Changed,
    /// What is in its place now couldn't be saved, and nobody could undo its loss.
    InTheWay,
    /// AkashOS may not change it, or a program is using it.
    Failed,
    /// What was saved of it can't be read any more.
    Damaged,
}
