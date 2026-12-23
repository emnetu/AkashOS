//! Deleting an item, what changed, and taking a change back.

use akash_proto::{
    Actor, History, HistoryQuery, HistoryVersion, ItemId, PastChange, Placement, UndoOutcome,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};

use super::{Routes, Shared, wait};
use crate::reply::{Fault, Reply};

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/item/{id}", delete(remove))
        .route("/api/history", get(history))
        .route("/api/history/{seq}/undo", post(undo))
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

async fn undo(State(services): Shared, Path(seq): Path<u64>) -> Reply<Json<UndoOutcome>> {
    wait(services, move |services| {
        let outcome = {
            let _alone = services.alone();
            services.fs.by(Actor::Person).undo(seq)?
        };
        let mut outcome = outcome.ok_or_else(|| {
            let words = "This change is no longer in the history.";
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
