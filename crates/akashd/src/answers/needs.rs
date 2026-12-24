//! What needs somebody: agents, and what they have themselves.

use std::sync::Arc;

use akash_answers::{Answer, Clock, Worked};

use super::wait;
use crate::Services;

pub async fn needs(services: &Arc<Services>, who: bool, clock: Clock) -> Option<Answer> {
    let answer = wait(services, move |services| {
        // Whether an agent needs somebody shows in how it stands. Its steps don't matter.
        let known = services.runs.since(0).runs.into_iter();
        let known = known.map(|run| Worked { run, steps: vec![] });
        let known: Vec<Worked> = known.collect();
        let items = services.agent.waiting(clock.utc_offset_min);
        let items = items
            .inspect_err(|error| tracing::error!(%error, "what needs somebody could not be read"))
            .ok()?;
        Some(akash_answers::needs(&known, &items, who, clock))
    });
    answer.await.flatten()
}
