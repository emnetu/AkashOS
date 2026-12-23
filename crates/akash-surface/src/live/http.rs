use akash_proto::{
    ApiError, AskRequest, Boot, Connect, ProviderId, ProviderStatus, Stage, WINDOW_HEADER,
    WindowTicket,
};
use futures_util::StreamExt;
use gloo_net::http::{Request, Response};
use serde::de::DeserializeOwned;
use web_sys::{AbortSignal, RequestInit, RequestMode, RequestRedirect};

use super::{
    entry,
    stream::{Answer, Stream},
};

const OFFLINE: &str = "Could not reach AkashOS. Check the connection and try again.";
const UNREADABLE: &str = "This surface could not read the reply from AkashOS.";
const UNPREPARED: &str = "The request could not be prepared.";

pub fn segment(id: &str) -> String {
    js_sys::encode_uri_component(id).into()
}

pub async fn boot(
    ticket: Result<Option<WindowTicket>, String>,
    offset_min: i32,
) -> Result<Boot, String> {
    if let Some(ticket) = ticket? {
        let proof = json(Request::post("/api/enter").json(&ticket)).await?;
        entry::remember(proof)?;
    }
    json(
        Request::get("/api/boot")
            .query([("utc_offset_min", offset_min.to_string())])
            .build(),
    )
    .await
}

pub async fn send(request: Result<Request, gloo_net::Error>) -> Result<Response, String> {
    let request = request.map_err(|_| UNPREPARED)?;
    let options = RequestInit::new();
    options.set_mode(RequestMode::SameOrigin);
    options.set_redirect(RequestRedirect::Error);
    let request = web_sys::Request::new_with_request_and_init(&request.into(), &options)
        .map_err(|_| UNPREPARED)?;
    let path = web_sys::Url::new(&request.url())
        .map_err(|_| UNPREPARED)?
        .pathname();
    if path.starts_with("/api/") && path != "/api/enter" {
        request
            .headers()
            .set(WINDOW_HEADER, &entry::proof()?)
            .map_err(|_| entry::close())?;
    }
    let response = Request::from(request).send().await.map_err(|_| OFFLINE)?;
    if response.ok() {
        Ok(response)
    } else if response.status() == 401 {
        Err(entry::close())
    } else {
        Err(match response.json::<ApiError>().await {
            Ok(err) => err.message,
            Err(_) => format!(
                "AkashOS could not complete the request ({}).",
                response.status()
            ),
        })
    }
}

pub async fn json<T: DeserializeOwned>(
    request: Result<Request, gloo_net::Error>,
) -> Result<T, String> {
    send(request)
        .await?
        .json()
        .await
        .map_err(|_| UNREADABLE.into())
}

pub async fn ask(
    request: &AskRequest,
    signal: &AbortSignal,
    mut stage: impl FnMut(Stage),
) -> Result<Answer, String> {
    let response = send(
        Request::post("/api/ask")
            .abort_signal(Some(signal))
            .json(request),
    )
    .await?;
    let body = response.body().ok_or(UNREADABLE)?;
    let mut chunks = wasm_streams::ReadableStream::from_raw(body).into_stream();
    let mut stream = Stream::default();
    while let Some(chunk) = chunks.next().await {
        let bytes = js_sys::Uint8Array::new(&chunk.map_err(|_| OFFLINE)?);
        stream.push(&bytes.to_vec(), &mut stage)?;
    }
    stream.finish()
}

pub fn provider_path(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Claude => "/api/providers/claude",
        ProviderId::Gpt => "/api/providers/gpt",
        ProviderId::Copilot => "/api/providers/copilot",
    }
}

pub async fn connect(id: ProviderId, how: Connect) -> Result<ProviderStatus, String> {
    let request = Request::post(&format!("{}/connect", provider_path(id))).json(&how);
    drop(how);
    json(request).await
}
