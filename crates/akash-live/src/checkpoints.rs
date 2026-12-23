//! The way back to an earlier state of a whole project.

use std::time::Duration;

use akash_checkpoints::{Checkpoints, Work};
use akash_kernel::Project;
use akash_proto::{
    Checkpoint, CheckpointDoing, CheckpointWork, GrantedProject, PreviewRestore, ProjectId,
    ProjectRef, RestorePreview, RestoreProject, Restored,
};
use tokio::{sync::watch, time::sleep};

use crate::{Error, Result, Workspace};

/// What goes on in whole projects, for one window.
pub struct CheckpointListener {
    works: watch::Receiver<Vec<Work>>,
    projects: Vec<GrantedProject>,
    last: Option<Vec<CheckpointWork>>,
}

impl CheckpointListener {
    /// The first time at once, and then whenever something moved on, at most five times a
    /// second. What is done sooner than that is never seen here.
    pub async fn next_event(&mut self) -> Option<Vec<CheckpointWork>> {
        loop {
            if self.last.is_some() {
                self.works.changed().await.ok()?;
                sleep(Duration::from_millis(200)).await;
            }
            let now = self.now();
            if self.last.as_ref() != Some(&now) {
                self.last = Some(now.clone());
                return Some(now);
            }
        }
    }

    fn now(&mut self) -> Vec<CheckpointWork> {
        let works = self.works.borrow_and_update();
        let shown = |project: &GrantedProject| {
            let mine = works.iter().filter(|work| work.project == project.place.0);
            let work = mine.min_by_key(|work| work.doing == CheckpointDoing::Waiting)?;
            Some(CheckpointWork {
                project_id: project.project_id.clone(),
                doing: work.doing.clone(),
                files: work.files,
                of: work.of,
                percent: work.percent(),
            })
        };
        self.projects.iter().filter_map(shown).collect()
    }
}

impl Workspace {
    pub fn follow_checkpoints(&self) -> CheckpointListener {
        CheckpointListener {
            works: self.checkpoints.works(),
            projects: self.catalog().projects,
            last: None,
        }
    }

    /// What a project can go back to, the newest first.
    pub async fn list_checkpoints(&self, request: ProjectRef) -> Result<Vec<Checkpoint>> {
        let checkpoints = self.checkpoints();
        self.work(request.project_id, move |project, _| {
            Ok(checkpoints.list(project)?)
        })
        .await
    }

    pub async fn save_checkpoint(&self, request: ProjectRef) -> Result<Checkpoint> {
        self.whole(request.project_id, |checkpoints, project| {
            checkpoints.save(project, "Saved by you")
        })
        .await
    }

    pub async fn preview_restore(&self, request: PreviewRestore) -> Result<RestorePreview> {
        self.whole(request.project_id, move |checkpoints, project| {
            checkpoints.preview(project, &request.to, &request.scope)
        })
        .await
    }

    /// Refused while a terminal of this project is open, and none opens until it is done.
    /// What runs in one could write to a file between the last look at it and its return.
    pub async fn restore(&self, request: RestoreProject) -> Result<Restored> {
        let project = self.project(&request.project_id)?;
        let quiet = self.terminals.pause(&request.project_id);
        let quiet = quiet.map_err(|open| Error::OpenTerminal {
            project: project.name().into(),
            open,
        })?;
        self.whole(request.project_id, move |checkpoints, project| {
            let _quiet = quiet;
            checkpoints.restore(project, &request.to, &request.seen, &request.scope)
        })
        .await
    }

    pub async fn dismiss_restore(&self, request: ProjectRef) -> Result<()> {
        self.whole(request.project_id, |checkpoints, project| {
            checkpoints.dismiss(project)
        })
        .await
    }

    /// This can take a while, so it waits for a turn of its own and leaves the ones of the
    /// editor alone. Once begun, it ends even if nobody waits for the answer any more.
    async fn whole<T: Send + 'static>(
        &self,
        id: ProjectId,
        work: impl FnOnce(&Checkpoints, &dyn Project) -> akash_checkpoints::Result<T> + Send + 'static,
    ) -> Result<T> {
        let project = self.project(&id)?.clone();
        let checkpoints = self.checkpoints();
        let waiting = checkpoints.waiting(project.as_ref());
        let turn = self.saving.clone().acquire_owned().await;
        let turn = turn.map_err(|_| Error::Busy)?;
        drop(waiting);
        let done = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work(&checkpoints, project.as_ref())
        });
        Ok(done.await.map_err(|_| Error::Storage)??)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use akash_kernel::LinuxKernel;

    use super::*;

    #[tokio::test]
    async fn whoever_waits_for_a_turn_is_shown_once_until_it_is_done() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |name: &str| tmp.path().join(name);
        fs::create_dir(at("river")).unwrap();
        fs::write(at("river").join("file"), "text").unwrap();
        let kernel = LinuxKernel::new(at("data"), at("keys"), "127.0.0.1:0").unwrap();
        let kernel = kernel.with_project(at("river")).unwrap();
        let workspace = Workspace::new(Arc::new(kernel)).unwrap();
        let project_id = workspace.catalog().projects[0].project_id.clone();
        let mut listener = workspace.follow_checkpoints();
        assert_eq!(listener.next_event().await.unwrap(), []);

        let turns = workspace.saving.clone().acquire_many_owned(2).await;
        let save = || {
            workspace.save_checkpoint(ProjectRef {
                project_id: project_id.clone(),
            })
        };
        let watch = async {
            let waiting = CheckpointWork {
                project_id: project_id.clone(),
                doing: CheckpointDoing::Waiting,
                files: 0,
                of: None,
                percent: 0,
            };
            assert_eq!(listener.next_event().await.unwrap(), [waiting]);
            drop(turns);
            while !listener.next_event().await.unwrap().is_empty() {}
        };
        let (one, two, ()) = tokio::join!(save(), save(), watch);
        assert_eq!(one.unwrap(), two.unwrap());
    }
}
