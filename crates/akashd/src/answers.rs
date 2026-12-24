//! Answers from what AkashOS keeps itself. This reads what a question needs, and
//! `akash_answers` says it. No model takes part, and mail is never asked.

mod agents;
mod computer;
mod kept;
mod needs;
mod project;
mod stopped;

use std::sync::Arc;

use akash_agent::about;
use akash_answers::{Answer, Clock, Question, unseen, uses};
use akash_proto::{AgentEvent, Ask, AskRequest, DrillTarget, Stage, ViewSpec};
use tokio::{sync::mpsc, task::spawn_blocking};

use crate::Services;

pub use kept::renew;
pub use project::reply;

/// `false` when the question is about something else. Nothing was sent then.
pub async fn answer(
    services: &Arc<Services>,
    request: &AskRequest,
    out: &mpsc::Sender<AgentEvent>,
) -> bool {
    let (Ask::Request { request: asked }
    | Ask::Drill {
        target: DrillTarget::Ask { request: asked },
    }) = &request.ask
    else {
        return false;
    };
    let Some(question) = about(asked, request.beside.as_ref()) else {
        return false;
    };
    let clock = Clock {
        now_ms: services.kernel.now_ms(),
        utc_offset_min: request.utc_offset_min,
    };
    let gathering = AgentEvent::Thinking {
        stage: Stage::Gathering,
    };
    // Nobody listens any more when a send fails, and then this is stopped as well.
    let _ = out.send(gathering).await;
    let answer = match question {
        Question::Stopped(day) => stopped::stopped(services, day, clock).await,
        Question::Agents(day) => agents::agents(services, day, clock).await,
        Question::Needs { who } => needs::needs(services, who, clock).await,
        Question::Computer => computer::computer(services, clock).await,
        Question::Uses(_) => Some(uses()),
        Question::Unseen(subject) => Some(unseen(subject)),
    };
    // The stream ends by itself, and without a view it says that this didn't work.
    if let Some(view) = answer.and_then(|answer| finish(services, answer, asked, clock)) {
        let _ = out.send(AgentEvent::View { view, coming: None }).await;
    }
    true
}

fn finish(services: &Services, answer: Answer, asked: &str, clock: Clock) -> Option<ViewSpec> {
    let mut entropy = [0; 16];
    services.kernel.fill_random(&mut entropy).ok()?;
    let id = format!("v-{:032x}", u128::from_be_bytes(entropy));
    let view = answer.view(id, asked.into(), clock);
    passes(&view).then_some(view)
}

fn passes(view: &ViewSpec) -> bool {
    let Err(faults) = akash_cards::check_view(view) else {
        return true;
    };
    // Only what is wrong. Where it is can be a name out of somebody's project.
    let problems: Vec<_> = faults.into_iter().map(|fault| fault.problem).collect();
    tracing::error!(?problems, "an answer from records was refused");
    false
}

/// Reading files and stores waits, so it runs where waiting is allowed.
async fn wait<T: Send + 'static>(
    services: &Arc<Services>,
    work: impl FnOnce(&Services) -> T + Send + 'static,
) -> Option<T> {
    let services = services.clone();
    spawn_blocking(move || work(&services)).await.ok()
}
