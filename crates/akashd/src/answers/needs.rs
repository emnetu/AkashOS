//! What needs somebody: agents, and what they have themselves.

use std::{collections::HashSet, sync::Arc};

use akash_answers::{Answer, Clock, Worked};
use akash_proto::Need;

use super::wait;
use crate::Services;

pub async fn needs(services: &Arc<Services>, who: bool, clock: Clock) -> Option<Answer> {
    let answer = wait(services, move |services| {
        // One cause that holds up several places is one need, and they share its id.
        let mut seen = HashSet::new();
        // The sample day also has projects, even though it has no real folder grants.
        let standings = services.agents();
        let projects = standings.len();
        let places = standings.into_iter().flatten();
        let asked = places.flat_map(|standing| standing.needs);
        let asked: Vec<Need> = asked.filter(|need| seen.insert(need.id.clone())).collect();
        // How an agent stands is enough. Its steps don't matter.
        let known = services.runs.since(0).runs.into_iter();
        let known = known.map(|run| Worked { run, steps: vec![] });
        let known: Vec<Worked> = known.collect();
        let items = services.agent.waiting(clock.utc_offset_min);
        let items = items
            .inspect_err(|error| tracing::error!(%error, "what needs somebody could not be read"))
            .ok()?;
        Some(akash_answers::needs(
            &asked, &known, &items, projects, who, clock,
        ))
    });
    answer.await.flatten()
}
