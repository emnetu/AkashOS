use std::{io, time::Duration};

use akash_kernel::Project;
use akash_proto::{ProjectEntry, ProjectFile, ProjectId, ProjectPath, SaveFile, WatchFile};
use sha2::{Digest, Sha256};

use crate::{Error, Result, Workspace};

const MAX_TEXT: usize = 256 * 1024;

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidInput => Self::Denied,
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Self::Missing,
            io::ErrorKind::AlreadyExists => Self::Conflict,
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
        self.work(request.project_id, move |project, _| {
            Ok(project
                .list(&request.path)?
                .into_iter()
                .map(|e| ProjectEntry {
                    name: e.name,
                    directory: e.directory,
                })
                .collect())
        })
        .await
    }

    pub async fn read(&self, request: ProjectPath) -> Result<ProjectFile> {
        self.work(request.project_id, move |project, id| {
            let bytes = project.read(&request.path, MAX_TEXT)?;
            let text = String::from_utf8(bytes).map_err(|_| Error::Binary)?;
            file(id, &request.path, text)
        })
        .await
    }

    pub async fn save(&self, request: SaveFile) -> Result<ProjectFile> {
        self.work(request.project_id, move |project, id| {
            let next = file(id, &request.path, request.text)?;
            let previous = project.read(&request.path, MAX_TEXT)?;
            if previous.contains(&0) || std::str::from_utf8(&previous).is_err() {
                return Err(Error::Binary);
            }
            if revision(id, &request.path, &previous) != request.revision {
                return Err(Error::Conflict);
            }
            project.replace(&request.path, &previous, next.text.as_bytes())?;
            Ok(next)
        })
        .await
    }

    /// Watch only while someone has a file open. Compare content, not timestamps:
    /// two saves in one filesystem tick can have the same size and date.
    pub async fn watch(&self, request: WatchFile) -> Result<Option<ProjectFile>> {
        self.project(&request.project_id)?;
        let _watch = self.watches.try_acquire().map_err(|_| Error::Busy)?;
        let path = ProjectPath {
            project_id: request.project_id,
            path: request.path,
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

fn file(id: &ProjectId, path: &str, text: String) -> Result<ProjectFile> {
    if text.len() > MAX_TEXT {
        return Err(Error::Limit);
    }
    if text.contains('\0') {
        return Err(Error::Binary);
    }
    Ok(ProjectFile {
        revision: revision(id, path, text.as_bytes()),
        text,
    })
}
