use std::time::Duration;

use akash_proto::ProviderId;
use eventsource_stream::{EventStreamError, Eventsource};
use futures_util::{Stream, StreamExt};
use reqwest::{Client, Method, Response, StatusCode, header::HeaderValue};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Call, Problem, Text, model};

pub(super) const MAX_STREAM: usize = 1024 * 1024;
pub(super) const MAX_TEXT: usize = 128 * 1024;

#[derive(Clone)]
pub(super) struct Api {
    pub(super) client: Client,
    #[cfg(any(test, feature = "test-hooks"))]
    pub endpoint: Option<String>,
}

#[cfg(any(test, feature = "test-hooks"))]
fn test_endpoint(address: &str) -> Call<String> {
    let port = address
        .strip_prefix("http://127.0.0.1:")
        .and_then(|p| p.parse::<std::num::NonZeroU16>().ok())
        .ok_or(Problem::TestEndpoint)?;
    Ok(format!("http://127.0.0.1:{port}/v1"))
}

impl Api {
    pub fn new() -> Call<Self> {
        Self::from_settings(|name| std::env::var_os(name))
    }

    fn from_settings(_read: impl FnOnce(&str) -> Option<std::ffi::OsString>) -> Call<Self> {
        #[cfg(feature = "test-hooks")]
        let endpoint = _read("AKASH_TEST_PROVIDER_URL")
            .map(|v| test_endpoint(v.to_str().ok_or(Problem::TestEndpoint)?))
            .transpose()?;
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| Problem::Offline)?;
        Ok(Self {
            client,
            #[cfg(feature = "test-hooks")]
            endpoint,
            #[cfg(all(test, not(feature = "test-hooks")))]
            endpoint: None,
        })
    }

    fn base(&self, id: ProviderId) -> &str {
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(url) = self.endpoint.as_deref() {
            return url;
        }
        match id {
            ProviderId::Claude => "https://api.anthropic.com/v1",
            ProviderId::Gpt => "https://api.openai.com/v1",
            ProviderId::Copilot => unreachable!("Copilot uses the SDK"),
        }
    }

    /// Sends a request with a key. Nobody has looked at the response yet.
    pub async fn send(
        &self,
        id: ProviderId,
        key: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Call<Response> {
        let method = if body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        let url = format!("{}/{path}", self.base(id));
        let mut request = self.client.request(method, url);
        request = match id {
            ProviderId::Claude => {
                let mut value = HeaderValue::from_str(key).map_err(|_| Problem::InvalidKey)?;
                value.set_sensitive(true);
                request
                    .header("x-api-key", value)
                    .header("anthropic-version", "2026-10-21")
            }
            ProviderId::Gpt => request.bearer_auth(key),
            ProviderId::Copilot => return Err(Problem::Method),
        };
        if let Some(body) = body {
            request = request.json(body);
        }
        request.send().await.map_err(transport)
    }

    async fn request(
        &self,
        id: ProviderId,
        key: &str,
        path: &str,
        body: Option<Value>,
    ) -> Call<Value> {
        let response = self.send(id, key, path, body.as_ref()).await?;
        check_status(response.status())?;
        serde_json::from_slice(&body_bytes(response).await?).map_err(|_| Problem::InvalidOutput)
    }

    pub async fn verify(&self, id: ProviderId, key: &str) -> Call<()> {
        let path = format!("models/{}", model(id));
        let info = self.request(id, key, &path, None).await.map_err(|error| {
            if matches!(error, Problem::InvalidOutput) {
                Problem::Rejected
            } else {
                error
            }
        })?;
        if !info["id"]
            .as_str()
            .is_some_and(|name| name.starts_with(model(id)))
        {
            return Err(Problem::Rejected);
        }
        Ok(())
    }

    pub async fn complete(
        &self,
        id: ProviderId,
        key: &str,
        system: &str,
        input: &str,
    ) -> Call<String> {
        let (path, mut body) = request_body(id, system, input)?;
        if id == ProviderId::Gpt {
            body["text"] = json!({"format": {"type": "json_object"}});
        }
        let response = self.request(id, key, path, Some(body)).await?;
        let mut output = String::new();
        if id == ProviderId::Claude {
            if response["stop_reason"] == "refusal" {
                return Err(Problem::Rejected);
            }
            if response["stop_reason"] == "max_tokens" {
                return Err(Problem::InvalidOutput);
            }
            append_text(&response["content"], "text", &mut output)?;
        } else {
            if response["status"] == "failed" {
                return Err(Problem::Rejected);
            }
            if response["status"] == "incomplete" {
                return Err(Problem::InvalidOutput);
            }
            for message in response["output"]
                .as_array()
                .ok_or(Problem::InvalidOutput)?
            {
                if message["type"] == "message" {
                    append_text(&message["content"], "output_text", &mut output)?;
                }
            }
        }
        if output.is_empty() || output.contains(key) {
            return Err(Problem::InvalidOutput);
        }
        Ok(output)
    }

    pub async fn stream_key(
        &self,
        id: ProviderId,
        key: &str,
        system: &str,
        input: &str,
        out: &mut impl Text,
    ) -> Call<()> {
        let (path, mut body) = request_body(id, system, input)?;
        body["stream"] = true.into();
        let response = self.send(id, key, path, Some(&body)).await?;
        check_status(response.status())?;
        match id {
            ProviderId::Claude => claude(response, out).await,
            ProviderId::Gpt => Self::gpt(response, out).await,
            ProviderId::Copilot => unreachable!(),
        }
    }
}

