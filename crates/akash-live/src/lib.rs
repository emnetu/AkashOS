//! The person's tools, not agent tools. A grant lasts for the life of the
//! service. Neither opening a page nor restoring a placement creates a session.

mod terminal;

pub use terminal::Listener;

use std::sync::Arc;

use akash_kernel::{Kernel, Project, SharedKernel};
use akash_proto::{GrantedProject, LiveCatalog, ProjectId};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This project or terminal session has ended.")]
    Ended,
    #[error("The workspace is busy. Try again in a moment.")]
    Busy,
    #[error("The isolated terminal is unavailable for this project.")]
    Terminal,
    #[error("Terminal input must contain between 1 and 8192 bytes.")]
    Input,
    #[error("Choose between 1 and 512 columns and rows.")]
    Size,
    #[error("AkashOS could not assign a workspace id.")]
    Id,
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Workspace {
    kernel: SharedKernel,
    projects: Vec<(GrantedProject, Arc<dyn Project>)>,
    terminals: terminal::Sessions,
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
                    name: grant.name().into(),
                },
                grant.clone(),
            ));
        }
        Ok(Self {
            kernel,
            projects,
            terminals: terminal::Sessions::new(),
        })
    }

    pub fn catalog(&self) -> LiveCatalog {
        LiveCatalog {
            projects: self.projects.iter().map(|(p, _)| p.clone()).collect(),
            terminals: self.terminals.catalog(),
        }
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
