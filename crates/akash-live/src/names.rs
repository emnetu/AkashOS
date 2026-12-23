//! What the files of a project are called, as last seen.
//!
//! What somebody types is understood anew with every letter, and nothing may wait for a disk
//! then. So this answers with what the last look saw. If that is old, the next look begins
//! behind it. It walks by itself, so a search in the same project never notices.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use akash_kernel::{Kernel, Project};
use akash_proto::ProjectId;
use tokio::sync::Semaphore;

use crate::{
    Error, Result, Workspace,
    search::walk::{Step, Walk},
};

/// As many as a search looks through.
const MOST: usize = 100_000;
/// A look ends here, with what it has seen until then.
const LONGEST_US: u64 = 5_000_000;
/// Names stay as they are for this long.
const FRESH_US: u64 = 3_000_000;
/// After a long look the next one waits, so that looking takes a twentieth of the time.
const SHARE: u64 = 20;
/// The names of so many projects stay in memory.
const KEPT: usize = 8;

pub(super) struct Seen {
    projects: Arc<Mutex<HashMap<ProjectId, Looked>>>,
    workers: Arc<Semaphore>,
}

#[derive(Default)]
struct Looked {
    names: Option<Arc<[String]>>,
    asked_us: u64,
    /// When the next look may begin.
    next_us: u64,
}

impl Seen {
    pub fn new() -> Self {
        Self {
            projects: Arc::default(),
            workers: Arc::new(Semaphore::new(2)),
        }
    }
}

fn open(
    projects: &Mutex<HashMap<ProjectId, Looked>>,
) -> MutexGuard<'_, HashMap<ProjectId, Looked>> {
    projects.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Workspace {
    /// Every file of a project as last seen, with `/` between the folders. Never waits:
    /// `None` until somebody has looked once, or when the project has ended.
    ///
    /// Private names and what Git ignores are left out, so a missing name doesn't mean that
    /// there is no such file. Call it on a Tokio runtime.
    pub fn names(&self, id: &ProjectId) -> Option<Arc<[String]>> {
        let project = self.project(id).ok()?;
        let now = self.kernel.uptime_us();
        let mut projects = open(&self.names.projects);
        if !projects.contains_key(id) && projects.len() == KEPT {
            let oldest = projects.iter().min_by_key(|(_, looked)| looked.asked_us);
            let oldest = oldest.map(|(id, _)| id.clone())?;
            projects.remove(&oldest);
        }
        let looked = projects.entry(id.clone()).or_default();
        looked.asked_us = now;
        let names = looked.names.clone();
        if looked.next_us <= now
            && let Ok(slot) = self.names.workers.clone().try_acquire_owned()
        {
            // By then this look is over, whatever became of it.
            looked.next_us = now + 2 * LONGEST_US;
            let (id, project) = (id.clone(), project.clone());
            let (kernel, projects) = (self.kernel.clone(), self.names.projects.clone());
            tokio::task::spawn_blocking(move || {
                let _slot = slot;
                let seen = look(project.as_ref(), kernel.as_ref());
                let done = kernel.uptime_us();
                if let Err(error) = &seen {
                    tracing::debug!(%error, "The names of a project could not be read");
                }
                if let Some(looked) = open(&projects).get_mut(&id) {
                    looked.names = seen.ok().map(Into::into);
                    looked.next_us = done + FRESH_US.max(done.saturating_sub(now) * SHARE);
                }
            });
        }
        names
    }
}

fn look(project: &dyn Project, kernel: &dyn Kernel) -> Result<Vec<String>> {
    let end = kernel.uptime_us() + LONGEST_US;
    let mut files = Vec::new();
    let mut walk = Walk::start(project, false, MOST)?;
    let mut reader = project.reader();
    while kernel.uptime_us() < end {
        match walk.step(&mut reader, |_| false) {
            Ok(Step::File { path, private }) => files.extend((!private).then_some(path)),
            Ok(Step::Continue) => {}
            Ok(Step::Done) | Err(Error::Limit) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, time::Duration};

    use akash_kernel::LinuxKernel;
    use akash_proto::{ProjectSearch, SearchKind, SearchMore};
    use tokio::time::{sleep, timeout};

    use super::*;

    fn workspace(root: &Path) -> (Workspace, ProjectId) {
        let kernel = LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0")
            .unwrap()
            .with_project(root.join("river"))
            .unwrap();
        let workspace = Workspace::new(Arc::new(kernel)).unwrap();
        let id = workspace.catalog().projects[0].project_id.clone();
        (workspace, id)
    }

    fn write(root: &Path, path: &str) {
        let path = root.join("river").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    /// Asks until this look is over.
    async fn seen(workspace: &Workspace, id: &ProjectId) -> Option<Vec<String>> {
        open(&workspace.names.projects)
            .entry(id.clone())
            .or_default()
            .next_us = 0;
        workspace.names(id);
        let over = async {
            while workspace.names.workers.available_permits() < 2 {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(20), over).await.unwrap();
        let mut names = workspace.names(id)?.to_vec();
        names.sort();
        Some(names)
    }

    #[tokio::test]
    async fn names_are_what_the_last_look_saw_and_nobody_waits_for_them() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for path in [
            "src/lib.rs",
            "README.md",
            ".env",
            "target/lib.d",
            ".gitignore",
        ] {
            write(root, path);
        }
        fs::write(root.join("river/.gitignore"), "target\n").unwrap();
        let (workspace, id) = workspace(root);
        assert!(workspace.names(&id).is_none());
        let first = [".gitignore", "README.md", "src/lib.rs"];
        assert_eq!(seen(&workspace, &id).await.unwrap(), first);

        write(root, "src/later.rs");
        assert_eq!(workspace.names(&id).unwrap().len(), 3);
        assert_eq!(seen(&workspace, &id).await.unwrap()[2], "src/later.rs");

        assert!(workspace.names(&ProjectId("over".into())).is_none());
    }

    #[tokio::test]
    async fn a_search_goes_on_as_if_nobody_had_asked_for_names() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..200 {
            write(tmp.path(), &format!("board-{i}.rs"));
        }
        let (workspace, project_id) = workspace(tmp.path());
        let request = ProjectSearch {
            project_id: project_id.clone(),
            query: "board".into(),
            kind: SearchKind::Name,
            case_sensitive: false,
            include_ignored: false,
        };
        let page = workspace.search(request).await.unwrap();
        assert_eq!(seen(&workspace, &project_id).await.unwrap().len(), 200);
        let cursor = page.cursor.unwrap();
        let more = SearchMore { project_id, cursor };
        assert!(
            !workspace
                .search_more(more)
                .await
                .unwrap()
                .matches
                .is_empty()
        );
    }
}
