//! Memory management and automatic receipts for the authenticated window.

mod asking;
pub(super) use asking::prepare;

use std::sync::Arc;

use akash_memory::{Error, Memories};
use akash_proto::{
    ConfirmForget, ConfirmGuess, Forget, Memory, MemoryConsent, MemoryId, MemoryQuery, RecallQuery,
    Remember, Remembered, StreamEvent,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::stream::{self, BoxStream, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use super::{Routes, SMALL, Shared, WHOLE_ITEMS, wait};
use crate::{
    Services,
    reply::{Body, Fault, Reply},
};

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/memory/status", post(status).layer(SMALL))
        .route("/api/memory/leave", post(leave).layer(SMALL))
        .route("/api/memory/consent", post(consent).layer(SMALL))
        .route("/api/memory/remember", post(remember).layer(SMALL))
        .route("/api/memory/confirm-guess", post(guess).layer(SMALL))
        .route("/api/memory/correct/{id}", post(correct).layer(SMALL))
        .route("/api/memory/search", post(search).layer(SMALL))
        .route("/api/memory/recall", post(recall).layer(SMALL))
        .route("/api/memory/export", post(export).layer(SMALL))
        .route(
            "/api/memory/import/preview",
            post(preview_import).layer(WHOLE_ITEMS),
        )
        .route("/api/memory/import", post(import).layer(WHOLE_ITEMS))
        .route("/api/memory/forget/preview", post(preview).layer(SMALL))
        .route("/api/memory/forget", post(forget).layer(SMALL))
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let status = match error {
            Error::Missing => StatusCode::NOT_FOUND,
            Error::Exists | Error::Changed | Error::Off | Error::NotAGuess => StatusCode::CONFLICT,
            Error::Secret
            | Error::Invalid
            | Error::InvalidFile
            | Error::InvalidQuestion
            | Error::Expired
            | Error::Full => StatusCode::UNPROCESSABLE_ENTITY,
            Error::Storage(_) | Error::Kernel(_) => {
                tracing::error!(%error, "could not access memories");
                return Self::internal();
            }
            Error::Locked | Error::Interrupted => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self::new(status, error.to_string())
    }
}

async fn access<T: IntoResponse>(
    s: Arc<Services>,
    work: impl FnOnce(&Memories) -> akash_memory::Result<T> + Send + 'static,
) -> Reply<Response> {
    wait(s, move |s| {
        // The history route holds the same lock over an undo.
        let _alone = s.alone();
        match work(&s.memories) {
            Ok(answer) => Ok(answer.into_response()),
            Err(Error::Off) => {
                Ok((StatusCode::CONFLICT, Json(Memories::not_saved())).into_response())
            }
            Err(error) => Err(error.into()),
        }
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

async fn status(State(s): Shared, _: Body<Empty>) -> Reply<Response> {
    access(s, |m| m.status().map(Json)).await
}

async fn leave(State(s): Shared, _: Body<Empty>) -> Reply<Json<Vec<Remembered>>> {
    crate::conversation::finish(s, None).await.map(Json)
}

async fn consent(State(s): Shared, Body(choice): Body<MemoryConsent>) -> Reply<Response> {
    access(s.clone(), move |m| {
        if !choice.notices() {
            s.conversation.cancel();
        }
        m.set_consent(choice)?;
        m.status().map(Json)
    })
    .await
}

async fn remember(State(s): Shared, Body(fact): Body<Remember>) -> Reply<Response> {
    access(s.clone(), move |m| {
        let saved = m.remember(fact)?;
        s.conversation.saved(std::slice::from_ref(&saved));
        Ok(Json(saved))
    })
    .await
}

async fn guess(State(s): Shared, Body(yes): Body<ConfirmGuess>) -> Reply<Response> {
    access(s.clone(), move |m| {
        let saved = m.confirm_guess(&yes.id)?;
        s.conversation.cancel();
        Ok(Json(saved))
    })
    .await
}

async fn correct(
    State(s): Shared,
    Path(id): Path<MemoryId>,
    Body(fact): Body<Remember>,
) -> Reply<Response> {
    access(s.clone(), move |m| {
        let saved = m.correct(id, fact)?;
        s.conversation.cancel();
        Ok(Json(saved))
    })
    .await
}

async fn search(State(s): Shared, Body(query): Body<MemoryQuery>) -> Reply<Response> {
    access(s, move |m| m.search(&query).map(Json)).await
}

async fn recall(State(s): Shared, Body(query): Body<RecallQuery>) -> Reply<Response> {
    access(s, move |m| {
        m.recall(&query.question, query.scope.project(), &query.related)
            .map(Json)
    })
    .await
}

async fn export(State(s): Shared, _: Body<Empty>) -> Reply<Response> {
    access(s, |m| {
        let file = [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"akash-memories.json\"",
        )];
        Ok((file, Json(m.export()?)))
    })
    .await
}

async fn preview_import(State(s): Shared, Body(file): Body<Vec<Memory>>) -> Reply<Response> {
    access(s, move |m| m.preview_import(&file).map(Json)).await
}

async fn import(State(s): Shared, Body(file): Body<Vec<Memory>>) -> Reply<Response> {
    access(s.clone(), move |m| {
        let saved = m.import(file)?;
        s.conversation.saved(&saved);
        Ok(Json(saved))
    })
    .await
}

async fn preview(State(s): Shared, Body(target): Body<Forget>) -> Reply<Response> {
    access(s, move |m| m.preview_forget(target).map(Json)).await
}

async fn forget(State(s): Shared, Body(yes): Body<ConfirmForget>) -> Reply<Response> {
    access(s.clone(), move |m| {
        m.forget(&yes.target, &yes.seen)?;
        s.conversation.cancel();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

pub(super) fn follow(s: Arc<Services>) -> BoxStream<'static, StreamEvent> {
    let saves = s.memory_saves.subscribe();
    stream::unfold((s, saves), |(s, mut saves)| async move {
        loop {
            let seq = match saves.recv().await {
                Ok(seq) => seq,
                Err(RecvError::Lagged(_)) => {
                    tracing::warn!("window missed memory receipts");
                    continue;
                }
                Err(RecvError::Closed) => return None,
            };
            let current = wait(s.clone(), move |s| {
                let _alone = s.alone();
                Ok(s.memories.current_receipt(seq)?)
            })
            .await;
            match current {
                Ok(Some(receipt)) => return Some((StreamEvent::Memory { receipt }, (s, saves))),
                Ok(None) => continue,
                Err(_) => tracing::error!("could not read a memory receipt"),
            }
        }
    })
    .boxed()
}
