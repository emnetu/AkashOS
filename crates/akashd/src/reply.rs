//! The shapes every answer takes: typed JSON, a plain-language fault, or a file.

use std::hash::{DefaultHasher, Hash, Hasher};

use akash_agent::AgentError;
use akash_fs::FsError;
use akash_proto::ApiError;
use axum::{
    Json,
    body::Bytes,
    extract::{FromRequest, Request, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;

pub type Reply<T> = Result<T, Fault>;

const NOT_UNDERSTOOD: &str = "AkashOS did not understand that request.";

/// What went wrong, in words the person can read.
#[derive(Debug)]
pub struct Fault {
    status: StatusCode,
    message: String,
}

impl Fault {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn missing() -> Self {
        Self::new(StatusCode::NOT_FOUND, "There is nothing here.")
    }

    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong inside AkashOS.",
        )
    }
}

impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        let message = self.message;
        (self.status, Json(ApiError { message })).into_response()
    }
}

impl From<FsError> for Fault {
    fn from(error: FsError) -> Self {
        tracing::error!(error = describe(&error), "the filesystem failed");
        Self::internal()
    }
}

impl From<AgentError> for Fault {
    fn from(error: AgentError) -> Self {
        match error {
            AgentError::Fs(error) => error.into(),
            AgentError::Provider(message) => Self::new(StatusCode::BAD_GATEWAY, message),
        }
    }
}

/// Parser messages can quote what they were reading, so for a damaged record the log
/// says where the damage is and not what was there.
pub fn describe(error: &FsError) -> String {
    match error {
        FsError::Damaged(error) => format!(
            "damaged record: {:?} error at line {}, column {}",
            error.classify(),
            error.line(),
            error.column()
        ),
        other => other.to_string(),
    }
}

/// The router turns some requests away by itself, with an empty or technical body.
/// Every error reaches the surface as an [`ApiError`], so those get words too.
pub fn explained(response: Response) -> Response {
    let status = response.status();
    let has_words = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|kind| kind == "application/json" || kind == "text/html; charset=utf-8");
    if has_words || !(status.is_client_error() || status.is_server_error()) {
        return response;
    }
    let mut fault = Fault::new(status, NOT_UNDERSTOOD).into_response();
    if let Some(allowed) = response.headers().get(header::ALLOW) {
        fault.headers_mut().insert(header::ALLOW, allowed.clone());
    }
    fault
}

/// A JSON body. What was wrong with a bad one is never repeated back or logged, because
/// it may hold a credential.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Fault;

    async fn from_request(request: Request, state: &S) -> Reply<Self> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            Err(rejection) => Err(Fault::new(
                rejection.status(),
                match rejection {
                    JsonRejection::BytesRejection(_) => "That is more than AkashOS can take in.",
                    _ => NOT_UNDERSTOOD,
                },
            )),
        }
    }
}

/// Answers with a file, or with word that the browser's copy is still good.
pub fn file(asked: &HeaderMap, mime: &str, cache: &'static str, body: Bytes) -> Response {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    let tag = format!("\"{:016x}\"", hasher.finish());
    let known = asked
        .get(header::IF_NONE_MATCH)
        .and_then(|tags| tags.to_str().ok())
        .is_some_and(|tags| {
            tags.split(',')
                .any(|known| known.trim().trim_start_matches("W/") == tag)
        });
    let headers = [
        (header::ETAG, HeaderValue::try_from(tag)),
        (header::CACHE_CONTROL, Ok(HeaderValue::from_static(cache))),
        (header::CONTENT_TYPE, HeaderValue::try_from(mime)),
    ]
    .map(|(name, value)| {
        let plain = HeaderValue::from_static("application/octet-stream");
        (name, value.unwrap_or(plain))
    });
    match known {
        true => (StatusCode::NOT_MODIFIED, headers).into_response(),
        false => (headers, body).into_response(),
    }
}
