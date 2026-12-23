//! The person's tools, not agent tools. A grant lasts for the life of the
//! service. Neither opening a page nor restoring a placement creates a session.

mod checkpoints;
mod files;
mod names;
mod repository;
mod search;
mod terminal;

pub use checkpoints::CheckpointListener;
pub use files::{FileListener, SaveOutcome};
pub use terminal::Listener;

use std::sync::Arc;

use akash_checkpoints::Checkpoints;
use akash_kernel::{Kernel, Project, SharedKernel};
use akash_proto::{DiffHunk, GrantedProject, LiveCatalog, PlaceId, ProjectId};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use tokio::sync::Semaphore;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This project or terminal session has ended.")]
    Ended,
    #[error("The workspace is busy. Try again in a moment.")]
    Busy,
    #[error("The isolated terminal is unavailable for this project.")]
    Terminal,
    #[error(
        "The terminal isn't answering. Run AkashOS again to get it back. Your files stay as they are."
    )]
    TerminalBlocked,
    #[error("Terminal input must contain between 1 and 8192 bytes.")]
    Input,
    #[error("The terminal accepted {written} of {total} bytes. Check the line before typing more.")]
    PartialInput { written: usize, total: usize },
    #[error(
        "The terminal did not confirm how much it accepted. Check the line before typing more."
    )]
    UnconfirmedInput,
    #[error("Choose between 1 and 512 columns and rows.")]
    Size,
    #[error("AkashOS could not assign a workspace id.")]
    Id,
    #[error("That path is not available in this project.")]
    Denied,
    #[error("This name looks private. Choose to open it explicitly.")]
    Private,
    #[error("That file or repository isn't here.")]
    Missing,
    #[error("This file changed elsewhere. Read it again before saving.")]
    Conflict,
    #[error("Something is already at that destination. Choose another name.")]
    NameTaken,
    #[error("This folder isn't empty. Confirm deleting its contents too.")]
    NotEmpty,
    #[error("This folder contains a private, linked, protected or unsupported entry.")]
    FolderBlocked,
    #[error("The project checkpoint didn't cover the whole folder. Nothing was deleted.")]
    FolderNotKept,
    #[error(
        "Deletion stopped. Check what remains. The earlier folder is in the project checkpoint."
    )]
    FolderInterrupted(#[source] std::io::Error),
    #[error(
        "Use a revision for a file and recursive deletion only for a folder. Folders take neither revisions nor text."
    )]
    InvalidEdit,
    #[error("There is no earlier save for this revision.")]
    NoUndo,
    #[error(transparent)]
    Checkpoint(#[from] akash_checkpoints::Error),
    #[error("{}", still_open(project, *open))]
    OpenTerminal { project: String, open: usize },
    #[error("Choose up to 32 different files and their current revisions.")]
    InvalidWatch,
    #[error("This is a binary file, not editable text.")]
    Binary,
    #[error("This text is not encoded as UTF-8.")]
    Encoding,
    #[error("This file is too large to edit. The limit is 256 KiB.")]
    LargeFile,
    #[error("That is too large for this workspace.")]
    Limit,
    #[error("The project could not be read or saved.")]
    Storage,
    #[error("The local repository is damaged or uses an unsupported format.")]
    Repository,
    #[error(
        "This checkout stores Git data separately. Grant its Git folder at startup to use repository tools."
    )]
    GitGrant,
    #[error("Choose a line in a text file to see its history.")]
    HistoryLine,
    #[error("Use a nonempty search of at most 256 bytes and a valid, simple pattern.")]
    Query,
    #[error("This search was replaced or its page has already been read.")]
    Superseded,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<akash_diff::Error> for Error {
    fn from(error: akash_diff::Error) -> Self {
        match error {
            akash_diff::Error::Binary => Self::Binary,
            akash_diff::Error::Limit => Self::Limit,
        }
    }
}

/// The same comparison as [`akash_diff::diff_text`], with workspace errors.
pub fn diff_text(before: &str, after: &str) -> Result<Vec<DiffHunk>> {
    akash_diff::diff_text(before, after).map_err(Error::from)
}

fn still_open(project: &str, open: usize) -> String {
    let (terminals, them) = match open {
        1 => (format!("The terminal in {project} is"), "it"),
        _ => (format!("{open} terminals in {project} are"), "them"),
    };
    format!("{terminals} still open and could change the same files. End {them}, then go back.")
}

pub struct Workspace {
    kernel: SharedKernel,
    projects: Vec<(GrantedProject, Arc<dyn Project>)>,
    terminals: terminal::Sessions,
    workers: Arc<Semaphore>,
    checkpoints: Arc<Checkpoints>,
    /// Turns for what goes through a whole project.
    saving: Arc<Semaphore>,
    watches: Arc<Semaphore>,
    inspecting: Arc<Semaphore>,
    searches: search::Searches,
    names: names::Seen,
}

impl Workspace {
    pub fn new(kernel: SharedKernel) -> Result<Self> {
        let mut projects: Vec<(GrantedProject, Arc<dyn Project>)> = Vec::new();
        for grant in kernel.projects() {
            let id = ProjectId(random_id(kernel.as_ref())?);
            if projects.iter().any(|(p, _)| p.project_id == id) {
                return Err(Error::Id);
            }
            projects.push((
                GrantedProject {
                    project_id: id,
                    place: PlaceId(grant.identity().into()),
                    name: grant.name().into(),
                },
                grant.clone(),
            ));
        }
        Ok(Self {
            checkpoints: Arc::new(Checkpoints::new(kernel.clone())),
            kernel,
            projects,
            terminals: terminal::Sessions::new(),
            workers: Arc::new(Semaphore::new(3)),
            saving: Arc::new(Semaphore::new(2)),
            watches: Arc::new(Semaphore::new(8)),
            inspecting: Arc::new(Semaphore::new(1)),
            searches: search::Searches::new(),
            names: names::Seen::new(),
        })
    }

    /// Share one holder of each project's checkpoint volume with runs and reviews.
    pub fn checkpoints(&self) -> Arc<Checkpoints> {
        self.checkpoints.clone()
    }

    pub fn catalog(&self) -> LiveCatalog {
        LiveCatalog {
            projects: self.projects.iter().map(|(p, _)| p.clone()).collect(),
            terminals: self.terminals.catalog(),
        }
    }

    /// The name of the folder a project lies in.
    pub fn inside(&self, id: &ProjectId) -> Option<&str> {
        self.project(id).ok()?.inside()
    }

    fn project(&self, id: &ProjectId) -> Result<&Arc<dyn Project>> {
        self.projects
            .iter()
            .find(|(p, _)| p.project_id == *id)
            .map(|(_, grant)| grant)
            .ok_or(Error::Ended)
    }
}

fn random_id(kernel: &dyn Kernel) -> Result<String> {
    let mut bytes = [0; 16];
    kernel.fill_random(&mut bytes).map_err(|_| Error::Id)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
