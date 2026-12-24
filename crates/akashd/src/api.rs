//! Every address the service answers. The shapes are in `akash_proto`.

mod history;
mod live;
mod memory;
mod routes;
mod run;
mod subscribe;

use std::sync::Arc;

use akash_agent::{Here, Workers};
use akash_proto::{
    Acted, Actor, AskRequest, Boot, Connect, Glance, GlanceRequest, ItemAction, ItemBody,
    ItemDetail, ItemId, PlaceId, Placement, ProjectId, ProviderId, ProviderStatus, Settings, Spot,
    Viewpoint, WindowProof, WindowTicket, World,
};
use akash_run::Agents;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{Redirect, Response},
    routing::{delete, get, post, put},
};

use crate::{
    Services, Surface, answers,
    guard::{CALLBACK, ENTER, HEALTH, STREAM, browser_port, guard, reopen},
    reply::{Body, Fault, Reply, file},
    stream, surface, world as places,
};
use routes::Routes;

const RELATED: usize = 8;

/// Far more than any request needs, apart from a pin or file save.
const SMALL: DefaultBodyLimit = DefaultBodyLimit::max(64 << 10);
/// A pinned view carries its items in full, and a mail can be very long.
const WHOLE_ITEMS: DefaultBodyLimit = DefaultBodyLimit::max(16 << 20);

/// A picture may be replaced under the same name by an update, so the browser asks
/// again after a while, and shows its own copy while it does.
const MEDIA_CACHE: &str = "private, max-age=300, stale-while-revalidate=604800";

type Shared = State<Arc<Services>>;

fn routes() -> Routes {
    let api = Routes::default()
        .route(HEALTH, get(|| async { "ok" }))
        .route(ENTER, post(enter).layer(DefaultBodyLimit::max(256)))
        .route("/api/boot", get(boot))
        .route(STREAM, post(subscribe::subscribe).layer(SMALL))
        .route("/api/settings", put(save_settings).layer(SMALL))
        .route("/api/canvas", get(canvas))
        .route(
            "/api/canvas/{id}",
            put(pin).delete(unpin).layer(WHOLE_ITEMS),
        )
        .route("/api/world", get(world))
        .route("/api/world/view", put(look_from).layer(SMALL))
        .route("/api/world/place/{id}", delete(forget_place))
        .route("/api/world/place/{id}/spot", put(place_at).layer(SMALL))
        .route("/api/glance", post(glance).layer(SMALL))
        .route("/api/ask", post(ask).layer(SMALL))
        .route("/api/item/{id}", get(item))
        .route("/api/item/{id}/act", post(act).layer(SMALL))
        .route("/api/providers", get(providers))
        .route("/api/providers/{id}", delete(disconnect))
        .route("/api/providers/{id}/connect", post(connect).layer(SMALL))
        .route(CALLBACK, get(callback))
        // An `<img>` can't send the window header, so the window has to fetch a picture and
        // show it from memory.
        .route("/media/{*blob}", get(media));
    #[cfg(feature = "test-hooks")]
    let api = api.route("/api/test/item", put(plant).layer(WHOLE_ITEMS));
    run::routes(live::routes(memory::routes(history::routes(api))))
}

pub fn router(services: Arc<Services>, surface: Surface) -> Router {
    let window = services.window.clone();
    let files = surface::router(surface, services.kernel.clone());
    let mut api = routes().router;
    if services.runs.day().is_some() {
        api = api.layer(middleware::from_fn(live::no_files));
    }
    api.with_state(services)
        .fallback_service(files)
        .layer(middleware::from_fn_with_state(window, guard))
}

async fn enter(
    State(services): Shared,
    Body(entry): Body<WindowTicket>,
) -> Reply<Json<WindowProof>> {
    wait(services, move |services| {
        match services.window.enter(&entry.ticket) {
            Ok(Some(proof)) => Ok(Json(proof)),
            Ok(None) => Err(reopen()),
            Err(_) => {
                tracing::error!("could not replace the window ticket");
                Err(Fault::internal())
            }
        }
    })
    .await
}

/// The filesystem and the launcher's search are synchronous, so they run where waiting
/// is allowed.
pub(super) async fn wait<T: Send + 'static>(
    services: Arc<Services>,
    work: impl FnOnce(&Services) -> Reply<T> + Send + 'static,
) -> Reply<T> {
    tokio::task::spawn_blocking(move || work(&services))
        .await
        .unwrap_or_else(|_| Err(Fault::internal()))
}

