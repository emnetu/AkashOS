//! What the person does with agents. An agent itself can't reach any of this.

use akash_proto::{
    ChangeRules, MadeList, MadePage, MadeQuery, PageOf, PictureOf, ProjectRef, Run, RunAnswer,
    RunAnswerUndo, RunApply, RunCursor, RunDetail, RunFile, RunNews, RunPath, RunPlan, RunPreview,
    RunRef, RunResult, RunResume, RunReview, RunRules, RunSaid, RunSay, RunSince, RunStart,
    RunUnsay, RunUpdates, StreamEvent, ViewSpec,
};
use akash_run::Error;
use axum::{
    Json,
    body::Body as Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::stream::{self, BoxStream, StreamExt};
use std::{sync::Arc, time::Duration};
use tokio::time::sleep;

use super::{Routes, SMALL, Shared, wait};
use crate::{
    Services, answers,
    reply::{Body, Fault, Reply},
};

/// Agents speak a word at a time. The window hears of it ten times a second.
const PACE: Duration = Duration::from_millis(100);

pub(super) fn routes(api: Routes) -> Routes {
    // The script of a practice run can hold whole files, and a choice every place of a result.
    const LARGE: DefaultBodyLimit = DefaultBodyLimit::max(1 << 20);
    api.route("/api/run/preview", post(preview).layer(LARGE))
        .route("/api/run/rules", post(rules).layer(SMALL))
        .route("/api/run/rules/change", post(change_rules).layer(LARGE))
        .route("/api/run/start", post(start).layer(LARGE))
        .route("/api/run/updates", post(updates).layer(SMALL))
        .route("/api/run/get", post(get).layer(SMALL))
        .route("/api/run/answer", post(answer).layer(SMALL))
        .route("/api/run/answer/undo", post(undo_answer).layer(SMALL))
        .route("/api/run/stop", post(stop).layer(SMALL))
        .route("/api/run/seen", post(seen).layer(SMALL))
        .route("/api/run/resume", post(resume).layer(SMALL))
        .route("/api/run/review", post(review).layer(SMALL))
        .route("/api/run/reply", post(reply).layer(SMALL))
        .route("/api/run/file", post(file).layer(SMALL))
        .route("/api/run/apply", post(apply).layer(LARGE))
        .route("/api/run/undo", post(undo).layer(SMALL))
        .route("/api/run/remove", post(remove).layer(SMALL))
        .route("/api/run/say", post(say).layer(SMALL))
        .route("/api/run/unsay", post(unsay).layer(SMALL))
        .route("/api/run/made", post(made).layer(SMALL))
        .route("/api/run/picture", post(picture).layer(SMALL))
        .route("/api/run/page", post(page).layer(SMALL))
        .route("/api/run/since", post(since).layer(SMALL))
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let status = match error {
            Error::Missing(_) => StatusCode::NOT_FOUND,
            Error::Conflict(_) => StatusCode::CONFLICT,
            Error::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Error::Full(_) => StatusCode::TOO_MANY_REQUESTS,
            Error::Store(_) => {
                tracing::error!(%error, "agents failed");
                return Self::internal();
            }
        };
        Self::new(status, error.to_string())
    }
}

async fn preview(State(s): Shared, Body(plan): Body<RunPlan>) -> Reply<Json<RunPreview>> {
    wait(s, move |s| Ok(Json(s.runs.preview(plan)?))).await
}

async fn rules(State(s): Shared, Body(project): Body<ProjectRef>) -> Reply<Json<RunRules>> {
    wait(s, move |s| Ok(Json(s.runs.rules(&project.project_id)?))).await
}

async fn change_rules(State(s): Shared, Body(change): Body<ChangeRules>) -> Reply<Json<RunRules>> {
    wait(s, move |s| Ok(Json(s.runs.change_rules(&change)?))).await
}

async fn start(State(s): Shared, Body(request): Body<RunStart>) -> Reply<Json<Run>> {
    wait(s, move |s| Ok(Json(s.runs.start(request)?))).await
}

async fn updates(State(s): Shared, Body(cursor): Body<RunCursor>) -> Json<RunUpdates> {
    Json(s.runs.since(cursor.after))
}

