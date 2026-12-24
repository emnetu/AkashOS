//! Pull requests: what waits, and what the person decides about one. No agent reaches any of
//! this. So far only the sample day has some.

use std::{collections::HashMap, sync::Arc, time::Duration};

use akash_proto::{
    AllowGitHub, DoPull, PlanPull, ProjectRef, PullDone, PullFiles, PullPlan, PullRequests,
    ReadPullFiles, SetPullPlaces, StreamEvent,
};
use akash_run::Day;
use axum::{Json, extract::State, http::StatusCode, routing::post};
use futures_util::stream::{self, BoxStream, StreamExt};
use tokio::time::sleep;

use super::{Body, Fault, Reply, Routes, SMALL, Shared};
use crate::{Services, api::wait};

/// Most of what agents do changes nothing here.
const PACE: Duration = Duration::from_millis(200);

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/live/pulls", post(list).layer(SMALL))
        .route("/api/live/pulls/again", post(list).layer(SMALL))
        .route("/api/live/pulls/allow", post(allow).layer(SMALL))
        .route("/api/live/pulls/places", post(places).layer(SMALL))
        .route("/api/live/pulls/files", post(files).layer(SMALL))
        .route("/api/live/pulls/plan", post(plan).layer(SMALL))
        .route("/api/live/pulls/do", post(decide).layer(SMALL))
}

fn day(s: &Services) -> Reply<&Day> {
    let not_yet = "AkashOS can't read pull requests from GitHub yet.";
    let not_yet = || Fault::new(StatusCode::NOT_IMPLEMENTED, not_yet);
    s.runs.day().ok_or_else(not_yet)
}

async fn list(State(s): Shared, Body(asked): Body<ProjectRef>) -> Reply<Json<PullRequests>> {
    wait(s, move |s| Ok(Json(day(s)?.pulls(&asked.project_id)?))).await
}

/// The day reads nothing from GitHub, so a yes or a no changes nothing in it.
async fn allow(State(s): Shared, Body(asked): Body<AllowGitHub>) -> Reply<Json<PullRequests>> {
    wait(s, move |s| Ok(Json(day(s)?.pulls(&asked.project_id)?))).await
}

async fn places(State(s): Shared, Body(asked): Body<SetPullPlaces>) -> Reply<Json<PullRequests>> {
    wait(s, move |s| Ok(Json(day(s)?.pull_places(&asked)?))).await
}

async fn files(State(s): Shared, Body(asked): Body<ReadPullFiles>) -> Reply<Json<PullFiles>> {
    wait(s, move |s| Ok(Json(day(s)?.pull_files(&asked)?))).await
}

async fn plan(State(s): Shared, Body(asked): Body<PlanPull>) -> Reply<Json<PullPlan>> {
    wait(s, move |s| Ok(Json(day(s)?.pull_plan(asked)?))).await
}

async fn decide(State(s): Shared, Body(yes): Body<DoPull>) -> Reply<Json<PullDone>> {
    wait(s, move |s| Ok(Json(day(s)?.pull_do(&yes)?))).await
}

/// Every project once, and then whichever has changed. It never ends by itself, because the
/// window follows other things over the same stream.
pub(in crate::api) fn follow(s: Arc<Services>) -> BoxStream<'static, StreamEvent> {
    if s.runs.day().is_none() {
        return stream::pending().boxed();
    }
    let changed = s.runs.changed();
    let begin = (s, changed, HashMap::new(), true);
    stream::unfold(begin, |(s, mut changed, mut known, first)| async move {
        if !first {
            changed.changed().await.ok()?;
            sleep(PACE).await;
        }
        changed.borrow_and_update();
        let mut lists = s.runs.day()?.all_pulls();
        lists.retain(|list| {
            let before = known.insert(list.project_id.clone(), list.version);
            before != Some(list.version)
        });
        let news = lists.into_iter().map(|list| StreamEvent::Pulls {
            project_id: list.project_id,
            version: list.version,
            as_of_ms: list.as_of_ms,
            looking: list.looking,
        });
        let news: Vec<_> = news.collect();
        Some((stream::iter(news), (s, changed, known, false)))
    })
    .flatten()
    .boxed()
}
