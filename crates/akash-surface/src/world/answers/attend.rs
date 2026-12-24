//! Whose answer it is, and whether somebody stands in front of it.

use akash_proto::{ProjectId, ProviderId, Run, RunId, RunRef, RunState};
use akash_space::Rect;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Asks, Body, State,
    project::{self, Asked, author, is_last},
};
use crate::{
    live,
    world::{
        agents::reader,
        state::{Thing, World},
    },
};

/// So much of an answer has to be in the view for someone to have its sentence.
const SENTENCE: f64 = 160.0;

impl Body {
    /// Whom the person let read for it.
    pub fn allowed(self) -> Option<ProviderId> {
        self.asks.with_value(|asks| match asks {
            Asks::Reader(asked) => asked.allowed,
            Asks::Service(_) => None,
        })
    }

    /// Somebody reads for it already.
    pub(super) fn read_by(world: World, run: &Run) -> Self {
        let mut body = Self::new(world, Asks::Reader(Asked::of(run)));
        body.asked = false;
        body.state.set(State::Reading(Some(run.run_id.clone())));
        body
    }

    /// Who reads for the answer, while there is none.
    pub fn reads(self) -> Option<RunId> {
        self.state.with(|state| match state {
            State::Reading(run) => run.clone(),
            _ => None,
        })
    }

    /// Whether somebody reads for it at this moment.
    pub(super) fn is_read_for(self, world: World) -> bool {
        let run = self.reads().and_then(|run| reader::one(world, &run));
        run.is_some_and(|run| run.state == RunState::Working)
    }

    /// Whether the last thing they were asked is answered here, or will be.
    pub(super) fn is_of(self, run: &Run) -> bool {
        self.state.with_untracked(|state| match state {
            State::Reading(id) => id.as_ref() == Some(&run.run_id),
            State::There(view) => is_last(view, run),
            _ => false,
        })
    }

    /// Who gave the answer, if they can hear another question about this project.
    pub(super) fn answered_by(self, world: World, project: &ProjectId) -> Option<RunId> {
        let run = self.state.with_untracked(|state| match state {
            State::There(view) => author(view),
            _ => None,
        })?;
        let run = untrack(|| reader::one(world, &run))?;
        let can = run.state == RunState::Ready && run.project_id.as_ref() == Some(project);
        can.then_some(run.run_id)
    }

    /// While somebody stands here the flag needn't say that there is an answer. Once they
    /// have it in front of them, the service knows that they have seen it.
    pub(super) fn attend(self, world: World, thing: Thing) {
        let here = Memo::new(move |_| {
            if world.sample_day.get().is_some() || !is_in_sight(world, thing) {
                return None;
            }
            self.state.with(|state| match state {
                State::Reading(run) => Some((run.clone()?, false)),
                State::There(view) => {
                    let run = reader::one(world, &author(view)?)?;
                    is_last(view, &run).then_some((run.run_id, !run.seen))
                }
                _ => None,
            })
        });
        let attended = world.answers.attended;
        Effect::new(move |_| {
            let here = here.get();
            attended.update(|all| {
                all.retain(|(at, _)| *at != thing.key);
                all.extend(here.iter().map(|(run, _)| (thing.key, run.clone())));
            });
            if let Some((run_id, true)) = here {
                spawn_local(async move {
                    if world.sample_day.get_untracked().is_some() {
                        return;
                    }
                    // The stream tells that it's seen. If this fails, the flag leads here.
                    let _ = live::post::<Run>("/api/run/seen", &RunRef { run_id }, None).await;
                });
            }
        });
        on_cleanup(move || {
            attended.try_update(|all| all.retain(|(at, _)| *at != thing.key));
        });
    }

    /// Somebody closed it. Whoever still reads for it goes on.
    pub(super) fn leave(self, world: World) {
        if let Some(run) = untrack(|| self.reads()) {
            project::left(world, &run);
        }
    }
}

/// Whether someone is at it, or has its sentence in view.
fn is_in_sight(world: World, thing: Thing) -> bool {
    if !world.inside.get() {
        return false;
    }
    if world.at.get().thing == Some(thing.key) {
        return true;
    }
    let rect = world.rect(thing);
    let sentence = Rect {
        h: SENTENCE.min(rect.h),
        ..rect
    };
    let view = world.view.ahead.get();
    view.eye(world.view.screen()).holds(&sentence)
}
