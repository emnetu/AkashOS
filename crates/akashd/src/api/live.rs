//! The only entry points for live actions. None are agent tools or GETs.

use akash_live::Error;
use akash_proto::{
    PartialInput, ProjectEntry, ProjectFile, ProjectPath, ProjectRef, Repository, SaveFile,
    TerminalClose, TerminalCursor, TerminalInput, TerminalOpen, TerminalResize, TerminalSession,
    WatchFile,
};
use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::stream;

use super::{Routes, SMALL, Shared};
use crate::reply::{Body, Fault, Reply};

pub(super) fn routes(api: Routes) -> Routes {
    // Up to 256 KiB of text, including worst-case JSON escapes and the revision.
    const FILE: DefaultBodyLimit = DefaultBodyLimit::max(2 << 20);
    api.route("/api/live/terminal/open", post(open).layer(SMALL))
        .route("/api/live/terminal/input", post(input).layer(SMALL))
        .route("/api/live/terminal/resize", post(resize).layer(SMALL))
        .route("/api/live/terminal/stream", post(stream).layer(SMALL))
        .route("/api/live/terminal/close", post(close).layer(SMALL))
        .route("/api/live/list", post(list).layer(SMALL))
        .route("/api/live/read", post(read).layer(SMALL))
        .route("/api/live/save", post(save).layer(FILE))
        .route("/api/live/watch", post(watch).layer(SMALL))
        .route("/api/live/repository", post(repository).layer(SMALL))
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let status = match error {
            Error::Ended => StatusCode::GONE,
            Error::PartialInput { .. } => StatusCode::REQUEST_TIMEOUT,
            Error::Input | Error::Size | Error::Binary | Error::Repository => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Error::Busy => StatusCode::TOO_MANY_REQUESTS,
            Error::Terminal => StatusCode::SERVICE_UNAVAILABLE,
            Error::Id | Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
            Error::Denied => StatusCode::FORBIDDEN,
            Error::Missing => StatusCode::NOT_FOUND,
            Error::Conflict => StatusCode::CONFLICT,
            Error::Limit => StatusCode::PAYLOAD_TOO_LARGE,
        };
        Self::new(status, error.to_string())
    }
}

async fn open(State(s): Shared, Body(request): Body<TerminalOpen>) -> Reply<Json<TerminalSession>> {
    Ok(Json(s.live.open(request).await?))
}

async fn input(State(s): Shared, Body(request): Body<TerminalInput>) -> Reply<Response> {
    match s.live.input(request).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(error @ Error::PartialInput { written, total }) => Ok((
            StatusCode::REQUEST_TIMEOUT,
            Json(PartialInput {
                written,
                total,
                message: error.to_string(),
            }),
        )
            .into_response()),
        Err(error) => Err(error.into()),
    }
}

async fn resize(State(s): Shared, Body(request): Body<TerminalResize>) -> Reply<StatusCode> {
    s.live.resize(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn close(State(s): Shared, Body(request): Body<TerminalClose>) -> Reply<StatusCode> {
    s.live.close(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(
    State(s): Shared,
    Body(request): Body<ProjectPath>,
) -> Reply<Json<Vec<ProjectEntry>>> {
    Ok(Json(s.live.list(request).await?))
}

async fn read(State(s): Shared, Body(request): Body<ProjectPath>) -> Reply<Json<ProjectFile>> {
    Ok(Json(s.live.read(request).await?))
}

async fn save(State(s): Shared, Body(request): Body<SaveFile>) -> Reply<Json<ProjectFile>> {
    Ok(Json(s.live.save(request).await?))
}

async fn watch(State(s): Shared, Body(request): Body<WatchFile>) -> Reply<Response> {
    Ok(match s.live.watch(request).await? {
        Some(file) => Json(file).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

async fn repository(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<Json<Repository>> {
    Ok(Json(s.live.repository(request).await?))
}

async fn stream(State(s): Shared, Body(request): Body<TerminalCursor>) -> Reply<Response> {
    let listener = s.live.listen(request)?;
    let lines = stream::unfold(listener, |mut listener| async move {
        let event = listener.next_event().await?;
        let line = serde_json::to_vec(&event).map(|mut json| {
            json.push(b'\n');
            json
        });
        Some((line, listener))
    });
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
        .into_response())
}
