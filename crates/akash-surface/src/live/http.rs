use akash_proto::{ApiError, AskRequest, Connect, ProviderId, ProviderStatus, Stage};
use futures_util::StreamExt;
use gloo_net::http::{Request, Response};
use serde::de::DeserializeOwned;
use web_sys::{AbortSignal, RequestRedirect};

use super::stream::{Answer, Stream};

const OFFLINE: &str = "Could not reach AkashOS. Check the connection and try again.";
const UNREADABLE: &str = "This surface could not read the reply from AkashOS.";

pub fn segment(id: &str) -> String {
    js_sys::encode_uri_component(id).into()
}

pub async fn send(request: Result<Request, gloo_net::Error>) -> Result<Response, String> {
    let response = request
        .map_err(|_| "The request could not be prepared.")?
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    if response.ok() {
        Ok(response)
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
    let request = Request::post(&format!("{}/connect", provider_path(id)))
        .redirect(RequestRedirect::Error)
        .json(&how);
    drop(how);
    json(request).await
}
