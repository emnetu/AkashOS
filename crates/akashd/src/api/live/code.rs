use akash_proto::{ProjectSearch, SearchMore, SearchPage};
use axum::{Json, extract::State, routing::post};

use super::{Body, Reply, Routes, SMALL, Shared};

pub(super) fn routes(api: Routes) -> Routes {
    api.route("/api/live/search", post(search).layer(SMALL))
        .route("/api/live/search/more", post(more).layer(SMALL))
}

async fn search(State(s): Shared, Body(request): Body<ProjectSearch>) -> Reply<Json<SearchPage>> {
    Ok(Json(s.live.search(request).await?))
}

async fn more(State(s): Shared, Body(request): Body<SearchMore>) -> Reply<Json<SearchPage>> {
    Ok(Json(s.live.search_more(request).await?))
}
