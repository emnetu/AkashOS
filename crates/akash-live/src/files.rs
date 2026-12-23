mod watch;

pub use watch::FileListener;

use std::{io, path::Path};

use akash_checkpoints::Checkpoints;
use akash_kernel::{FolderRemoval, Project, private_project_path};
use akash_proto::{
    Covers, CreatePath, DeletePath, FileRevision, OpenFile, ProjectEntry, ProjectFile, ProjectId,
    ProjectPath, RenamePath, SaveConflict, SaveFile,
};
use sha2::{Digest, Sha256};

use crate::{Error, Result, Workspace};

pub(crate) const MAX_TEXT: usize = 256 * 1024;

pub enum SaveOutcome {
    Saved(ProjectFile),
    Conflict(SaveConflict),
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
            let file = read_file(project, id, &request.path, request.allow_private)?;
            // Asked only here. What is open can be saved, whatever Git is told to leave out since.
            if !request.allow_private && project.is_private(&request.path) {
                return Err(Error::Private);
            }
            Ok(file)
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
            Some((request.text, request.keep_final_newline)),
        )
        .await
    }

    pub async fn undo_save(&self, request: FileRevision) -> Result<SaveOutcome> {
        self.write(request, None).await
    }

    async fn write(
        &self,
        request: FileRevision,
        proposed: Option<(String, bool)>,
    ) -> Result<SaveOutcome> {
        let checkpoints = self.checkpoints();
        self.work(request.project_id, move |project, id| {
            let path = &request.path;
            let read = || read_file(project, id, path, request.allow_private);
            let current = read()?;
            let text = if let Some((text, keep_final_newline)) = proposed {
                validate_text(&text)?;
                if current.revision != request.revision {
                    return Ok(conflict(current, text));
                }
                keep_endings(&current.text, text, keep_final_newline)?
            } else {
                if current.revision != request.revision {
                    return Err(Error::Conflict);
                }
                let checkpoint = checkpoints
                    .before(project, path, current.text.as_bytes())?
                    .ok_or(Error::NoUndo)?;
                let previous = checkpoints
                    .version(&checkpoint, path)?
                    .ok_or(Error::NoUndo)?;
                String::from_utf8(previous.data).map_err(|_| Error::Encoding)?
            };
            let next = file(id, path, text)?;
            if next.revision == current.revision {
                return Ok(SaveOutcome::Saved(current));
            }
            let kept =
                checkpoints.keep_before(project, path, next.text.as_bytes(), "Before saving")?;
            // The checkpoint reads the disk for itself. Never replace a
            // version other than the one that was actually kept.
            if checkpoints
                .version(&kept, path)?
                .is_none_or(|old| old.data != current.text.as_bytes())
            {
                checkpoints.forget(&kept)?;
                return Ok(conflict(read()?, next.text));
            }
            match project.editor(request.allow_private).replace(
                path,
                current.text.as_bytes(),
                next.text.as_bytes(),
            ) {
                Ok(()) => Ok(SaveOutcome::Saved(next)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    let latest = read()?;
                    // A simultaneous identical save may have won. The newest
                    // checkpoint for those bytes is also its way back.
                    if latest.revision != next.revision {
                        checkpoints.forget(&kept)?;
                    }
                    Ok(conflict(latest, next.text))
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
        let checkpoints = self.checkpoints();
        let inspecting = self.inspecting.clone();
        self.work(request.project_id, move |project, id| {
            if request.recursive && !request.directory {
                return Err(Error::InvalidEdit);
            }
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
                let kept = checkpoints.keep(
                    project,
                    std::slice::from_ref(&request.path),
                    "Before deleting a file",
                )?;
                if checkpoints
                    .version(&kept, &request.path)?
                    .is_none_or(|old| old.data != text.as_bytes())
                {
                    return Err(Error::Conflict);
                }
                editor.remove(&request.path, text.as_bytes())?;
            } else if request.recursive {
                let _scan = inspecting.try_acquire().map_err(|_| Error::Busy)?;
                let plan = editor.plan_folder_removal(&request.path).map_err(|e| {
                    if e.kind() == io::ErrorKind::PermissionDenied {
                        Error::FolderBlocked
                    } else {
                        e.into()
                    }
                })?;
                checkpoint_folder(&checkpoints, project, &request.path, &plan)?;
                plan.remove().map_err(Error::FolderInterrupted)?;
            } else {
                editor.remove_folder(&request.path)?;
            }
            Ok(())
        })
        .await
    }
}

fn checkpoint_folder(
    checkpoints: &Checkpoints,
    project: &dyn Project,
    path: &str,
    plan: &FolderRemoval<'_>,
) -> Result<()> {
    let kept = checkpoints.save(project, "Before deleting a folder")?;
    let Covers::Project {
        not_saved,
        not_saved_count,
        ..
    } = kept.covers
    else {
        return Err(Error::FolderNotKept);
    };
    // Omitted ancestors matter too. A truncated list cannot prove coverage.
    let folder = Path::new(path);
    if not_saved_count != not_saved.len() as u64
        || not_saved.iter().any(|entry| {
            let omitted = Path::new(&entry.path);
            omitted.starts_with(folder) || folder.starts_with(omitted)
        })
    {
        return Err(Error::FolderNotKept);
    }
    for (name, bytes, executable) in plan.files() {
        match checkpoints.version(&kept.id, name) {
            Ok(Some(old)) if old.data == bytes && old.executable == executable => {}
            Ok(_) | Err(akash_checkpoints::Error::NotKept(_)) => return Err(Error::FolderNotKept),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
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

pub(super) fn require_consent(path: &str, allow_private: bool) -> Result<()> {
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

fn keep_endings(previous: &str, proposed: String, keep_final_newline: bool) -> Result<String> {
    if previous.is_empty() || proposed.is_empty() || previous == proposed {
        return Ok(proposed);
    }
    let mut text = proposed.replace("\r\n", "\n");
    if keep_final_newline && previous.ends_with('\n') != text.ends_with('\n') {
        if previous.ends_with('\n') {
            text.push('\n');
        } else {
            text.pop();
        }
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
    // Like the editor, use the first break for a line that had none.
    let usual = previous
        .split_once('\n')
        .is_some_and(|(first, _)| first.ends_with('\r'));
    let original = previous
        .split_inclusive('\n')
        .map(|line| line.strip_suffix('\n').map_or(usual, |s| s.ends_with('\r')))
        .collect::<Vec<_>>();
    let mut endings = Vec::new();
    let mut last = 0;
    for edit in akash_diff::line_diff(&normalized, &text)?.hunks() {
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
    let bytes = project
        .read_private(path, MAX_TEXT)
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
