use eventsource_stream::{EventStreamError, Eventsource};
use futures_util::StreamExt;
use reqwest::{Response, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Api, Call, GPT, Problem, Session, Tokens, body_bytes, check_status, transport};
use crate::providers::model;

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Offer>,
}

#[derive(Deserialize)]
struct Offer {
    slug: String,
    visibility: String,
}

impl Api {
    pub(super) async fn plan_model(&self, tokens: &Tokens) -> Call<String> {
        let response = self
            .client
            .get(self.plan_url("/models"))
            .bearer_auth(tokens.access_token.as_str())
            .send()
            .await
            .map_err(transport)?;
        check_status(response.status())?;
        let catalog: Catalog =
            serde_json::from_slice(&body_bytes(response).await?).map_err(|_| Problem::Rejected)?;
        // Prefer the same model as API-key requests when it is offered. Otherwise
        // follow the account's order and report that exact slug in provenance.
        catalog
            .models
            .into_iter()
            .filter(|m| {
                m.visibility == "list"
                    && m.slug.starts_with("gpt-")
                    && m.slug.len() <= 80
                    && !tokens.echoed_by(&m.slug)
                    && m.slug
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
            .min_by_key(|m| m.slug != model(GPT))
            .map(|m| m.slug)
            .ok_or(Problem::Permission)
    }

    pub(in crate::providers) async fn complete_plan(
        &self,
        session: &Session,
        system: &str,
        input: &str,
    ) -> Call<String> {
        let response = self
            .client
            .post(self.plan_url("/responses"))
            .bearer_auth(session.tokens.access_token.as_str())
            .json(&json!({
                "model": session.model,
                "instructions": system,
                "input": [{"role": "user", "content": input}],
                "store": false, "stream": true,
            }))
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        if let Err(reason) = check_status(status) {
            if matches!(
                status,
                StatusCode::TOO_MANY_REQUESTS
                    | StatusCode::REQUEST_TIMEOUT
                    | StatusCode::GATEWAY_TIMEOUT
            ) {
                return Err(reason);
            }
            let bytes = body_bytes(response).await?;
            return Err(match serde_json::from_slice::<Value>(&bytes) {
                Ok(body) => failure(&body, reason),
                Err(_) => reason,
            });
        }
        stream(response).await
    }
}

fn failure(event: &Value, otherwise: Problem) -> Problem {
    let code = event["response"]["error"]["code"]
        .as_str()
        .or_else(|| event["error"]["code"].as_str())
        .or_else(|| event["code"].as_str());
    match code {
        Some(
            "subscription_sharing_usage_limit_exceeded"
            | "rate_limit_exceeded"
            | "insufficient_quota",
        ) => Problem::RateLimit,
        Some(
            "subscription_sharing_usage_unavailable"
            | "subscription_sharing_user_unavailable"
            | "server_error",
        ) => Problem::Outage,
        Some(
            "subscription_sharing_user_not_eligible"
            | "chatpass_v2_scope_not_authorized"
            | "chatpass_v2_invalid_authorization_context",
        ) => Problem::PlanUnavailable,
        _ => otherwise,
    }
}

async fn stream(response: Response) -> Call<String> {
    // Bound raw bytes before SSE parsing, including an unterminated event.
    let mut remaining = 1024 * 1024_usize;
    let chunks = response.bytes_stream().map(move |chunk| {
        let bytes = chunk.map_err(transport)?;
        remaining = remaining
            .checked_sub(bytes.len())
            .ok_or(Problem::Interrupted)?;
        Ok(bytes)
    });
    let mut events = std::pin::pin!(chunks.eventsource());
    let mut output = String::new();
    while let Some(event) = events.next().await {
        let event = event.map_err(|error| match error {
            EventStreamError::Transport(problem) => problem,
            _ => Problem::Interrupted,
        })?;
        let data: Value = serde_json::from_str(&event.data).map_err(|_| Problem::Interrupted)?;
        match data["type"].as_str().ok_or(Problem::Interrupted)? {
            "response.output_text.delta" => {
                let delta = data["delta"].as_str().ok_or(Problem::Interrupted)?;
                if output.len() + delta.len() > 128 * 1024 {
                    return Err(Problem::Interrupted);
                }
                output.push_str(delta);
            }
            "response.failed" | "error" => return Err(failure(&data, Problem::Rejected)),
            "response.refusal.delta" | "response.refusal.done" => return Err(Problem::Rejected),
            "response.incomplete" => return Err(Problem::Interrupted),
            "response.completed" => {
                if !data["response"]["error"].is_null()
                    || data["response"]["status"]
                        .as_str()
                        .is_some_and(|s| s != "completed")
                {
                    return Err(failure(&data, Problem::Interrupted));
                }
                return Ok(output);
            }
            _ => {}
        }
    }
    Err(Problem::Interrupted)
}