async fn get(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<RunDetail>> {
    wait(s, move |s| Ok(Json(s.runs.get(&run.run_id)?))).await
}

async fn answer(State(s): Shared, Body(request): Body<RunAnswer>) -> Reply<Json<Run>> {
    wait(s, move |s| Ok(Json(s.runs.answer(request)?))).await
}

async fn undo_answer(
    State(s): Shared,
    Body(request): Body<RunAnswerUndo>,
) -> Reply<Json<RunUpdates>> {
    wait(s, move |s| {
        let day = s.runs.day().ok_or(Error::Invalid(
            "You can only take back an answer in the sample day.",
        ))?;
        Ok(Json(day.undo_answer(request)?))
    })
    .await
}

async fn stop(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<Run>> {
    wait(s, move |s| Ok(Json(s.runs.stop(&run.run_id)?))).await
}

async fn seen(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<Run>> {
    wait(s, move |s| Ok(Json(s.runs.seen(&run.run_id)?))).await
}

async fn resume(State(s): Shared, Body(request): Body<RunResume>) -> Reply<Json<Run>> {
    wait(s, move |s| Ok(Json(s.runs.resume(request)?))).await
}

async fn review(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<RunReview>> {
    wait(s, move |s| Ok(Json(s.runs.review(&run.run_id)?))).await
}

/// What it answered to a question, ready to be shown.
async fn reply(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<ViewSpec>> {
    wait(s, move |s| Ok(Json(answers::reply(s, &run.run_id)?))).await
}

async fn file(State(s): Shared, Body(request): Body<RunPath>) -> Reply<Json<RunFile>> {
    wait(s, move |s| Ok(Json(s.runs.file(&request)?))).await
}

async fn apply(State(s): Shared, Body(request): Body<RunApply>) -> Reply<Json<RunResult>> {
    wait(s, move |s| Ok(Json(s.runs.apply(&request)?))).await
}

async fn undo(State(s): Shared, Body(run): Body<RunRef>) -> Reply<Json<RunResult>> {
    wait(s, move |s| Ok(Json(s.runs.undo(&run.run_id)?))).await
}

async fn remove(State(s): Shared, Body(run): Body<RunRef>) -> Reply<StatusCode> {
    wait(s, move |s| Ok(s.runs.remove(&run.run_id)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn say(State(s): Shared, Body(words): Body<RunSay>) -> Reply<Json<RunSaid>> {
    wait(s, move |s| Ok(Json(s.runs.say(words)?))).await
}

async fn unsay(State(s): Shared, Body(words): Body<RunUnsay>) -> Reply<Json<RunSaid>> {
    wait(s, move |s| Ok(Json(s.runs.unsay(&words)?))).await
}

async fn made(State(s): Shared, Body(asked): Body<MadeQuery>) -> Reply<Json<MadeList>> {
    wait(s, move |s| Ok(Json(s.runs.made(&asked)?))).await
}

async fn picture(State(s): Shared, Body(asked): Body<PictureOf>) -> Reply<Response> {
    wait(s, move |s| {
        let drawn = s.runs.picture(&asked)?;
        let kind = [(header::CONTENT_TYPE, drawn.mime)];
        Ok((kind, Bytes::from(drawn.bytes)).into_response())
    })
    .await
}

async fn page(State(s): Shared, Body(asked): Body<PageOf>) -> Reply<Json<MadePage>> {
    wait(s, move |s| Ok(Json(s.runs.page(&asked.made_id)?))).await
}

async fn since(State(s): Shared, Body(asked): Body<RunSince>) -> Reply<Json<RunNews>> {
    wait(s, move |s| Ok(Json(s.runs.news(asked)))).await
}

/// Answers at once, so that a window also learns that there are no runs.
pub(super) fn follow(s: Arc<Services>, cursor: RunCursor) -> BoxStream<'static, StreamEvent> {
    let changed = s.runs.changed();
    let begin = (s, changed, cursor.after, true);
    stream::unfold(begin, |(s, mut changed, after, first)| async move {
        if !first {
            sleep(PACE).await;
        }
        loop {
            changed.borrow_and_update();
            let updates = s.runs.since(after);
            if first || !updates.runs.is_empty() || updates.present.is_some() {
                let next = (s, changed, updates.cursor, false);
                return Some((StreamEvent::Runs(updates), next));
            }
            changed.changed().await.ok()?;
        }
    })
    .boxed()
}
