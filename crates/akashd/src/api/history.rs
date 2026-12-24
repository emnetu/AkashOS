//! Changing one setting, deleting an item, what changed, and taking a change back.

use akash_proto::{
    Actor, ChangeSetting, History, HistoryQuery, HistoryTarget, HistoryVersion, ItemId, PastChange,
    Placement, Setting, UndoOutcome,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use serde::Deserialize;

use super::{Routes, SMALL, Shared, unusable, wait};
use crate::reply::{Body, Fault, Reply};

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/setting", post(set).layer(SMALL))
        .route("/api/item/{id}", delete(remove))
        .route("/api/history", get(history))
        .route("/api/history/next", get(next))
        .route("/api/history/{seq}/undo", post(undo))
}

async fn set(
    State(services): Shared,
    Body(change): Body<ChangeSetting>,
) -> Reply<Json<Option<PastChange>>> {
    if !change.to.usable() {
        return Err(unusable());
    }
    wait(services, move |services| {
        let _alone = services.alone();
        let person = services.fs.by(Actor::Person);
        let provider = match change.to {
            Setting::Provider(id) => Some(id),
            _ => None,
        };
        let recorded = person.set(change.to, change.continues)?;
        if let Some(provider) = provider {
            services.agent.warm(provider);
        }
        Ok(Json(recorded))
    })
    .await
}

async fn remove(State(services): Shared, Path(id): Path<ItemId>) -> Reply<Json<PastChange>> {
    wait(services, move |services| {
        let _alone = services.alone();
        let deleted = services.fs.by(Actor::Person).remove(&id)?;
        Ok(Json(deleted.ok_or_else(Fault::missing)?))
    })
    .await
}

async fn history(
    State(services): Shared,
    Query(query): Query<HistoryQuery>,
) -> Reply<Json<History>> {
    wait(services, move |services| {
        Ok(Json(services.fs.history(&query)?))
    })
    .await
}

#[derive(Deserialize)]
struct Next {
    #[serde(default)]
    back: bool,
}

/// What "undo" means without saying more, and what "bring it back" means: the change to undo,
/// and the one that was undone last.
async fn next(
    State(services): Shared,
    Query(next): Query<Next>,
) -> Reply<Json<Option<PastChange>>> {
    wait(services, move |services| {
        Ok(Json(match next.back {
            true => services.fs.newest_undone()?,
            false => services.fs.newest_undoable()?,
        }))
    })
    .await
}

async fn undo(State(services): Shared, Path(seq): Path<u64>) -> Reply<Json<UndoOutcome>> {
    wait(services, move |services| {
        let outcome = {
            let _alone = services.alone();
            let outcome = services.memories.undo(seq)?;
            if let Some(UndoOutcome::Done { change, .. }) = &outcome
                && matches!(change.target, HistoryTarget::Memory { .. })
            {
                services.conversation.cancel();
            }
            outcome
        };
        let mut outcome = outcome.ok_or_else(|| {
            let words = "This change can no longer be undone.";
            Fault::new(StatusCode::NOT_FOUND, words)
        })?;
        // As on the canvas, a pin shows its items as they are now.
        match &mut outcome {
            UndoOutcome::Done { now, .. } => {
                if pinned(now).is_some_and(|placement| !services.refresh(placement)) {
                    *now = None;
                }
            }
            UndoOutcome::ChangedSince { now, before } => {
                for placement in [now, before].into_iter().filter_map(pinned) {
                    services.refresh(placement);
                }
            }
        }
        Ok(Json(outcome))
    })
    .await
}

fn pinned(version: &mut Option<HistoryVersion>) -> Option<&mut Placement> {
    match version {
        Some(HistoryVersion::Pin { placement }) => Some(placement),
        _ => None,
    }
}
