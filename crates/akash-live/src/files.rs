mod watch;

pub use watch::FileListener;

use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use akash_kernel::{Project, private_project_path};
use akash_proto::{
    CreatePath, DeletePath, FileRevision, OpenFile, ProjectEntry, ProjectFile, ProjectId,
    ProjectPath, RenamePath, SaveConflict, SaveFile, WatchFile,
};
use sha2::{Digest, Sha256};

use crate::{Error, Result, Workspace};

pub(crate) const MAX_TEXT: usize = 256 * 1024;

pub enum SaveOutcome {
    Saved(ProjectFile),
    Conflict(SaveConflict),
}

/// Called on a blocking worker. A failed checkpoint must prevent the write.
pub trait SaveCheckpoints: Send + Sync {
    fn remember(
        &self,
        project: &dyn Project,
        path: &str,
        previous: &str,
        next_revision: &str,
    ) -> Result<()>;
    fn previous(&self, project: &dyn Project, path: &str, revision: &str) -> Result<String>;
}

// Until a persistent store is attached, keep at most 64 versions (16 MiB).
// The revision already binds the grant, path and replacement bytes.
#[derive(Default)]
pub(super) struct RecentSaves(Mutex<VecDeque<(String, String)>>);

impl SaveCheckpoints for RecentSaves {
    fn remember(
        &self,
        _: &dyn Project,
        _: &str,
        previous: &str,
        next_revision: &str,
    ) -> Result<()> {
        let mut saves = self.0.lock().map_err(|_| Error::Storage)?;
        saves.push_front((next_revision.into(), previous.into()));
        saves.truncate(64);
        Ok(())
    }

    fn previous(&self, _: &dyn Project, _: &str, revision: &str) -> Result<String> {
        self.0
            .lock()
            .map_err(|_| Error::Storage)?
            .iter()
            .find(|(key, _)| key == revision)
            .map(|(_, text)| text.clone())
            .ok_or(Error::NoUndo)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidInput => Self::Denied,
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Self::Missing,
            io::ErrorKind::AlreadyExists => Self::Conflict,
            io::ErrorKind::DirectoryNotEmpty => Self::NotEmpty,
            io::ErrorKind::FileTooLarge => Self::Limit,
            _ => Self::Storage,
        }
    }
}

impl Workspace {
    pub fn with_checkpoints(mut self, checkpoints: Arc<dyn SaveCheckpoints>) -> Self {
        self.checkpoints = checkpoints;
        self
    }

