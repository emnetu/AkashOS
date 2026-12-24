use futures_util::StreamExt;
use reqwest::{Response, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Api, Call, GPT, Problem, Session, Tokens, body_bytes, check_status, transport};
use crate::providers::{
    Text,
    api::{MAX_STREAM, MAX_TEXT, events},
    model,
};

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Offer>,
}

#[derive(Deserialize)]
struct Offer {
    slug: String,
    visibility: String,
}

// A memory choice, unlike a question, needs the whole reply.
impl Text for String {
    async fn delta(&mut self, text: &str) -> Call<()> {
        if self.len() + text.len() > MAX_TEXT {
            return Err(Problem::Interrupted);
        }
        self.push_str(text);
        Ok(())
    }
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

    /// Asks a model on the person's plan. Nobody has looked at the response yet.
    pub(in crate::providers) async fn send_plan(
        &self,
        session: &Session,
        body: &Value,
    ) -> Call<Response> {
        self.client
            .post(self.plan_url("/responses"))
            .bearer_auth(session.tokens.access_token.as_str())
            .json(body)
            .send()
            .await
            .map_err(transport)
    }

    pub(in crate::providers) async fn complete_plan(
        &self,
        session: &Session,
        system: &str,
        input: &str,
    ) -> Call<String> {
        let mut output = String::new();
        self.stream_plan(session, system, input, &mut output)
            .await?;
        Ok(output)
    }

    pub(in crate::providers) async fn stream_plan(
        &self,
        session: &Session,
        system: &str,
        input: &str,
        out: &mut impl Text,
    ) -> Call<()> {
        let body = json!({
            "model": session.model,
            "instructions": system,
            "input": [{"role": "user", "content": input}],
            "store": false, "stream": true,
        });
        let response = self.send_plan(session, &body).await?;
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
        Self::gpt(response, out).await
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

impl Api {
    pub(in crate::providers) async fn gpt(response: Response, out: &mut impl Text) -> Call<()> {
        let mut events = std::pin::pin!(events(response, MAX_STREAM, Problem::Interrupted));
        while let Some(event) = events.next().await {
            let data = event?;
            match data["type"].as_str().ok_or(Problem::Interrupted)? {
                "response.output_text.delta" => {
                    let delta = data["delta"].as_str().ok_or(Problem::Interrupted)?;
                    out.delta(delta).await?;
                }
                "response.failed" | "error" => return Err(failure(&data, Problem::Rejected)),
                "response.refusal.delta" | "response.refusal.done" => {
                    return Err(Problem::Rejected);
                }
                "response.incomplete" => return Err(Problem::Interrupted),
                "response.completed" => {
                    if !data["response"]["error"].is_null()
                        || data["response"]["status"]
                            .as_str()
                            .is_some_and(|s| s != "completed")
                    {
                        return Err(failure(&data, Problem::Interrupted));
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        Err(Problem::Interrupted)
    }
}
