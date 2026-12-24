//! The one door for the service: real runs, or the sample day in their place. Never both.

use std::{borrow::Cow, sync::Arc};

use akash_checkpoints::Checkpoints;
use akash_kernel::SharedKernel;
use akash_proto::{
    ChangeRules, MadeId, MadeList, MadePage, MadeQuery, PictureOf, ProjectId, Run, RunAnswer,
    RunApply, RunDetail, RunFile, RunId, RunNews, RunPath, RunPlan, RunPreview, RunResult,
    RunResume, RunReview, RunRules, RunSaid, RunSay, RunSince, RunStart, RunUnsay, RunUpdates,
    Standing,
};
use tokio::sync::watch;

use crate::{
    Agents, Place, Result,
    day::{Day, Moment},
    runs,
};

/// A picture as it can be shown.
pub struct Drawn {
    pub mime: &'static str,
    pub bytes: Cow<'static, [u8]>,
}

/// Every agent and its copy. What the person decides goes through here.
///
/// Most of this waits for the disk, so call it away from the threads that serve a window.
/// Dropping it stops every agent.
pub struct Runs(Kind);

enum Kind {
    Real(runs::Runs),
    Sample(Day),
}

impl Runs {
    /// Opens what is stored. Whoever was at work when AkashOS ended has stopped, and
    /// nobody starts by itself. Needs a Tokio runtime around it.
    pub fn open(
        kernel: SharedKernel,
        places: Vec<Place>,
        agents: Arc<dyn Agents>,
        checkpoints: Arc<Checkpoints>,
    ) -> Result<Self> {
        let runs = runs::Runs::open(kernel, places, agents, checkpoints)?;
        Ok(Self(Kind::Real(runs)))
    }

    /// The sample day. Nothing that is stored is opened, and nothing is stored. Needs a Tokio
    /// runtime around it.
    pub fn sample(kernel: SharedKernel, moment: Moment) -> Self {
        Self(Kind::Sample(Day::new(kernel, moment)))
    }

    /// Set when nothing here is real.
    pub fn day(&self) -> Option<&Day> {
        match &self.0 {
            Kind::Real(_) => None,
            Kind::Sample(day) => Some(day),
        }
    }

    /// Only resolve a name in the project whose pending need was matched.
    pub fn name_in(&self, project: &ProjectId, run: &RunId) -> Option<String> {
        match &self.0 {
            Kind::Real(runs) => runs.name_in(project, run),
            Kind::Sample(day) => day.name_in(project, run),
        }
    }

    /// Ends every agent at once, and none starts after that. Nothing is stored about it, so
    /// the next start finds them cut off.
    pub fn close(&self) {
        if let Kind::Real(runs) = &self.0 {
            runs.close();
        }
    }
}

macro_rules! doors {
    ($($(#[$says:meta])* $door:ident($($name:ident: $type:ty)?) -> $answer:ty;)*) => {
        impl Runs {
            $($(#[$says])*
            pub fn $door(&self $(, $name: $type)?) -> $answer {
                match &self.0 {
                    Kind::Real(runs) => runs.$door($($name)?),
                    Kind::Sample(day) => day.$door($($name)?),
                }
            })*
        }
    };
}

doors! {
    /// What a run could do that begins like this. Nothing starts.
    preview(plan: RunPlan) -> Result<RunPreview>;
    start(request: RunStart) -> Result<Run>;
    /// Sets an agent to work again if none waits, as after a restart.
    answer(request: RunAnswer) -> Result<Run>;
    /// Ends whatever the agent is doing before anything else. The copy stays.
    stop(run: &RunId) -> Result<Run>;
    resume(request: RunResume) -> Result<Run>;
    /// The person has opened what an agent handed over.
    seen(run: &RunId) -> Result<Run>;
    get(run: &RunId) -> Result<RunDetail>;
    /// Deletes the run, its copy and its way back. The project stays as it is.
    remove(run: &RunId) -> Result<()>;
    /// What changed after a cursor. This doesn't wait for anything.
    since(after: u64) -> RunUpdates;
    /// Wakes up when there is something after the cursor it shows.
    changed() -> watch::Receiver<u64>;
    /// One sentence about the agents in a project, and everything they wait for. `None`
    /// when there is nothing to say about them.
    standing(project: &ProjectId) -> Option<Standing>;

    rules(project: &ProjectId) -> Result<RunRules>;
    change_rules(change: &ChangeRules) -> Result<RunRules>;

    review(run: &RunId) -> Result<RunReview>;
    file(asked: &RunPath) -> Result<RunFile>;
    apply(asked: &RunApply) -> Result<RunResult>;
    undo(run: &RunId) -> Result<RunResult>;

    say(words: RunSay) -> Result<RunSaid>;
    /// Takes words back from everyone who hasn't read them.
    unsay(words: &RunUnsay) -> Result<RunSaid>;
    made(asked: &MadeQuery) -> Result<MadeList>;
    picture(asked: &PictureOf) -> Result<Drawn>;
    page(made: &MadeId) -> Result<MadePage>;
    /// What finished, got stuck or asked since a moment.
    news(asked: RunSince) -> RunNews;
}