    /// An abandoned request must not free the slot while its I/O is still running.
    pub(super) async fn work<T: Send + 'static>(
        &self,
        id: ProjectId,
        f: impl FnOnce(&dyn Project, &ProjectId) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let project = self.project(&id)?.clone();
        let slot = self
            .workers
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Busy)?;
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            f(project.as_ref(), &id)
        })
        .await
        .map_err(|_| Error::Storage)?
    }

    pub async fn list(&self, request: ProjectPath) -> Result<Vec<ProjectEntry>> {
        let inspecting = self.inspecting.clone();
        self.work(request.project_id, move |project, _| {
            let mut entries: Vec<_> = project
                .browse(&request.path)?
                .into_iter()
                .map(|e| ProjectEntry {
                    reason: if e.link {
                        Some("Links cannot be opened from a project.".into())
                    } else if e.name.eq_ignore_ascii_case(".git") {
                        Some("Git metadata is not available in the editor.".into())
                    } else if e.blocked {
                        Some("This name or file type cannot be opened safely.".into())
                    } else {
                        None
                    },
                    name: e.name,
                    directory: e.directory,
                    private: e.private,
                    blocked: e.blocked,
                    size: e.size,
                    link: e.link,
                    changed: None,
                })
                .collect();
            if let Ok(_slot) = inspecting.try_acquire()
                && let Err(error) =
                    crate::repository::mark_changes(project, &request.path, &mut entries)
                && !matches!(error, Error::Missing)
            {
                tracing::debug!(%error, "Git decorations unavailable for project listing");
            }
            Ok(entries)
        })
        .await
    }

    pub async fn read(&self, request: OpenFile) -> Result<ProjectFile> {
        self.work(request.project_id, move |project, id| {
            read_file(project, id, &request.path, request.allow_private)
        })
        .await
    }

    pub async fn save(&self, request: SaveFile) -> Result<SaveOutcome> {
        self.write(
            FileRevision {
                project_id: request.project_id,
                path: request.path,
                revision: request.revision,
                allow_private: request.allow_private,
            },
            Some(request.text),
        )
        .await
    }

    pub async fn undo_save(&self, request: FileRevision) -> Result<SaveOutcome> {
        self.write(request, None).await
    }

    async fn write(&self, request: FileRevision, proposed: Option<String>) -> Result<SaveOutcome> {
        let checkpoints = self.checkpoints.clone();
        self.work(request.project_id, move |project, id| {
            let path = &request.path;
            let read = || read_file(project, id, path, request.allow_private);
            let current = read()?;
            let text = if let Some(text) = proposed {
                validate_text(&text)?;
                if current.revision != request.revision {
                    return Ok(conflict(current, text));
                }
                keep_endings(&current.text, text)?
            } else {
                if current.revision != request.revision {
                    return Err(Error::Conflict);
                }
                checkpoints.previous(project, path, &current.revision)?
            };
            let next = file(id, path, text)?;
            if next.revision == current.revision {
                return Ok(SaveOutcome::Saved(current));
            }
            checkpoints.remember(project, path, &current.text, &next.revision)?;
            match project.editor(request.allow_private).replace(
                path,
                current.text.as_bytes(),
                next.text.as_bytes(),
            ) {
                Ok(()) => Ok(SaveOutcome::Saved(next)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    Ok(conflict(read()?, next.text))
                }
                Err(e) => Err(e.into()),
            }
        })
        .await
    }

    pub async fn create(&self, request: CreatePath) -> Result<Option<ProjectFile>> {
        self.work(request.project_id, move |project, id| {
            require_consent(&request.path, request.allow_private)?;
            let editor = project.editor(request.allow_private);
            if request.directory {
                if request.text.is_some() {
                    return Err(Error::InvalidEdit);
                }
                editor.create_folder(&request.path).map_err(destination)?;
                return Ok(None);
            }
            let new = file(id, &request.path, request.text.unwrap_or_default())?;
            editor
                .create(&request.path, new.text.as_bytes(), false)
                .map_err(destination)?;
            Ok(Some(new))
        })
        .await
    }

    pub async fn rename(&self, request: RenamePath) -> Result<Option<ProjectFile>> {
        self.work(request.project_id, move |project, id| {
            require_consent(&request.to, request.allow_private)?;
            let text = source(
                project,
                id,
                &request.path,
                request.directory,
                request.revision,
                request.allow_private,
            )?;
            project
                .editor(request.allow_private)
                .rename(
                    &request.path,
                    &request.to,
                    text.as_deref().map(str::as_bytes),
                )
                .map_err(destination)?;
            text.map(|text| file(id, &request.to, text)).transpose()
        })
        .await
    }

    pub async fn delete(&self, request: DeletePath) -> Result<()> {
        self.work(request.project_id, move |project, id| {
            let text = source(
                project,
                id,
                &request.path,
                request.directory,
                request.revision,
                request.allow_private,
            )?;
            let editor = project.editor(request.allow_private);
            if let Some(text) = text {
                editor.remove(&request.path, text.as_bytes())?;
            } else {
                editor.remove_folder(&request.path)?;
            }
            Ok(())
        })
        .await
    }

    /// Watch only while someone has a file open. Compare content, not timestamps:
    /// two saves in one filesystem tick can have the same size and date.
    pub async fn watch(&self, request: WatchFile) -> Result<Option<ProjectFile>> {
        self.project(&request.project_id)?;
        let _watch = self.watches.try_acquire().map_err(|_| Error::Busy)?;
        let path = OpenFile {
            project_id: request.project_id,
            path: request.path,
            allow_private: request.allow_private,
        };
        for tick in 0..=20 {
            if tick != 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let current = self.read(path.clone()).await?;
            if current.revision != request.revision {
                return Ok(Some(current));
            }
        }
        Ok(None)
    }
}

fn conflict(current: ProjectFile, proposed: String) -> SaveOutcome {
    SaveOutcome::Conflict(SaveConflict {
        message: Error::Conflict.to_string(),
        current,
        proposed,
    })
}

