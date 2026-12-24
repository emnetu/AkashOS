//! An agent on Claude or GPT, with a key or a ChatGPT plan.
//!
//! The provider keeps nothing, so every request brings the whole conversation, with all the
//! model said exactly as it came. A call counts only once its answer has arrived whole: what
//! breaks off is asked for again and leaves nothing behind.

use std::{pin::pin, time::Duration};

use akash_proto::ProviderId;
use akash_run::{Answer, Brief, Desk, REMINDER};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::{
    Access, CONNECT_TIMEOUT, Problem,
    api::{body_bytes, events},
    worker::{Halt, SILENCE},
};
use crate::Agent;

mod claude;
mod fault;
mod gpt;
#[cfg(test)]
mod tests;

use fault::Fault;

/// How long to wait before asking again, unless the provider says it itself.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// Whoever wants to wait longer can let the run go on later.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// What a model writes in one answer, in tokens. A long file needs many.
const ANSWER_TOKENS: u32 = 32_000;
/// The same in bytes on the way, with everything around each piece of a word.
const ANSWER_BYTES: usize = 16 * 1024 * 1024;
const CONVERSATION_BYTES: usize = 2 * 1024 * 1024;

/// A key can come in pieces. This much of what came before is looked at again.
const LOOK_BACK: usize = 8 * 1024;

const CUT_OFF: &str = "\
Your last message didn't arrive whole. Nothing in it counts, and no call in it was carried \
out. If it was long, go on in smaller steps: for a long file, write its beginning with \
write_file and add the rest with edit_file.";

/// How one provider writes a conversation down. A fresh one listens to each answer.
trait Dialect: Default + Send {
    const PATH: &str;

    /// The whole conversation, ready to be sent.
    fn request(model: &str, key: bool, past: &[Value]) -> Value;

    /// What the calls of one answer led to, each with the call's id.
    fn results(results: Vec<(String, Answer)>) -> Vec<Value>;

    fn hear(&mut self, event: Value) -> Result<Sign, Fault>;
}

/// What an event says.
enum Sign {
    Life,
    /// The answer begins, so the model has heard everything up to here.
    Began,
    /// More words, and which of its texts they belong to.
    Words(u64, String),
    Whole(Said),
}

/// One whole answer.
#[derive(Default)]
struct Said {
    /// It goes back like this with every request from now on. Empty if it said nothing.
    items: Vec<Value>,
    calls: Vec<Called>,
}

struct Called {
    id: String,
    name: String,
    input: Value,
}

fn person(text: &str) -> Value {
    json!({ "role": "user", "content": text })
}

pub(super) async fn work(
    agent: &Agent,
    provider: ProviderId,
    brief: &Brief,
    desk: Desk,
) -> Result<(), Halt> {
    let talk = Talk {
        agent,
        provider,
        desk,
    };
    let opening = brief.opening();
    match provider {
        ProviderId::Claude => talk.hold::<claude::Claude>(&opening).await,
        ProviderId::Gpt => talk.hold::<gpt::Gpt>(&opening).await,
        ProviderId::Copilot => Err(Problem::Method.into()),
    }
}

struct Talk<'a> {
    agent: &'a Agent,
    provider: ProviderId,
    desk: Desk,
}

impl Talk<'_> {
    async fn hold<D: Dialect>(&self, opening: &str) -> Result<(), Halt> {
        let mut past = vec![person(opening)];
        let mut reminded = false;
        loop {
            let said = self.answer::<D>(&mut past).await?;
            past.extend(said.items);
            if said.calls.is_empty() {
                if std::mem::replace(&mut reminded, true) {
                    return Ok(());
                }
                past.push(person(REMINDER));
                continue;
            }
            let mut results = Vec::new();
            for call in said.calls {
                let answer = self.desk.call(&call.name, call.input).await;
                if answer.over {
                    return Ok(());
                }
                results.push((call.id, answer));
            }
            past.extend(D::results(results));
        }
    }

    /// Asks until one answer has arrived whole. When it gives up, the words that came last
    /// stay in the run.
    async fn answer<D: Dialect>(&self, past: &mut Vec<Value>) -> Result<Said, Halt> {
        let mut pauses = PAUSES.into_iter();
        let mut cut_off = false;
        loop {
            let pause = match self.ask::<D>(past).await {
                Ok(said) => return Ok(said),
                Err(Fault::Lasting(halt)) => return Err(halt),
                Err(Fault::CutOff) if cut_off => return Err(Halt::CutOff),
                Err(Fault::CutOff) => {
                    cut_off = true;
                    past.push(person(CUT_OFF));
                    Duration::ZERO
                }
                Err(Fault::Passing(problem, wanted)) => {
                    let pause = pauses.next().map(|pause| wanted.unwrap_or(pause));
                    pause
                        .filter(|pause| *pause <= LONGEST_PAUSE)
                        .ok_or(problem)?
                }
            };
            self.desk.unsaid().await;
            sleep(pause).await;
        }
    }

    async fn ask<D: Dialect>(&self, past: &[Value]) -> Result<Said, Fault> {
        // Read anew for each request: a plan's token doesn't last as long as a run.
        let access = self.agent.access(self.provider).await?;
        let key = matches!(access, Access::ApiKey(_));
        let body = D::request(access.model(self.provider), key, past);
        if body.to_string().len() > CONVERSATION_BYTES {
            return Err(Fault::Lasting(Halt::TooLong));
        }
        let api = &self.agent.providers.api;
        let sent = async {
            match &access {
                Access::ApiKey(key) => api.send(self.provider, key, D::PATH, Some(&body)).await,
                Access::ChatGpt(session) => api.send_plan(session, &body).await,
                Access::Copilot(_) => Err(Problem::Method),
            }
        };
        let response = in_time(sent).await??;
        if !response.status().is_success() {
            return Err(fault::refused(response).await);
        }
        let mut events = pin!(events(response, ANSWER_BYTES, Problem::InvalidOutput));
        let mut dialect = D::default();
        let mut latest = String::new();
        let mut text = None;
        loop {
            // Without its last event, an answer broke off.
            let event = in_time(events.next()).await?;
            match dialect.hear(event.ok_or(Problem::Interrupted)??)? {
                Sign::Life => {}
                Sign::Began => self.desk.heard(),
                Sign::Words(from, words) => {
                    latest.push_str(&words);
                    if access.echoed_by(&latest) {
                        return Err(self.echoed().await);
                    }
                    let old = latest.floor_char_boundary(latest.len().saturating_sub(LOOK_BACK));
                    latest.drain(..old);
                    if text.replace(from).is_some_and(|before| before != from) {
                        self.desk.saying("\n\n");
                    }
                    self.desk.saying(&words);
                }
                Sign::Whole(said) => {
                    if access.echoed_by(&json!(said.items).to_string()) {
                        return Err(self.echoed().await);
                    }
                    if text.is_some() {
                        self.desk.said().await;
                    }
                    return Ok(said);
                }
            }
        }
    }

    async fn echoed(&self) -> Fault {
        self.desk.unsaid().await;
        Fault::Lasting(Halt::Echoed)
    }
}

/// Silence isn't asked about again. It has lasted long enough by then.
async fn in_time<T>(what: impl Future<Output = T>) -> Result<T, Fault> {
    let silent = |_| Fault::Lasting(Problem::Timeout.into());
    timeout(SILENCE, what).await.map_err(silent)
}
