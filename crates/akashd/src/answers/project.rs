//! What an agent answered about a project. It only read there, so there is nothing to
//! review: its report is the answer.

use akash_proto::{MayChange, RunId, RunState, ViewSpec};
use axum::http::StatusCode;

use super::passes;
use crate::{
    Services,
    reply::{Fault, Reply},
};

pub fn reply(services: &Services, run: &RunId) -> Reply<ViewSpec> {
    let not_now = |words: &str| Fault::new(StatusCode::CONFLICT, words);
    let told = services.runs.get(run)?;
    if told.run.may_change != MayChange::Nothing {
        return Err(not_now(
            "This agent had a task. Its work is what it answers.",
        ));
    }
    let review = services.runs.review(run)?;
    // Folders may have been opened or closed since then.
    let open = services.live.catalog().projects;
    let project = told.run.project_id.as_ref();
    let project = open
        .iter()
        .find(|open| project == Some(&open.project_id))
        .map(|open| &open.place);
    let view = akash_answers::reply(&told, &review, project)
        .ok_or_else(|| match told.run.state {
            RunState::Ready => not_now("It ended without an answer."),
            _ => not_now("There is no answer yet."),
        })?;
    passes(&view).then_some(view).ok_or_else(Fault::internal)
}