fn destination(error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        Error::NameTaken
    } else {
        error.into()
    }
}

fn require_consent(path: &str, allow_private: bool) -> Result<()> {
    akash_kernel::check_project_path(path)?;
    if !allow_private && private_project_path(path) {
        return Err(Error::Private);
    }
    Ok(())
}

fn source(
    project: &dyn Project,
    id: &ProjectId,
    path: &str,
    directory: bool,
    expected: Option<String>,
    allow_private: bool,
) -> Result<Option<String>> {
    require_consent(path, allow_private)?;
    match (directory, expected) {
        (true, None) => Ok(None),
        (false, Some(revision)) => {
            let current = read_file(project, id, path, allow_private)?;
            if current.revision != revision {
                return Err(Error::Conflict);
            }
            Ok(Some(current.text))
        }
        _ => Err(Error::InvalidEdit),
    }
}

fn keep_endings(previous: &str, proposed: String) -> Result<String> {
    if previous.is_empty() || proposed.is_empty() || previous == proposed {
        return Ok(proposed);
    }
    let mut text = proposed.replace("\r\n", "\n");
    match (previous.ends_with('\n'), text.ends_with('\n')) {
        (true, false) => text.push('\n'),
        (false, true) => {
            text.pop();
        }
        _ => {}
    }
    if !previous.contains("\r\n") {
        return Ok(text);
    }
    if previous
        .split_inclusive('\n')
        .all(|line| !line.ends_with('\n') || line.ends_with("\r\n"))
    {
        return Ok(text.replace('\n', "\r\n"));
    }

    // In mixed files match unchanged lines before assigning terminators, so
    // inserting a line doesn't change the convention of every line below it.
    let normalized = previous.replace("\r\n", "\n");
    let original = previous
        .split_inclusive('\n')
        .map(|line| line.ends_with("\r\n"))
        .collect::<Vec<_>>();
    let mut endings = Vec::new();
    let mut last = 0;
    for edit in crate::diff::line_diff(&normalized, &text)?.hunks() {
        let start = edit.before.start as usize;
        endings.extend_from_slice(&original[last..start]);
        for offset in 0..edit.after.len() {
            let at = if edit.before.is_empty() {
                start.saturating_sub(1)
            } else {
                start + offset.min(edit.before.len() - 1)
            };
            endings.push(original[at]);
        }
        last = edit.before.end as usize;
    }
    endings.extend_from_slice(&original[last..]);
    let mut result = String::with_capacity(text.len());
    for (line, crlf) in text.split_inclusive('\n').zip(endings) {
        if crlf && let Some(content) = line.strip_suffix('\n') {
            result.push_str(content);
            result.push_str("\r\n");
        } else {
            result.push_str(line);
        }
    }
    Ok(result)
}

fn read_file(
    project: &dyn Project,
    id: &ProjectId,
    path: &str,
    allow_private: bool,
) -> Result<ProjectFile> {
    require_consent(path, allow_private)?;
    let bytes = if allow_private {
        project.read_private(path, MAX_TEXT)
    } else {
        project.read(path, MAX_TEXT)
    }
    .map_err(|e| match e.kind() {
        io::ErrorKind::FileTooLarge => Error::LargeFile,
        _ => e.into(),
    })?;
    if bytes.contains(&0) {
        return Err(Error::Binary);
    }
    file(
        id,
        path,
        String::from_utf8(bytes).map_err(|_| Error::Encoding)?,
    )
}

fn revision(id: &ProjectId, path: &str, bytes: &[u8]) -> String {
    let hash = Sha256::new()
        .chain_update(id.0.as_bytes())
        .chain_update([0])
        .chain_update(path.as_bytes())
        .chain_update([0])
        .chain_update(bytes)
        .finalize();
    format!("{hash:x}")
}

fn validate_text(text: &str) -> Result<()> {
    if text.len() > MAX_TEXT {
        return Err(Error::LargeFile);
    }
    if text.contains('\0') {
        return Err(Error::Binary);
    }
    Ok(())
}

fn file(id: &ProjectId, path: &str, text: String) -> Result<ProjectFile> {
    validate_text(&text)?;
    Ok(ProjectFile {
        revision: revision(id, path, text.as_bytes()),
        text,
    })
}
