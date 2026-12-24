//! The scene as somebody sees it.

use akash_proto::{
    Made, MessageState, NamedRun, RUN_LEVELS, RUN_OTHERS, Run, RunDetail, RunId, RunMessage,
    RunUpdates,
};

use super::{Actor, Scene};
use crate::news;

/// Of what an agent has read, only the last ones are shown.
const HEARD: usize = 10;

impl Scene {
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// Everyone, in the order they started.
    pub fn runs(&self) -> Vec<Run> {
        self.agents.iter().map(|agent| self.view(agent)).collect()
    }

    pub fn run(&self, who: &RunId) -> Option<Run> {
        self.actor(who).map(|agent| self.view(agent))
    }

    pub fn detail(&self, who: &RunId) -> Option<RunDetail> {
        let agent = self.actor(who)?;
        Some(RunDetail {
            run: self.view(agent),
            rules: Vec::new(),
            steps: agent.steps.clone(),
            read: agent.read.clone(),
            changed: agent.changed.clone(),
            left_out: Vec::new(),
        })
    }

    /// As real runs answer it.
    pub fn since(&self, after: u64) -> RunUpdates {
        let after = if after > self.cursor { 0 } else { after };
        let changed = self.agents.iter().filter(|agent| agent.cursor > after);
        let mut runs: Vec<Run> = changed.map(|agent| self.view(agent)).collect();
        runs.sort_by(|a, b| (b.started_ms, &b.run_id.0).cmp(&(a.started_ms, &a.run_id.0)));
        let ids = self.agents.iter().map(|agent| agent.run.run_id.clone());
        RunUpdates {
            cursor: self.cursor,
            runs,
            present: (after < self.gone).then(|| ids.collect()),
        }
    }

    /// What was made, in this version.
    pub fn made(&self, id: &str) -> Option<&Made> {
        self.made.iter().find(|made| made.made_id.0 == id)
    }

    /// Each thing in its latest version, the oldest first.
    pub fn latest(&self) -> Vec<&Made> {
        let later = |made: &&Made| {
            let mut others = self.made.iter();
            !others.any(|it| it.file == made.file && it.version > made.version)
        };
        self.made.iter().filter(later).collect()
    }

    /// Everyone who was told this.
    pub fn told(&self, message: &str) -> impl Iterator<Item = &Actor> {
        self.agents.iter().filter(move |agent| {
            let mut messages = agent.messages.iter();
            messages.any(|it| it.message_id.0 == message)
        })
    }

    /// The way down to an agent, from the one the person started.
    pub fn way(&self, who: &RunId) -> Vec<NamedRun> {
        let find = |id: &RunId| self.actor(id).map(|agent| &agent.run);
        find(who).map_or_else(Vec::new, |run| news::way(run, find))
    }

    /// This one and everyone below it.
    pub fn below(&self, who: &RunId) -> Vec<RunId> {
        let agents = self.agents.iter().map(|agent| &agent.run.run_id);
        let below = agents.filter(|id| self.way(id).iter().any(|above| above.run_id == *who));
        below.cloned().collect()
    }

    pub fn actor(&self, who: &RunId) -> Option<&Actor> {
        self.agents.iter().find(|agent| agent.run.run_id == *who)
    }

    fn view(&self, agent: &Actor) -> Run {
        let who = &agent.run.run_id;
        let mut made = self.latest();
        made.retain(|made| made.by.last().is_some_and(|by| by.run_id == *who));
        Run {
            others: self.others(who),
            messages: heard(&agent.messages),
            last: agent.last().clone(),
            steps: agent.steps.len() as u32,
            read: agent.read.len() as u32,
            changed: agent.changed.len() as u32,
            made: made.len() as u32,
            newest: made.last().map(|made| (*made).clone()),
            ..agent.run.clone()
        }
    }

    /// Only one tree of the day was allowed to grow.
    fn others(&self, who: &RunId) -> u32 {
        let way = self.way(who);
        let Some(top) = way.first() else {
            return 0;
        };
        let mut agents = self.story.told.agents.iter();
        let grows = agents.any(|agent| agent.started_by == top.run_id.0);
        if !grows || way.len() as u32 >= RUN_LEVELS {
            return 0;
        }
        let started = self.below(&top.run_id).len() as u32 - 1;
        RUN_OTHERS.saturating_sub(started)
    }
}

/// All that it hasn't read yet, and the last ones before those.
fn heard(messages: &[RunMessage]) -> Vec<RunMessage> {
    let waits = |message: &RunMessage| message.state == MessageState::Queued;
    let read = messages.iter().filter(|message| !waits(message)).count();
    let mut old = read.saturating_sub(HEARD);
    let shown = messages.iter().filter(|message| {
        let left_out = !waits(message) && old > 0;
        old -= usize::from(left_out);
        !left_out
    });
    shown.cloned().collect()
}
