//! The way back to an earlier state of a whole project.

use std::{collections::HashMap, sync::Arc, time::Duration};

use akash_checkpoints::{Checkpoints, Work};
use akash_kernel::{Project, SharedKernel};
use akash_proto::{
    Checkpoint, CheckpointDoing, CheckpointTrouble, CheckpointWork, GrantedProject, KeepCheckpoint,
    PreviewRestore, ProjectId, ProjectRef, RestorePreview, RestoreProject, Restored,
};
use tokio::{
    sync::{Semaphore, watch},
    time::sleep,
};

use crate::{Error, Result, Workspace};

/// Works on whole projects, two at a time.
#[derive(Clone)]
pub(crate) struct Keeper {
    kernel: SharedKernel,
    pub checkpoints: Arc<Checkpoints>,
    pub turns: Arc<Semaphore>,
    /// The projects whose last save failed, by [`Project::identity`]: when, and why.
    trouble: watch::Sender<Trouble>,
}

type Trouble = HashMap<String, (i64, String)>;

impl Keeper {
    pub fn new(kernel: SharedKernel) -> Self {
        Self {
            checkpoints: Arc::new(Checkpoints::new(kernel.clone())),
            kernel,
            turns: Arc::new(Semaphore::new(2)),
            trouble: watch::Sender::default(),
        }
    }

    /// `note` says why. When it fails, every window is told until a save works again.
    pub async fn save(&self, project: Arc<dyn Project>, note: &'static str) -> Result<Checkpoint> {
        self.save_with(project, |checkpoints, project| {
            checkpoints.save(project, note)
        })
        .await
    }

    async fn save_with(
        &self,
        project: Arc<dyn Project>,
        save: impl FnOnce(&Checkpoints, &dyn Project) -> akash_checkpoints::Result<Checkpoint>
        + Send
        + 'static,
    ) -> Result<Checkpoint> {
        let keeper = self.clone();
        self.whole(project, move |checkpoints, project| {
            let saved = save(checkpoints, project);
            let why = saved.as_ref().err().map(ToString::to_string);
            keeper.trouble.send_if_modified(|trouble| match why {
                Some(why) => {
                    trouble.insert(project.identity().into(), (keeper.kernel.now_ms(), why));
                    true
                }
                None => trouble.remove(project.identity()).is_some(),
            });
            saved
        })
        .await
    }

    /// This can take a while, so it waits for a turn of its own and leaves the ones of the
    /// editor alone. Once begun, it ends even if nobody waits for the answer any more.
    async fn whole<T: Send + 'static>(
        &self,
        project: Arc<dyn Project>,
        work: impl FnOnce(&Checkpoints, &dyn Project) -> akash_checkpoints::Result<T> + Send + 'static,
    ) -> Result<T> {
        let checkpoints = self.checkpoints.clone();
        let waiting = checkpoints.waiting(project.as_ref());
        let turn = self.turns.clone().acquire_owned().await;
        let turn = turn.map_err(|_| Error::Busy)?;
        drop(waiting);
        let done = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work(&checkpoints, project.as_ref())
        });
        Ok(done.await.map_err(|_| Error::Storage)??)
    }
}

/// What goes on in whole projects, for one window.
pub struct CheckpointListener {
    works: watch::Receiver<Vec<Work>>,
    trouble: watch::Receiver<Trouble>,
    projects: Vec<GrantedProject>,
    last: Option<Now>,
}

type Now = (Vec<CheckpointWork>, Vec<CheckpointTrouble>);

impl CheckpointListener {
    /// The first time at once, and then whenever something moved on, at most five times a
    /// second. What is done sooner than that is never seen here.
    pub async fn next_event(&mut self) -> Option<Now> {
        loop {
            if self.last.is_some() {
                tokio::select! {
                    changed = self.works.changed() => changed.ok()?,
                    changed = self.trouble.changed() => changed.ok()?,
                }
                sleep(Duration::from_millis(200)).await;
            }
            let now = self.now();
            if self.last.as_ref() != Some(&now) {
                self.last = Some(now.clone());
                return Some(now);
            }
        }
    }

    fn now(&mut self) -> Now {
        let trouble = self.trouble.borrow_and_update();
        let told = |project: &GrantedProject| {
            let (at_ms, message) = trouble.get(&project.place.0)?;
            Some(CheckpointTrouble {
                project_id: project.project_id.clone(),
                at_ms: *at_ms,
                message: message.clone(),
            })
        };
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
        let projects = &self.projects;
        (
            projects.iter().filter_map(shown).collect(),
            projects.iter().filter_map(told).collect(),
        )
    }
}

impl Workspace {
    pub fn follow_checkpoints(&self) -> CheckpointListener {
        CheckpointListener {
            works: self.keeper.checkpoints.works(),
            trouble: self.keeper.trouble.subscribe(),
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
        let project = self.project(&request.project_id)?.clone();
        let save = |checkpoints: &Checkpoints, project: &dyn Project| {
            checkpoints.save_by_hand(project, "Saved by you")
        };
        self.keeper.save_with(project, save).await
    }

    pub async fn keep_checkpoint(&self, request: KeepCheckpoint) -> Result<()> {
        let checkpoints = self.checkpoints();
        self.work(request.project_id, move |project, _| {
            Ok(checkpoints.stay(project, &request.checkpoint, request.keep)?)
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

    async fn whole<T: Send + 'static>(
        &self,
        id: ProjectId,
        work: impl FnOnce(&Checkpoints, &dyn Project) -> akash_checkpoints::Result<T> + Send + 'static,
    ) -> Result<T> {
        let project = self.project(&id)?.clone();
        self.keeper.whole(project, work).await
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
        assert_eq!(listener.next_event().await.unwrap(), (vec![], vec![]));

        let turns = workspace.keeper.turns.clone().acquire_many_owned(2).await;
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
            assert_eq!(
                listener.next_event().await.unwrap(),
                (vec![waiting], vec![])
            );
            drop(turns);
            while !listener.next_event().await.unwrap().0.is_empty() {}
        };
        let (one, two, ()) = tokio::join!(save(), save(), watch);
        assert_eq!(one.unwrap(), two.unwrap());
    }
}
