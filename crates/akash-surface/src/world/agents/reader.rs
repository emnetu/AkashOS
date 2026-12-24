//! Agents that only read. They were asked something, and `world/answers` shows how far they
//! are and what they answer, right where it was asked. This is what it needs to know of them.

use akash_proto::{MayChange, Run, RunId, RunState};
use leptos::prelude::*;

use super::{Asked, Crew, Decision};
use crate::world::state::{Thing, World};

/// Whether it was asked something. It may change nothing, so there is nothing to review.
pub(super) fn only_reads(run: &Run) -> bool {
    run.may_change == MayChange::Nothing
}

/// Everyone but those whose answer was read. A question that is answered is over.
pub(super) fn without_read(runs: &[Run]) -> Vec<&Run> {
    let is_over = |run: &Run| only_reads(run) && run.state == RunState::Ready && run.seen;
    runs.iter().filter(|run| !is_over(run)).collect()
}

/// How far it is. Whoever asks inside an effect hears of every step.
pub fn one(world: World, id: &RunId) -> Option<Run> {
    let crew = Crew::of(world);
    crew.runs
        .with(|runs| runs.iter().find(|run| run.run_id == *id).cloned())
}

pub(super) fn sheet(world: World) -> Option<Thing> {
    world
        .at
        .get_untracked()
        .thing
        .and_then(|key| world.thing(key))
        .filter(|thing| thing.id.with_value(|id| id == super::ATTENTION))
}

pub(crate) fn deciding(world: World) -> bool {
    world.at.track();
    sheet(world).is_some()
}

/// The question beside this agent already has its actions, including Stop.
pub fn answering(world: World, id: &RunId) -> bool {
    deciding(world)
        && Crew::of(world).current.with(|current| match current {
            Some(Decision::Question(group)) => group.members().any(|asked| asked.run == *id),
            _ => false,
        })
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

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use super::*;
    use crate::world::agents::sample;

    #[test]
    fn a_question_is_over_once_its_answer_was_read_and_work_is_not() {
        let mut run = sample::kite();
        run.state = RunState::Ready;
        run.seen = true;
        assert_eq!(without_read(from_ref(&run)).len(), 1);
        run.may_change = MayChange::Nothing;
        assert!(without_read(from_ref(&run)).is_empty());
        run.seen = false;
        assert_eq!(without_read(from_ref(&run)).len(), 1);
    }
}
