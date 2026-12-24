//! The only surface boundary with the service. Fixtures are opt-in, never a fallback.

mod entry;
mod fixture;
mod http;
mod picture;
mod stream;

use std::sync::Arc;

use akash_proto::{
    Acted, Ask, AskRequest, Boot, Connect, Glance, GlanceRequest, ItemAction, ItemId, Notice,
    NoticeReason, PastChange, PlaceId, Placement, PlacementContent, ProviderId, ProviderStatus,
    Settings, Spot, Stage, StreamEvent, StreamRequest, Viewpoint, World,
};
use gloo_net::http::Request;
use leptos::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen_futures::spawn_local;
use web_sys::{AbortController, AbortSignal};

use crate::{
    motion::{Cue, Rect},
    shell::{Phase, Shell},
};
pub use entry::{Reopen, window_open};
pub use http::{Refused, leave};
pub use picture::{Picture, made, picture};
pub use stream::{Answer, Heard, why};

const NO_SERVICE: &str = "A preview has no service to ask.";

#[derive(Clone, Copy)]
pub struct Connection {
    pub boot_error: RwSignal<Option<String>>,
    active: StoredValue<Option<AbortController>, LocalStorage>,
}

impl Connection {
    pub fn new() -> Self {
        Self {
            boot_error: RwSignal::new(None),
            active: StoredValue::new_local(None),
        }
    }
}

pub fn preview() -> bool {
    fixture::with(|_| ()).is_some()
}

pub fn boot(shell: Shell) {
    let ticket = entry::take_ticket();
    shell.connection.boot_error.set(None);
    spawn_local(async move {
        let result: Result<Boot, String> = if preview() {
            fixture::boot().await
        } else {
            http::boot(ticket, shell.offset_min).await
        };
        match result {
            Ok(mut boot) => {
                let initial = boot.canvas.len();
                boot.canvas.retain(|p| match &p.content {
                    PlacementContent::View { view } => akash_cards::check_view(view).is_ok(),
                    PlacementContent::Live { .. } => true,
                });
                let rejected = initial != boot.canvas.len();
                shell.apply_boot(boot);
                if rejected {
                    shell.canvas.decline(invalid_view(false), None);
                }
            }
            Err(error) => shell.connection.boot_error.set(Some(error)),
        }
    });
}

pub async fn glance(request: GlanceRequest, signal: &AbortSignal) -> Result<Glance, String> {
    if let Some(answer) = fixture::with(|f| f.glance(&request)) {
        return Ok(answer);
    }
    http::json(
        Request::post("/api/glance")
            .abort_signal(Some(signal))
            .json(&request),
    )
    .await
}

pub fn ask(shell: Shell, ask: Ask, from: Option<Rect>) {
    submit(shell, ask, from, false);
}

#[derive(Clone)]
pub struct Retry {
    ask: Ask,
    from: Option<Rect>,
}

impl Retry {
    pub fn locally(&self, shell: Shell) {
        submit(shell, self.ask.clone(), self.from, true);
    }
}

pub fn cancel(shell: Shell) {
    shell.connection.active.update_value(|active| {
        if let Some(previous) = active.take() {
            previous.abort();
            shell.motion.cue(Cue::Cancel);
            shell.phase.set(Phase::Resting);
        }
    });
}

fn submit(shell: Shell, ask: Ask, from: Option<Rect>, compose_locally: bool) {
    cancel(shell);
    shell.motion.cue(Cue::Stir { from });
    shell.launcher.set(false);
    if shell.first_question.get_untracked() {
        shell.first_question.set(false);
        shell.canvas.introduce();
    }
    shell.phase.set(Phase::Thinking(Stage::Listening));
    let request = AskRequest {
        ask,
        utc_offset_min: shell.offset_min,
        compose_locally,
        beside: None,
        memory: None,
    };
    let Ok(controller) = AbortController::new() else {
        finish(shell, request, from, Answer::Notice(not_started(), None));
        return;
    };
    let signal = controller.signal();
    shell.connection.active.set_value(Some(controller));
    let has_model = shell.settings.with_untracked(|s| s.provider.is_some());
    spawn_local(async move {
        let mut shown = false;
        let heard = |heard| match heard {
            _ if signal.aborted() => {}
            Heard::Stage(stage) => shell.phase.set(Phase::Thinking(stage)),
            Heard::View(view) => {
                shown = true;
                finish(shell, request.clone(), from, Answer::View(view, None));
            }
            // This window has no place for what is said afterwards.
            Heard::Words(..) => {}
        };
        let answer = answer(&request, &signal, has_model, heard).await;
        if !signal.aborted() {
            shell.connection.active.set_value(None);
            if !shown {
                finish(shell, request, from, answer);
            }
        }
    });
}

fn finish(shell: Shell, request: AskRequest, from: Option<Rect>, answer: Answer) {
    shell.phase.set(Phase::Presenting);
    match answer {
        Answer::View(view, _) => shell.canvas.present(Arc::unwrap_or_clone(view), from),
        Answer::Notice(notice, _) => {
            let retry = (notice.can_compose_locally && !request.compose_locally).then_some(Retry {
                ask: request.ask,
                from,
            });
            shell.canvas.decline(notice, retry);
        }
    }
}

