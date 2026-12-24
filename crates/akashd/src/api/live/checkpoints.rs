//! What a project can go back to, and the way there.

use akash_checkpoints::Error;
use akash_proto::{
    Checkpoint, KeepCheckpoint, PreviewRestore, ProjectRef, RestorePreview, RestoreProject,
    Restored,
};
use axum::{Json, extract::State, http::StatusCode, routing::post};

use super::{Body, Reply, Routes, SMALL, Shared};

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/live/checkpoints", post(list).layer(SMALL))
        .route("/api/live/checkpoints/save", post(save).layer(SMALL))
        .route("/api/live/checkpoints/keep", post(keep).layer(SMALL))
        .route("/api/live/checkpoints/preview", post(preview).layer(SMALL))
        .route("/api/live/checkpoints/restore", post(restore).layer(SMALL))
        .route("/api/live/checkpoints/dismiss", post(dismiss).layer(SMALL))
}

pub(super) fn status(error: &Error) -> StatusCode {
    match error {
        Error::Gone | Error::NotKept(_) => StatusCode::NOT_FOUND,
        Error::Unreadable(_) => StatusCode::FORBIDDEN,
        Error::TooLarge(_) | Error::TooMany => StatusCode::PAYLOAD_TOO_LARGE,
        Error::Unsupported => StatusCode::NOT_IMPLEMENTED,
        Error::Full | Error::Short { .. } | Error::NoRoom => StatusCode::INSUFFICIENT_STORAGE,
        Error::NoFolder | Error::Locked | Error::Damaged | Error::Storage => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

async fn list(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<Json<Vec<Checkpoint>>> {
    Ok(Json(s.live.list_checkpoints(request).await?))
}

async fn save(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<Json<Checkpoint>> {
    Ok(Json(s.live.save_checkpoint(request).await?))
}

async fn keep(State(s): Shared, Body(request): Body<KeepCheckpoint>) -> Reply<StatusCode> {
    s.live.keep_checkpoint(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn preview(
    State(s): Shared,
    Body(request): Body<PreviewRestore>,
) -> Reply<Json<RestorePreview>> {
    Ok(Json(s.live.preview_restore(request).await?))
}

async fn restore(State(s): Shared, Body(request): Body<RestoreProject>) -> Reply<Json<Restored>> {
    Ok(Json(s.live.restore(request).await?))
}

async fn dismiss(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<StatusCode> {
    s.live.dismiss_restore(request).await?;
    Ok(StatusCode::NO_CONTENT)
}
