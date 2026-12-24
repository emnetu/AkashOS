//! The only entry points for live actions. None are agent tools or GETs.

mod checkpoints;
mod code;
pub(super) mod pulls;

use akash_live::Error;
use akash_proto::{
    OpenFile, PartialInput, ProjectEntry, ProjectFile, ProjectPath, ProjectRef, Repository,
    TerminalClose, TerminalInput, TerminalOpen, TerminalResize, TerminalSession,
};
use akash_run::Day;
use axum::{
    Json,
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::post,
};

use super::{Routes, SMALL, Shared};
use crate::reply::{Body, Fault, Reply};

pub(super) fn routes(api: Routes) -> Routes {
    let api = pulls::routes(checkpoints::routes(code::routes(api)));
    api.route("/api/live/terminal/open", post(open).layer(SMALL))
        .route("/api/live/terminal/input", post(input).layer(SMALL))
        .route("/api/live/terminal/resize", post(resize).layer(SMALL))
        .route("/api/live/terminal/close", post(close).layer(SMALL))
        .route("/api/live/list", post(list).layer(SMALL))
        .route("/api/live/read", post(read).layer(SMALL))
        .route("/api/live/repository", post(repository).layer(SMALL))
}

/// Stands before everything here while the sample day plays, except its pull requests. It has
/// no projects, and "has ended" would be the wrong reason.
pub(super) async fn no_files(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/api/live/") || path.starts_with("/api/live/pulls") {
        return next.run(request).await;
    }
    Fault::new(StatusCode::UNPROCESSABLE_ENTITY, Day::NO_FILES).into_response()
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let status = match error {
            Error::Ended => StatusCode::GONE,
            Error::PartialInput { .. } => StatusCode::REQUEST_TIMEOUT,
            Error::Input
            | Error::Size
            | Error::Binary
            | Error::Encoding
            | Error::InvalidEdit
            | Error::InvalidWatch
            | Error::HistoryLine
            | Error::GitGrant
            | Error::Repository
            | Error::Query => StatusCode::UNPROCESSABLE_ENTITY,
            Error::Busy => StatusCode::TOO_MANY_REQUESTS,
            Error::Terminal | Error::TerminalBlocked | Error::UnconfirmedInput => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Error::Id | Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
            Error::Checkpoint(ref error) => checkpoints::status(error),
            Error::NoWayBack(_) => StatusCode::FAILED_DEPENDENCY,
            Error::Denied | Error::Private | Error::FolderBlocked => StatusCode::FORBIDDEN,
            Error::Missing | Error::NoUndo => StatusCode::NOT_FOUND,
            Error::Conflict
            | Error::OpenTerminal { .. }
            | Error::Superseded
            | Error::NameTaken
            | Error::NotEmpty
            | Error::FolderNotKept
            | Error::FolderInterrupted(_) => StatusCode::CONFLICT,
            Error::Limit | Error::LargeFile => StatusCode::PAYLOAD_TOO_LARGE,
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

async fn read(State(s): Shared, Body(request): Body<OpenFile>) -> Reply<Json<ProjectFile>> {
    Ok(Json(s.live.read(request).await?))
}

async fn repository(State(s): Shared, Body(request): Body<ProjectRef>) -> Reply<Json<Repository>> {
    Ok(Json(s.live.repository(request).await?))
}