#[derive(serde::Deserialize)]
struct Local {
    #[serde(default)]
    utc_offset_min: i32,
}

async fn boot(State(services): Shared, Query(local): Query<Local>) -> Reply<Json<Boot>> {
    let providers = services.agent.providers().await;
    wait(services, move |services| {
        if let Some(day) = services.runs.day() {
            day.opens(local.utc_offset_min);
        }
        // A person whose sample world failed can still reach everything else.
        if let Err(error) = services.fs.prepare_sample_world(local.utc_offset_min) {
            tracing::error!(%error, "could not prepare the sample world");
        }
        Ok(Json(Boot {
            settings: services.settings()?,
            providers,
            canvas: services.canvas()?,
            live: services.live.catalog(),
            now_ms: services.kernel.now_ms(),
            vessel: services.kernel.info().vessel,
        }))
    })
    .await
}

async fn save_settings(
    State(services): Shared,
    Body(settings): Body<Settings>,
) -> Reply<Json<Settings>> {
    if !settings.usable() {
        return Err(unusable());
    }
    wait(services, move |services| {
        let _alone = services.alone();
        services.save_settings(&settings)?;
        Ok(Json(settings))
    })
    .await
}

fn unusable() -> Fault {
    let words = "Text that small or that large couldn't be read.";
    Fault::new(StatusCode::UNPROCESSABLE_ENTITY, words)
}

async fn canvas(State(services): Shared) -> Reply<Json<Vec<Placement>>> {
    wait(services, |services| Ok(Json(services.canvas()?))).await
}

async fn pin(
    State(services): Shared,
    Path(id): Path<String>,
    Body(placement): Body<Placement>,
) -> Reply<Json<Placement>> {
    if placement.id != id {
        return Err(Fault::new(
            StatusCode::BAD_REQUEST,
            "The address and the pinned view disagree about its id.",
        ));
    }
    wait(services, move |services| {
        services.pin(&placement)?;
        Ok(Json(placement))
    })
    .await
}

