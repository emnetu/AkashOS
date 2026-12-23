//! Gives agents their places in the granted projects, and the places their agents.

use std::sync::Arc;

use akash_checkpoints::Checkpoints;
use akash_kernel::SharedKernel;
use akash_live::Workspace;
use akash_proto::{Pace, ProviderId, Standing};
use akash_run::{Agent, Agents, Place, Runs};

pub fn open(
    kernel: &SharedKernel,
    live: &Workspace,
    checkpoints: &Arc<Checkpoints>,
) -> akash_run::Result<Runs> {
    let places = live.catalog().projects.into_iter().filter_map(|granted| {
        let mut projects = kernel.projects().iter();
        let project = projects.find(|project| project.identity() == granted.place.0)?;
        Some(Place {
            id: granted.project_id,
            project: project.clone(),
        })
    });
    let agents = Arc::new(NoModels);
    Runs::open(
        kernel.clone(),
        places.collect(),
        agents,
        checkpoints.clone(),
    )
}

/// Until the providers can hand their models tools.
struct NoModels;

impl Agents for NoModels {
    fn find(&self, _: ProviderId) -> Result<Arc<dyn Agent>, String> {
        Err("No model can work on a project yet. Try a practice run.".into())
    }
}

/// Agents have more to say about a place than its files, unless those have a conflict.
pub fn overlay(files: Standing, agents: Option<Standing>) -> Standing {
    match agents {
        Some(agents) if files.pace == Pace::Broken => Standing {
            line: format!("{} {}", files.line, agents.line),
            pace: Pace::Broken,
            ..agents
        },
        Some(agents) => agents,
        None => files,
    }
}
