use akash_live::SaveOutcome;
use akash_proto::{
    BranchList, CompareProject, CreatePath, DeletePath, FileRevision, HistoryPage, ProjectDiff,
    ProjectFile, ProjectHistory, ProjectRef, ProjectSearch, RenamePath, SaveFile, SearchMore,
    SearchPage,
};
use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};

use super::{Body, Reply, Routes, SMALL, Shared};

pub(super) fn routes(api: Routes) -> Routes {
    // 256 KiB of text, including worst-case JSON escapes and the revision.
    const FILE: DefaultBodyLimit = DefaultBodyLimit::max(2 << 20);
    api.route("/api/live/search", post(search).layer(SMALL))
        .route("/api/live/search/more", post(more).layer(SMALL))
        .route("/api/live/diff", post(diff).layer(SMALL))
        .route("/api/live/history", post(history).layer(SMALL))
        .route("/api/live/branches", post(branches).layer(SMALL))
        .route("/api/live/save", post(save).layer(FILE))
        .route("/api/live/undo", post(undo).layer(SMALL))
        .route("/api/live/create", post(create).layer(FILE))
        .route("/api/live/rename", post(rename).layer(SMALL))
        .route("/api/live/delete", post(delete).layer(SMALL))
}

async fn search(State(s): Shared, Body(request): Body<ProjectSearch>) -> Reply<Json<SearchPage>> {
    Ok(Json(s.live.search(request).await?))
}

async fn more(State(s): Shared, Body(request): Body<SearchMore>) -> Reply<Json<SearchPage>> {
    Ok(Json(s.live.search_more(request).await?))
}

async fn diff(State(s): Shared, Body(request): Body<CompareProject>) -> Reply<Json<ProjectDiff>> {
    Ok(Json(s.live.diff(request).await?))
}

async fn history(
    State(s): Shared,
    Body(request): Body<ProjectHistory>,
) -> Reply<Json<HistoryPage>> {
    Ok(Json(s.live.history(request).await?))
}

async fn branches(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<Json<BranchList>> {
    Ok(Json(s.live.branches(request).await?))
}

fn outcome(result: SaveOutcome) -> Response {
    match result {
        SaveOutcome::Saved(file) => Json(file).into_response(),
        SaveOutcome::Conflict(conflict) => (StatusCode::CONFLICT, Json(conflict)).into_response(),
    }
}

async fn save(State(s): Shared, Body(request): Body<SaveFile>) -> Reply<Response> {
    Ok(outcome(s.live.save(request).await?))
}

async fn undo(State(s): Shared, Body(request): Body<FileRevision>) -> Reply<Response> {
    Ok(outcome(s.live.undo_save(request).await?))
}

fn edited(file: Option<ProjectFile>) -> Response {
    match file {
        Some(file) => Json(file).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

async fn create(State(s): Shared, Body(request): Body<CreatePath>) -> Reply<Response> {
    Ok(edited(s.live.create(request).await?))
}

async fn rename(State(s): Shared, Body(request): Body<RenamePath>) -> Reply<Response> {
    Ok(edited(s.live.rename(request).await?))
}

async fn delete(State(s): Shared, Body(request): Body<DeletePath>) -> Reply<StatusCode> {
    s.live.delete(request).await?;
    Ok(StatusCode::NO_CONTENT)
}
