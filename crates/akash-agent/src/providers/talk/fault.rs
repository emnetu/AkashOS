//! What to make of a provider that says no. Only its codes count: its own words can contain
//! the key it was asked with, so they go nowhere.

use std::time::Duration;

use reqwest::{Response, StatusCode, header::HeaderMap};
use serde_json::Value;
use tokio::time::timeout;

use super::{CONNECT_TIMEOUT, Halt, Problem, body_bytes};

pub(super) enum Fault {
    /// Asking again can help, sometimes only after the time the provider wants.
    Passing(Problem, Option<Duration>),
    /// The answer isn't whole, and the same question would lead to the same end.
    CutOff,
    Lasting(Halt),
}

impl From<Problem> for Fault {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Offline
            | Problem::Interrupted
            | Problem::Timeout
            | Problem::Outage
            | Problem::RateLimit => Self::Passing(problem, None),
            Problem::InvalidOutput => Self::CutOff,
            lasting => lasting_problem(lasting),
        }
    }
}

fn lasting_problem(problem: Problem) -> Fault {
    Fault::Lasting(problem.into())
}

/// A code that providers use, in an answer to a request or in the middle of a stream.
fn known(code: &str) -> Option<Fault> {
    Some(match code {
        "rate_limit_exceeded" | "rate_limit_error" | "slow_down" => Problem::RateLimit.into(),
        "server_error"
        | "server_is_overloaded"
        | "overloaded_error"
        | "api_error"
        | "timeout_error"
        | "subscription_sharing_usage_unavailable"
        | "subscription_sharing_user_unavailable" => Problem::Outage.into(),
        // Waiting a minute changes nothing about these.
        "billing_error"
        | "billing_not_active"
        | "credit_balance_exhausted"
        | "insufficient_quota"
        | "enforced_spend_limit_reached"
        | "api_key_spend_limit_exceeded"
        | "project_spend_limit_exceeded"
        | "organization_spend_limit_exceeded"
        | "organization_usage_limit_exceeded"
        | "subscription_sharing_usage_limit_exceeded" => lasting_problem(Problem::RateLimit),
        "subscription_sharing_user_not_eligible"
        | "chatpass_v2_scope_not_authorized"
        | "chatpass_v2_invalid_authorization_context" => lasting_problem(Problem::PlanUnavailable),
        "context_length_exceeded" | "request_too_large" => Fault::Lasting(Halt::TooLong),
        _ => return None,
    })
}

/// The first code that is known, from the most exact to the most general.
fn coded(body: &Value) -> Option<Fault> {
    let codes = [
        &body["response"]["error"]["code"],
        &body["error"]["details"]["error_code"],
        &body["error"]["code"],
        &body["error"]["type"],
        &body["code"],
    ];
    codes.into_iter().filter_map(Value::as_str).find_map(known)
}

/// An error in the middle of an answer.
pub(super) fn told(event: &Value) -> Fault {
    coded(event).unwrap_or_else(|| Problem::Outage.into())
}

/// A request that got no answer.
pub(super) async fn refused(response: Response) -> Fault {
    let status = response.status();
    let headers = response.headers().clone();
    let body = timeout(CONNECT_TIMEOUT, body_bytes(response)).await;
    let body = body.ok().and_then(Result::ok);
    let body = body.and_then(|body| serde_json::from_slice::<Value>(&body).ok());
    let fault = body.as_ref().and_then(coded);
    match fault.unwrap_or_else(|| by(status)) {
        Fault::Passing(problem, _) if header(&headers, "x-should-retry") == Some("false") => {
            lasting_problem(problem)
        }
        Fault::Passing(problem, _) => Fault::Passing(problem, wanted(&headers)),
        fault => fault,
    }
}

fn by(status: StatusCode) -> Fault {
    match status.as_u16() {
        401 => lasting_problem(Problem::Expired),
        402 => lasting_problem(Problem::RateLimit),
        413 => Fault::Lasting(Halt::TooLong),
        408 | 409 | 500.. => Problem::Outage.into(),
        429 => Problem::RateLimit.into(),
        _ => lasting_problem(Problem::Rejected),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn wanted(headers: &HeaderMap) -> Option<Duration> {
    let number = |name| header(headers, name)?.parse::<f64>().ok();
    let seconds = number("retry-after-ms").map(|ms| ms / 1000.0);
    let seconds = seconds.or_else(|| number("retry-after"))?;
    Duration::try_from_secs_f64(seconds).ok()
}
