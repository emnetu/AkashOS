//! The way back. Nothing is written into a project before it exists.

use std::sync::Arc;

use akash_kernel::{Project, SharedKernel};

use crate::{
    copy::now_in,
    random_id,
    store::Store,
};

/// Keeps earlier versions of a project's files. The errors are one sentence for the person.
pub trait Checkpoints: Send + Sync + 'static {
    /// Keeps these files exactly as they are now, also that one isn't there yet. All of it
    /// is on disk when this returns, or none of it is kept.
    fn keep(
        &self,
        project: &dyn Project,
        paths: &[String],
        note: &str,
    ) -> std::result::Result<String, String>;

    /// What this file was. `None` when it wasn't there.
    fn version(
        &self,
        project: &dyn Project,
        checkpoint: &str,
        path: &str,
    ) -> std::result::Result<Option<Vec<u8>>, String>;

    /// Nobody will ask for it again.
    fn forget(&self, checkpoint: &str);
}

/// Keeps them beside the runs themselves.
pub(crate) struct Beside {
    pub kernel: SharedKernel,
    pub store: Arc<Store>,
}

impl Checkpoints for Beside {
    fn keep(
        &self,
        project: &dyn Project,
        paths: &[String],
        _note: &str,
    ) -> std::result::Result<String, String> {
        let id = random_id(&*self.kernel).map_err(|_| STORAGE)?;
        let mut versions = Vec::with_capacity(paths.len());
        for path in paths {
            let now = now_in(project, path).map_err(|why| format!("{path}: {why}"))?;
            versions.push(now.map(|(data, _)| data));
        }
        self.store
            .write(|write| {
                paths
                    .iter()
                    .zip(&versions)
                    .try_for_each(|(path, version)| write.keep(&id, path, version.as_deref()))
            })
            .map_err(|error| {
                tracing::error!(%error, "could not keep the way back");
                STORAGE
            })?;
        Ok(id)
    }

    fn version(
        &self,
        _project: &dyn Project,
        checkpoint: &str,
        path: &str,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        let kept = self.store.kept(checkpoint, path).map_err(|error| {
            tracing::error!(%error, "could not read an earlier version");
            STORAGE
        })?;
        kept.ok_or_else(|| "The earlier version of this file isn't there any more.".into())
    }

    fn forget(&self, checkpoint: &str) {
        if let Err(error) = self.store.write(|write| write.forget(checkpoint)) {
            tracing::warn!(%error, "could not remove an old checkpoint");
        }
    }
}

const STORAGE: &str = "The earlier versions could not be stored.";