async fn unpin(State(services): Shared, Path(id): Path<String>) -> Reply<StatusCode> {
    wait(services, move |services| {
        services.unpin(&id)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn world(State(services): Shared) -> Reply<Json<World>> {
    places::look(&services).await;
    wait(services, |services| Ok(Json(services.world()?))).await
}

async fn look_from(State(services): Shared, Body(view): Body<Viewpoint>) -> Reply<StatusCode> {
    wait(services, move |services| services.look_from(view)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn place_at(
    State(services): Shared,
    Path(id): Path<PlaceId>,
    Body(spot): Body<Spot>,
) -> Reply<StatusCode> {
    wait(services, move |services| services.place_at(&id, spot)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget_place(State(services): Shared, Path(id): Path<PlaceId>) -> Reply<StatusCode> {
    wait(services, move |services| services.forget_place(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn glance(
    State(services): Shared,
    Body(request): Body<GlanceRequest>,
) -> Reply<Json<Glance>> {
    wait(services, move |services| {
        let settings = {
            let _alone = services.alone();
            let settings = services.settings()?;
            if !request.query.trim().is_empty() {
                services.agent.warm(settings.provider);
            }
            settings
        };
        let here = Here {
            settings,
            places: services.world()?.places,
            run_name: Some(&|project, run| services.runs.name_in(project, run)),
            ..Here::default()
        };
        let files = |project: &ProjectId| services.live.names(project);
        let workers = Workers::new(services.agent.clone());
        // Only Copilot can work on a project so far, and says itself whether it can now.
        let reader = || Some(ProviderId::Copilot).filter(|id| workers.find(*id).is_ok());
        let glance = services.agent.glance(&request, here, &files, &reader);
        Ok(Json(glance?))
    })
    .await
}

async fn ask(
    State(services): Shared,
    headers: HeaderMap,
    Body(request): Body<AskRequest>,
) -> Reply<Response> {
    if request.memory.is_some() && !crate::guard::direct_post(&axum::http::Method::POST, &headers) {
        return Ok(crate::guard::forbidden());
    }
    let weak = Arc::downgrade(&services);
    let (request, provider, answer) = wait(services.clone(), move |s| {
        let _alone = s.alone();
        if s.conversation.stopping() {
            return Err(Fault::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "AkashOS is stopping.",
            ));
        }
        let provider = s.settings()?.provider;
        let answer = memory::prepare(s, &request, request.compose_locally || provider.is_none())?;
        let line = s.memories.candidate(&request)?;
        s.conversation
            .submit(weak, line, provider.filter(|_| !request.compose_locally));
        Ok((request, provider, answer))
    })
    .await?;
    let kernel = services.kernel.clone();
    Ok(stream::answer(kernel, |out| async move {
        if !answers::answer(&services, &request, &out).await {
            answer.send(&services, request, provider, out).await;
        }
    }))
}

async fn item(State(services): Shared, Path(id): Path<ItemId>) -> Reply<Json<ItemDetail>> {
    wait(services, move |services| {
        Ok(Json(ItemDetail {
            item: services.fs.get(&id)?.ok_or_else(Fault::missing)?,
            related: services.fs.related(&id, RELATED)?,
        }))
    })
    .await
}

async fn act(
    State(services): Shared,
    Path(id): Path<ItemId>,
    Body(action): Body<ItemAction>,
) -> Reply<Json<Acted>> {
    wait(services, move |services| {
        let _alone = services.alone();
        let newest = || -> Reply<_> { Ok(services.fs.newest_undoable()?.map(|change| change.seq)) };
        let before = newest()?;
        let mut item = services.fs.get(&id)?.ok_or_else(Fault::missing)?;
        match (&mut item.body, action) {
            (ItemBody::Todo(todo), ItemAction::SetDone { done }) => {
                // Saying it twice changes nothing, so there is nothing to undo either.
                if todo.done != done {
                    todo.done = done;
                    item.updated_ms = services.kernel.now_ms();
                }
            }
            // Reading a message doesn't make it any newer.
            (ItemBody::Email(email), ItemAction::SetRead { read }) => email.unread = !read,
            _ => {
                return Err(Fault::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "That doesn't apply to this item.",
                ));
            }
        }
        services.fs.by(Actor::Person).put(item.clone())?;
        let change = newest()?.filter(|seq| Some(*seq) != before);
        Ok(Json(Acted { item, change }))
    })
    .await
}

#[cfg(feature = "test-hooks")]
async fn plant(
    State(services): Shared,
    Body(item): Body<akash_proto::Item>,
) -> Reply<Json<akash_proto::Item>> {
    wait(services, move |services| {
        services.fs.put(item.clone())?;
        Ok(Json(item))
    })
    .await
}

async fn providers(State(services): Shared) -> Json<Vec<ProviderStatus>> {
    Json(services.agent.providers().await)
}

async fn connect(
    State(services): Shared,
    Path(id): Path<ProviderId>,
    headers: HeaderMap,
    Body(how): Body<Connect>,
) -> Reply<Json<ProviderStatus>> {
    let port = browser_port(&headers);
    see_through(async move { Ok(Json(services.agent.connect_at(id, how, port).await?)) }).await
}

async fn callback(
    State(services): Shared,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Redirect {
    let connected = if let (Some(port), Some(query)) = (browser_port(&headers), query) {
        see_through(async move { Ok(services.agent.finish_sign_in(port, &query).await?) })
            .await
            .is_ok()
    } else {
        false
    };
    Redirect::to(if connected {
        "/#connected"
    } else {
        "/#connection-failed"
    })
}

async fn disconnect(
    State(services): Shared,
    Path(id): Path<ProviderId>,
) -> Reply<Json<ProviderStatus>> {
    see_through(async move {
        // Remote revocation can fail after the local credential was removed.
        let status = services.agent.disconnect(id).await;
        wait(services, move |services| Ok(services.forget_provider(id)?)).await?;
        Ok(Json(status?))
    })
    .await
}

/// Finishes the work even if the window is closed halfway, so a credential is never
/// left half stored or half erased.
async fn see_through<T: Send + 'static>(
    work: impl Future<Output = Reply<T>> + Send + 'static,
) -> Reply<T> {
    tokio::spawn(work)
        .await
        .unwrap_or_else(|_| Err(Fault::internal()))
}

async fn media(
    State(services): Shared,
    Path(name): Path<String>,
    asked: HeaderMap,
) -> Reply<Response> {
    wait(services, move |services| {
        let blob = services.fs.blob(&name)?.ok_or_else(Fault::missing)?;
        Ok(file(&asked, &blob.mime, MEDIA_CACHE, blob.bytes.into()))
    })
    .await
}
