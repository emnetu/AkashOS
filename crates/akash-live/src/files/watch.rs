//! One reader per window, independent of how many files it has open.

use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use akash_kernel::Project;
use akash_proto::{FileEvent, FileState, WatchFile};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::{read_file, require_consent};
use crate::{Error, Result, Workspace};

#[derive(Clone)]
struct Target {
    project: Arc<dyn Project>,
    cursor: WatchFile,
    last: FileState,
}

pub struct FileListener {
    targets: Vec<Target>,
    ready: VecDeque<FileEvent>,
    first: bool,
    workers: Arc<Semaphore>,
    _lease: OwnedSemaphorePermit,
}

impl Workspace {
    pub fn subscribe_files(&self, files: Vec<WatchFile>) -> Result<FileListener> {
        if files.is_empty() || files.len() > 32 {
            return Err(Error::InvalidWatch);
        }
        let mut paths = HashSet::new();
        let mut targets = Vec::new();
        let mut ready = VecDeque::new();
        for cursor in files {
            require_consent(&cursor.path, cursor.allow_private)?;
            if cursor.revision.len() != 64
                || !cursor.revision.bytes().all(|b| b.is_ascii_hexdigit())
                || !paths.insert((cursor.project_id.clone(), cursor.path.clone()))
            {
                return Err(Error::InvalidWatch);
            }
            match self.project(&cursor.project_id) {
                Ok(project) => targets.push(Target {
                    project: project.clone(),
                    last: FileState::Changed {
                        revision: cursor.revision.clone(),
                    },
                    cursor,
                }),
                Err(Error::Ended) => ready.push_back(FileEvent {
                    project_id: cursor.project_id,
                    path: cursor.path,
                    state: FileState::Ended,
                }),
                Err(e) => return Err(e),
            }
        }
        Ok(FileListener {
            targets,
            ready,
            first: true,
            workers: self.workers.clone(),
            _lease: self
                .watches
                .clone()
                .try_acquire_owned()
                .map_err(|_| Error::Busy)?,
        })
    }
}

impl Target {
    fn check(&mut self) -> Option<FileEvent> {
        let file = &self.cursor;
        let state = match read_file(
            self.project.as_ref(),
            &file.project_id,
            &file.path,
            file.allow_private,
        ) {
            Ok(file) => FileState::Changed {
                revision: file.revision,
            },
            Err(Error::Missing) => FileState::Missing,
            Err(_) => FileState::Unavailable,
        };
        if state == self.last {
            return None;
        }
        self.last = state.clone();
        Some(FileEvent {
            project_id: file.project_id.clone(),
            path: file.path.clone(),
            state,
        })
    }
}

impl FileListener {
    pub async fn next_event(&mut self) -> Option<FileEvent> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(event);
            }
            if self.targets.is_empty() {
                return None;
            }
            if !self.first {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            self.first = false;
            // A busy editor delays a tick; it never kills the subscription.
            let Ok(slot) = self.workers.clone().try_acquire_owned() else {
                continue;
            };
            let mut targets = self.targets.clone();
            let batch = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                let events = targets.iter_mut().filter_map(Target::check).collect();
                (targets, events)
            })
            .await;
            match batch {
                Ok((targets, events)) => {
                    self.targets = targets;
                    self.ready = events;
                }
                Err(_) => {
                    tracing::error!("file watcher worker stopped unexpectedly");
                    self.ready
                        .extend(self.targets.drain(..).map(|target| FileEvent {
                            project_id: target.cursor.project_id,
                            path: target.cursor.path,
                            state: FileState::Unavailable,
                        }));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use akash_kernel::LinuxKernel;
    use akash_proto::OpenFile;
    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn one_batch_defers_on_contention_and_reports_removal_and_recreation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let work = root.join("work");
        std::fs::create_dir(&work).unwrap();
        let kernel = LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0")
            .unwrap()
            .with_project(&work)
            .unwrap();
        let workspace = Workspace::new(Arc::new(kernel)).unwrap();
        let id = workspace.catalog().projects[0].project_id.clone();
        let mut files = Vec::new();
        for i in 0..6 {
            let path = format!("entry-{i}");
            std::fs::write(work.join(&path), "first").unwrap();
            let file = workspace
                .read(OpenFile {
                    project_id: id.clone(),
                    path: path.clone(),
                    allow_private: false,
                })
                .await
                .unwrap();
            files.push(WatchFile {
                project_id: id.clone(),
                path,
                revision: file.revision,
                allow_private: false,
            });
        }
        let mut listener = workspace.subscribe_files(files.clone()).unwrap();
        let busy = workspace.workers.try_acquire_many(3).unwrap();
        std::fs::write(work.join("entry-4"), "other").unwrap();
        std::fs::remove_file(work.join("entry-5")).unwrap();
        assert!(
            timeout(Duration::from_millis(30), listener.next_event())
                .await
                .is_err()
        );
        drop(busy);
        let changed = timeout(Duration::from_secs(3), listener.next_event())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(changed.path, "entry-4");
        assert!(
            matches!(changed.state, FileState::Changed { revision } if revision != files[4].revision)
        );
        let removed = listener.next_event().await.unwrap();
        assert_eq!(removed.path, "entry-5");
        assert!(removed.state == FileState::Missing);
        std::fs::write(work.join("entry-5"), "first").unwrap();
        let restored = timeout(Duration::from_secs(3), listener.next_event())
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(restored.state, FileState::Changed { revision } if revision == files[5].revision)
        );
    }
}