fn request_body(id: ProviderId, system: &str, input: &str) -> Call<(&'static str, Value)> {
    match id {
        ProviderId::Claude => Ok((
            "messages",
            json!({
                "model": model(id), "max_tokens": 3072,
                "system": system, "messages": [{"role": "user", "content": input}],
            }),
        )),
        ProviderId::Gpt => Ok((
            "responses",
            json!({
                "model": model(id), "store": false, "max_output_tokens": 3072,
                "instructions": system, "input": input, "reasoning": {"effort": "low"},
            }),
        )),
        ProviderId::Copilot => Err(Problem::Method),
    }
}

async fn claude(response: Response, out: &mut impl Text) -> Call<()> {
    let mut stream = std::pin::pin!(events(response, MAX_STREAM, Problem::Interrupted));
    let mut ended = false;
    while let Some(event) = stream.next().await {
        let data = event?;
        let delta = &data["delta"];
        match data["type"].as_str().ok_or(Problem::Interrupted)? {
            "content_block_delta" if delta["type"] == "text_delta" => {
                let text = delta["text"].as_str().ok_or(Problem::Interrupted)?;
                out.delta(text).await?;
            }
            "message_delta" => match delta["stop_reason"].as_str() {
                Some("end_turn" | "stop_sequence") => ended = true,
                Some("refusal") => return Err(Problem::Rejected),
                Some(_) => return Err(Problem::Interrupted),
                None => {}
            },
            "message_stop" if ended => return Ok(()),
            "message_stop" => return Err(Problem::Interrupted),
            "error" => {
                return Err(match data["error"]["type"].as_str() {
                    Some("rate_limit_error") => Problem::RateLimit,
                    Some("overloaded_error" | "api_error") => Problem::Outage,
                    Some("timeout_error") => Problem::Timeout,
                    _ => Problem::Rejected,
                });
            }
            _ => {}
        }
    }
    Err(Problem::Interrupted)
}

fn append_text(parts: &Value, kind: &str, output: &mut String) -> Call<()> {
    for part in parts.as_array().ok_or(Problem::InvalidOutput)? {
        if part["type"] == "refusal" {
            return Err(Problem::Rejected);
        }
        if part["type"] == kind {
            output.push_str(part["text"].as_str().ok_or(Problem::InvalidOutput)?);
        }
    }
    Ok(())
}

pub(super) fn check_status(status: StatusCode) -> Call<()> {
    match status {
        StatusCode::TOO_MANY_REQUESTS => Err(Problem::RateLimit),
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => Err(Problem::Timeout),
        s if s.is_server_error() => Err(Problem::Outage),
        s if !s.is_success() => Err(Problem::Rejected),
        _ => Ok(()),
    }
}

// A response, including an error page, can echo the authorization header.
// Never put response text, a header or a transport error into an error.
pub(super) async fn body_bytes(mut response: Response) -> Call<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if bytes.len() + chunk.len() > MAX_TEXT {
            return Err(Problem::InvalidOutput);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// What a service sends while it answers. The limit holds for raw bytes, an event without
/// an end included.
pub(super) fn events(
    response: Response,
    mut limit: usize,
    too_long: Problem,
) -> impl Stream<Item = Call<Value>> {
    let chunks = response.bytes_stream().map(move |chunk| {
        let bytes = chunk.map_err(transport)?;
        limit = limit.checked_sub(bytes.len()).ok_or(too_long)?;
        Ok(bytes)
    });
    chunks.eventsource().map(|event| {
        let event = event.map_err(|error| match error {
            EventStreamError::Transport(problem) => problem,
            _ => Problem::Interrupted,
        })?;
        serde_json::from_str(&event.data).map_err(|_| Problem::Interrupted)
    })
}

pub(super) fn transport(error: reqwest::Error) -> Problem {
    if error.is_timeout() {
        Problem::Timeout
    } else {
        Problem::Offline
    }
}

#[test]
fn only_test_hooks_builds_consult_the_provider_url() {
    let mut consulted = false;
    let api = Api::from_settings(|name| {
        consulted = true;
        assert_eq!(name, "AKASH_TEST_PROVIDER_URL");
        Some("http://127.0.0.1:7802".into())
    })
    .unwrap();
    let bases = [ProviderId::Claude, ProviderId::Gpt].map(|id| api.base(id));
    if cfg!(feature = "test-hooks") {
        assert_eq!(bases, ["http://127.0.0.1:7802/v1"; 2]);
    } else {
        assert!(!consulted);
        assert_eq!(
            bases,
            ["https://api.anthropic.com/v1", "https://api.openai.com/v1"]
        );
    }
}

#[test]
fn test_override_cannot_retarget_credentials_outside_loopback() {
    assert_eq!(
        test_endpoint("http://127.0.0.1:7802").unwrap(),
        "http://127.0.0.1:7802/v1"
    );
    for value in [
        "https://remote.example",
        "http://127.0.0.1:80@remote.example",
        "http://127.0.0.1:7802/other",
        "http://127.0.0.1:0",
    ] {
        assert!(test_endpoint(value).is_err());
    }
}
