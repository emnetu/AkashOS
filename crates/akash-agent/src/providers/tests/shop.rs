//! A small project, and the runs that agents of one provider have in it.

use std::{fs, sync::Arc, time::Duration};

use akash_checkpoints::Checkpoints;
use akash_kernel::{LinuxKernel, SharedKernel};
use akash_proto::{
    MayChange, ProjectId, ProviderId, RunDetail, RunId, RunStart, RunState, RunWith,
};
use akash_run::{Place, Runs};
use tempfile::TempDir;
use tokio::time::timeout;

use crate::{Agent, Workers};

pub const HOURS: &str = "friday = 7\nsaturday = 7\n";

pub struct Shop {
    pub folder: TempDir,
    pub agent: Arc<Agent>,
    pub runs: Runs,
    provider: ProviderId,
}

impl Shop {
    pub fn new(agent: Agent, provider: ProviderId) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("hours.toml"), HOURS).unwrap();
        let (data, keys) = (folder.path().join("data"), folder.path().join("keys"));
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        let kernel: SharedKernel = Arc::new(kernel.with_project(project).unwrap());
        let place = Place {
            id: ProjectId("shop".into()),
            project: kernel.projects()[0].clone(),
        };
        let agent = Arc::new(agent);
        let workers = Arc::new(Workers::new(agent.clone()));
        let checkpoints = Arc::new(Checkpoints::new(kernel.clone()));
        let runs = Runs::open(kernel, vec![place], workers, checkpoints).unwrap();
        Self {
            folder,
            agent,
            runs,
            provider,
        }
    }

    pub fn start(&self) -> RunId {
        self.start_with("Open later on Saturdays.", MayChange::Everything)
    }

    pub fn start_with(&self, task: &str, may_change: MayChange) -> RunId {
        let run = self.runs.start(RunStart {
            about: None,
            may_change,
            project_id: ProjectId("shop".into()),
            task: task.into(),
            others: 0,
            with: RunWith::Model {
                provider: self.provider,
            },
        });
        run.unwrap().run_id
    }

    pub async fn until(&self, run: &RunId, state: RunState) -> RunDetail {
        let done = |detail: &RunDetail| {
            let now = &detail.run;
            let at_work = matches!(now.state, RunState::Working | RunState::NeedsYou);
            assert!(
                at_work || now.state == state,
                "{:?}: {:?}",
                now.state,
                now.because
            );
            now.state == state
        };
        self.until_it(run, done).await
    }

    pub async fn until_it(&self, run: &RunId, done: impl Fn(&RunDetail) -> bool) -> RunDetail {
        let mut changed = self.runs.changed();
        loop {
            let detail = self.runs.get(run).unwrap();
            if done(&detail) {
                return detail;
            }
            let next = timeout(Duration::from_secs(600), changed.changed()).await;
            next.expect("Nothing happens any more").unwrap();
        }
    }
}
