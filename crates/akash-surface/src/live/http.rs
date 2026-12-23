use akash_proto::{
    ApiError, AskRequest, Boot, Connect, ProviderId, ProviderStatus, Stage, StreamEvent,
    StreamRequest, WINDOW_HEADER, WindowTicket,
};
use futures_util::StreamExt;
use gloo_net::http::{Request, Response};
use serde::{Serialize, de::DeserializeOwned};
use web_sys::{AbortSignal, RequestInit, RequestMode, RequestRedirect};

use super::{
    entry,
    stream::{Answer, Stream},
};

const OFFLINE: &str = "Could not reach AkashOS. Check the connection and try again.";
const UNREADABLE: &str = "This surface could not read the reply from AkashOS.";
const UNPREPARED: &str = "The request could not be prepared.";
const LEAVE: &str = "/api/memory/leave";
/// Longer than any screen of a terminal, and short enough to hold.
const LONGEST_LINE: usize = 8 * 1024 * 1024;

/// Why the service didn't do something.
#[allow(dead_code)] // The areas read it.
#[derive(Debug, Clone)]
pub struct Refused {
    /// `None` when it couldn't be reached, or its reply made no sense.
    pub status: Option<u16>,
    /// For the person, in the service's own words.
    pub message: String,
    /// Everything it said. Some refusals carry more than their message.
    pub body: String,
}

impl<T: Into<String>> From<T> for Refused {
    fn from(message: T) -> Self {
        Self {
            status: None,
            message: message.into(),
            body: String::new(),
        }
    }
}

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
    reach(request).await.map_err(|refused| refused.message)
}

async fn reach(request: Result<Request, gloo_net::Error>) -> Result<Response, Refused> {
    let request = request.map_err(|_| UNPREPARED)?;
    let path = web_sys::Url::new(&request.url())
        .map_err(|_| UNPREPARED)?
        .pathname();
    let options = RequestInit::new();
    options.set_mode(RequestMode::SameOrigin);
    options.set_redirect(RequestRedirect::Error);
    // web-sys doesn't expose this RequestInit member.
    if path == LEAVE
        && !js_sys::Reflect::set(&options, &"keepalive".into(), &wasm_bindgen::JsValue::TRUE)
            .map_err(|_| UNPREPARED)?
    {
        return Err(UNPREPARED.into());
    }
    let request = web_sys::Request::new_with_request_and_init(&request.into(), &options)
        .map_err(|_| UNPREPARED)?;
    if (path.starts_with("/api/") && path != "/api/enter") || path.starts_with("/media/") {
        request
            .headers()
            .set(WINDOW_HEADER, &entry::proof()?)
            .map_err(|_| entry::close())?;
    }
    let response = Request::from(request).send().await.map_err(|_| OFFLINE)?;
    if response.ok() {
        Ok(response)
    } else if response.status() == 401 {
        Err(entry::close().into())
    } else {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let message = match serde_json::from_str::<ApiError>(&body) {
            Ok(error) => error.message,
            Err(_) => format!("AkashOS could not complete the request ({status})."),
        };
        Err(Refused {
            status: Some(status),
            message,
            body,
        })
    }
}

/// A last, authenticated POST on pagehide. A beacon couldn't carry the window header.
pub async fn leave() -> Result<(), Refused> {
    reach(Request::post(LEAVE).json(&serde_json::json!({}))).await?;
    Ok(())
}

#[allow(dead_code)]
pub async fn get<A: DeserializeOwned>(path: &str) -> Result<A, Refused> {
    read(reach(Request::get(path).build()).await?).await
}

#[allow(dead_code)]
pub async fn post<A: DeserializeOwned>(
    path: &str,
    question: &impl Serialize,
    signal: Option<&AbortSignal>,
) -> Result<A, Refused> {
    read(reach(Request::post(path).abort_signal(signal).json(question)).await?).await
}

pub async fn delete<A: DeserializeOwned>(path: &str) -> Result<A, Refused> {
    read(reach(Request::delete(path).build()).await?).await
}

/// A picture from the service, for as long as somebody holds it.
#[derive(Debug, PartialEq)]
pub struct Picture(String);

impl Picture {
    pub fn address(&self) -> String {
        self.0.clone()
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = web_sys::Url::revoke_object_url(&self.0);
    }
}

/// Gets a picture with the window's proof, which an `<img>` can't send by itself.
pub async fn picture(path: &str) -> Result<Picture, Refused> {
    let response = reach(Request::get(path).build()).await?;
    let kind = response.headers().get("content-type").unwrap_or_default();
    if !kind.starts_with("image/") {
        return Err(UNREADABLE.into());
    }
    let bytes = response.binary().await.map_err(|_| OFFLINE)?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes.as_slice()));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(&kind);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| UNREADABLE)?;
    let address = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| UNREADABLE)?;
    Ok(Picture(address))
}

/// A reply without a body says that something is done, or that there is nothing.
#[allow(dead_code)]
async fn read<A: DeserializeOwned>(response: Response) -> Result<A, Refused> {
    let body = response.text().await.map_err(|_| OFFLINE)?;
    let body = if body.is_empty() { "null" } else { &body };
    serde_json::from_str(body).map_err(|_| UNREADABLE.into())
}

/// Reads one line after the other until the service has nothing left to say.
pub async fn follow(
    request: &StreamRequest,
    signal: &AbortSignal,
    mut heard: impl FnMut(StreamEvent),
) -> Result<(), String> {
    let response = send(
        Request::post("/api/stream")
            .abort_signal(Some(signal))
            .json(request),
    )
    .await?;
    let body = response.body().ok_or(UNREADABLE)?;
    let mut chunks = wasm_streams::ReadableStream::from_raw(body).into_stream();
    let mut line = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let bytes = js_sys::Uint8Array::new(&chunk.map_err(|_| OFFLINE)?).to_vec();
        for part in bytes.split_inclusive(|&byte| byte == b'\n') {
            line.extend_from_slice(part);
            if line.len() > LONGEST_LINE {
                return Err(UNREADABLE.into());
            }
            if part.ends_with(b"\n") {
                heard(serde_json::from_slice(&line).map_err(|_| UNREADABLE)?);
                line.clear();
            }
        }
    }
    Ok(())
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
