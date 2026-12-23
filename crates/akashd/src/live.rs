//! The only entry points for live actions. None are agent tools or GETs.

use std::sync::Arc;

use akash_live::Error;
use akash_proto::{
    TerminalClose, TerminalCursor, TerminalInput, TerminalOpen, TerminalResize, TerminalSession,
};
use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::stream;

use crate::{
    Services,
    reply::{Body, Fault, Reply},
};

type Shared = State<Arc<Services>>;

pub fn router() -> Router<Arc<Services>> {
    Router::new()
        .route("/terminal/open", post(open))
        .route("/terminal/input", post(input))
        .route("/terminal/resize", post(resize))
        .route("/terminal/stream", post(stream))
        .route("/terminal/close", post(close))
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let status = match error {
            Error::Ended => StatusCode::GONE,
            Error::Input | Error::Size => StatusCode::UNPROCESSABLE_ENTITY,
            Error::Busy => StatusCode::TOO_MANY_REQUESTS,
            Error::Terminal => StatusCode::SERVICE_UNAVAILABLE,
            Error::Id => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

async fn open(State(s): Shared, Body(request): Body<TerminalOpen>) -> Reply<Json<TerminalSession>> {
    Ok(Json(s.live.open(request).await?))
}

async fn input(State(s): Shared, Body(request): Body<TerminalInput>) -> Reply<StatusCode> {
    s.live.input(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn resize(State(s): Shared, Body(request): Body<TerminalResize>) -> Reply<StatusCode> {
    s.live.resize(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn close(State(s): Shared, Body(request): Body<TerminalClose>) -> Reply<StatusCode> {
    s.live.close(request).await?;
    Ok(StatusCode::NO_CONTENT)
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
