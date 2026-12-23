//! The way back to an earlier state of a whole project.

use akash_checkpoints::Checkpoints;
use akash_kernel::Project;
use akash_proto::{
    Checkpoint, PreviewRestore, ProjectId, ProjectRef, RestorePreview, RestoreProject, Restored,
};

use crate::{Error, Result, Workspace};

impl Workspace {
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
        let turn = self.saving.clone().acquire_owned().await;
        let turn = turn.map_err(|_| Error::Busy)?;
        let done = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work(&checkpoints, project.as_ref())
        });
        Ok(done.await.map_err(|_| Error::Storage)??)
    }
}