/// Asks, and tells what it hears at once. What is heard and what comes back can be shown: a
/// view whose pieces fit their contents, or a few words about why there is none.
/// `has_model` says whether the same question could still be answered without one.
pub async fn answer(
    request: &AskRequest,
    signal: &AbortSignal,
    has_model: bool,
    mut heard: impl FnMut(Heard),
) -> Answer {
    let mut fits = true;
    let mut heard = |what| {
        if let Heard::View(view) = &what {
            fits = akash_cards::check_view(view).is_ok();
        }
        if fits {
            heard(what);
        }
    };
    let answer = if preview() {
        fixture::ask(request, signal, &mut heard).await
    } else {
        http::ask(request, signal, &mut heard).await
    };
    let can_retry = has_model && !request.compose_locally;
    match answer {
        Ok(Answer::View(..)) if !fits => Answer::Notice(invalid_view(can_retry), None),
        Ok(answer) => answer,
        Err(detail) => Answer::Notice(
            Notice {
                reason: NoticeReason::Internal,
                title: "The answer didn't arrive".into(),
                detail,
                can_compose_locally: can_retry,
                next: None,
            },
            None,
        ),
    }
}

/// The browser has no way to stop a request, so none is begun.
pub fn not_started() -> Notice {
    Notice {
        reason: NoticeReason::Internal,
        title: "The question wasn't asked".into(),
        detail: "The browser could not start the request.".into(),
        can_compose_locally: false,
        next: None,
    }
}

fn invalid_view(can_compose_locally: bool) -> Notice {
    Notice {
        reason: NoticeReason::InvalidView,
        title: "This view couldn't be drawn".into(),
        detail: "One of the pieces didn't match its contents. Nothing else was changed.".into(),
        can_compose_locally,
        next: None,
    }
}

pub async fn save(placement: &Placement) -> Result<(), String> {
    if let Some(result) = fixture::with(|f| f.save(placement)) {
        return result;
    }
    let path = format!("/api/canvas/{}", http::segment(&placement.id));
    http::send(Request::put(&path).json(placement))
        .await
        .map(|_| ())
}

pub async fn forget(id: &str) -> Result<(), String> {
    if let Some(result) = fixture::with(|f| f.forget(id)) {
        return result;
    }
    let path = format!("/api/canvas/{}", http::segment(id));
    http::send(Request::delete(&path).build()).await.map(|_| ())
}

pub async fn act(id: ItemId, action: ItemAction) -> Result<Acted, String> {
    if let Some(result) = fixture::with(|f| f.act(&id, action)) {
        return result;
    }
    let path = format!("/api/item/{}/act", http::segment(id.as_str()));
    http::json(Request::post(&path).json(&action)).await
}

/// Puts something into the bin, and says which change took it there.
pub async fn delete(id: &ItemId) -> Result<PastChange, Refused> {
    if preview() {
        return Err(NO_SERVICE.into());
    }
    http::delete(&format!("/api/item/{}", http::segment(id.as_str()))).await
}

/// Every place, and how it stands. A preview has none.
pub async fn world() -> Result<World, String> {
    if preview() {
        return Ok(World::default());
    }
    http::json(Request::get("/api/world").build()).await
}

pub async fn look_at(view: Viewpoint) -> Result<(), String> {
    if preview() {
        return Ok(());
    }
    http::send(Request::put("/api/world/view").json(&view))
        .await
        .map(|_| ())
}

pub async fn put_place(id: &PlaceId, spot: Spot) -> Result<(), String> {
    if preview() {
        return Ok(());
    }
    let path = format!("/api/world/place/{}/spot", http::segment(&id.0));
    http::send(Request::put(&path).json(&spot))
        .await
        .map(|_| ())
}

/// Everything that changes by itself, one event at a time. Returns when the service has
/// nothing left to say. A window has one of these open at most: `world/stream.rs`.
pub async fn follow(
    request: &StreamRequest,
    signal: &AbortSignal,
    heard: impl FnMut(StreamEvent),
) -> Result<(), String> {
    if preview() {
        return Err(NO_SERVICE.into());
    }
    http::follow(request, signal, heard).await
}

/// A route that has no function of its own here, for the areas of the world. An empty
/// reply reads as `()`, or as `None`.
#[allow(dead_code)]
pub async fn get<A: DeserializeOwned>(path: &str) -> Result<A, Refused> {
    if preview() {
        return Err(NO_SERVICE.into());
    }
    http::get(path).await
}

/// The same for a question with a body: `post("/api/live/read", &OpenFile { .. }, None)`.
/// Aborting `signal` stops the work in the service too.
#[allow(dead_code)]
pub async fn post<A: DeserializeOwned>(
    path: &str,
    question: &impl Serialize,
    signal: Option<&AbortSignal>,
) -> Result<A, Refused> {
    if preview() {
        return Err(NO_SERVICE.into());
    }
    http::post(path, question, signal).await
}

pub async fn settings(settings: &Settings) -> Result<(), String> {
    if fixture::with(|f| f.settings = settings.clone()).is_some() {
        return Ok(());
    }
    http::send(Request::put("/api/settings").json(settings))
        .await
        .map(|_| ())
}

pub async fn providers() -> Result<Vec<ProviderStatus>, String> {
    if preview() {
        return Err("Connections aren't available in a preview.".into());
    }
    http::json(Request::get("/api/providers").build()).await
}

pub async fn connect(id: ProviderId, how: Connect) -> Result<ProviderStatus, String> {
    if preview() {
        return Err("Connections aren't available in a preview.".into());
    }
    http::connect(id, how).await
}

pub async fn disconnect(id: ProviderId) -> Result<ProviderStatus, String> {
    if preview() {
        return Err("Connections aren't available in a preview.".into());
    }
    http::json(Request::delete(http::provider_path(id)).build()).await
}
