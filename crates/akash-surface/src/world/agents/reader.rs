//! Agents that only read. They were asked something, and `world/answers` shows how far they
//! are and what they answer, right where it was asked. This is what it needs to know of them.

use akash_proto::{MayChange, Run, RunId};
use leptos::prelude::*;

use super::{Asked, Crew};
use crate::world::state::World;

/// Whether it was asked something. It may change nothing, so there is nothing to review.
pub(super) fn only_reads(run: &Run) -> bool {
    run.may_change == MayChange::Nothing
}

/// How far it is. Whoever asks inside an effect hears of every step.
pub fn one(world: World, id: &RunId) -> Option<Run> {
    let crew = Crew::of(world);
    crew.runs
        .with(|runs| runs.iter().find(|run| run.run_id == *id).cloned())
}

/// Takes in what the service has just said about it. The shared stream may be slower.
pub fn heard(world: World, run: &Run) {
    let crew = Crew::of(world);
    if crew.find(&run.run_id).is_none() {
        crew.runs.update(|runs| runs.insert(0, run.clone()));
    } else if let Err(message) = crew.received(&run.run_id, run) {
        world.trouble(message);
    }
}

/// F9: stops it, or lets it go on. Says whether there was anything to do.
pub fn turn(world: World, id: &RunId) -> bool {
    Crew::of(world).toggle(id.clone())
}

/// Shows what it asks.
pub fn show_question(world: World, run: &Run) {
    if let Some(asked) = Asked::of(run) {
        Crew::of(world).show(asked);
    }
}
