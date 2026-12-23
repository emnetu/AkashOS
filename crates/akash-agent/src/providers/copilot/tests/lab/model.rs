//! The model, played by a script: it says what a test tells it and keeps all that the CLI
//! sends it. It speaks the format of OpenAI's chat completions.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use akash_run::INSTRUCTIONS;
use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

#[derive(Clone)]
pub enum Line {
    Text(&'static str),
    /// All in one message.
    Use(Vec<(&'static str, Value)>),
    /// Begins a sentence and never ends it.
    Hang(&'static str),
}

#[derive(Clone, Default)]
pub struct Model {
    lines: Arc<Mutex<VecDeque<Line>>>,
    /// What it was sent for the conversation of a run, and what for anything else.
    pub heard: Arc<Mutex<Vec<Value>>>,
    pub aside: Arc<Mutex<Vec<Value>>>,
    pub hung_up: Arc<AtomicBool>,
}

struct HungUp(Arc<AtomicBool>);

impl Drop for HungUp {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Model {
    /// Where it can be reached.
    pub async fn open(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/v1")
    }

    pub fn play(&self, lines: impl IntoIterator<Item = Line>) {
        *self.lines.lock().unwrap() = lines.into_iter().collect();
        self.heard.lock().unwrap().clear();
        self.aside.lock().unwrap().clear();
        self.hung_up.store(false, Ordering::SeqCst);
    }

    pub fn heard(&self) -> Vec<Value> {
        self.heard.lock().unwrap().clone()
    }

    /// The CLI may ask a model for things of its own, such as a title. They don't use up
    /// the script.
    fn next(&self, asked: &Value) -> Line {
        let start = json!(INSTRUCTIONS.lines().next().unwrap()).to_string();
        if !asked["messages"]
            .to_string()
            .contains(start.trim_matches('"'))
        {
            self.aside.lock().unwrap().push(asked.clone());
            return Line::Text("Something else");
        }
        self.heard.lock().unwrap().push(asked.clone());
        let next = self.lines.lock().unwrap().pop_front();
        next.unwrap_or(Line::Text("I have nothing more to say."))
    }
}

async fn answer(State(model): State<Model>, method: Method, uri: Uri, body: Bytes) -> Response {
    let asked: Value = serde_json::from_slice(&body).unwrap_or_default();
    println!("  > {method} {uri}, {} bytes", body.len());
    if !uri.path().ends_with("/chat/completions") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let line = model.next(&asked);
    let usage = json!({"prompt_tokens": 100, "completion_tokens": 10, "total_tokens": 110});
    let (hangs, text, calls) = match line {
        Line::Text(text) => (false, Some(text), vec![]),
        Line::Hang(text) => (true, Some(text), vec![]),
        Line::Use(calls) => (false, None, calls),
    };
    let calls: Vec<Value> = calls
        .into_iter()
        .enumerate()
        .map(|(at, (name, input))| {
            let id = format!("call_{}_{at}", super::super::next());
            let function = json!({"name": name, "arguments": input.to_string()});
            json!({"index": at, "id": id, "type": "function", "function": function})
        })
        .collect();
    let end = if calls.is_empty() {
        "stop"
    } else {
        "tool_calls"
    };
    if asked["stream"] != true {
        if hangs {
            std::future::pending::<()>().await;
        }
        let mut message = json!({"role": "assistant", "content": text});
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        let choice = json!({"index": 0, "message": message, "finish_reason": end});
        return axum::Json(json!({
            "id": "played", "object": "chat.completion", "created": 1, "model": asked["model"],
            "choices": [choice], "usage": usage
        }))
        .into_response();
    }

    let piece = |delta: Value, end: Value| {
        json!({
            "id": "played", "object": "chat.completion.chunk", "created": 1,
            "model": asked["model"],
            "choices": [{"index": 0, "delta": delta, "finish_reason": end}]
        })
    };
    let mut pieces = vec![piece(
        json!({"role": "assistant", "content": null}),
        Value::Null,
    )];
    for word in text.unwrap_or_default().split_inclusive(' ') {
        pieces.push(piece(json!({"content": word}), Value::Null));
    }
    for mut call in calls {
        let input = call["function"]["arguments"].take();
        let index = call["index"].clone();
        call["function"]["arguments"] = json!("");
        pieces.push(piece(json!({"tool_calls": [call]}), Value::Null));
        let rest = json!({"index": index, "function": {"arguments": input}});
        pieces.push(piece(json!({"tool_calls": [rest]}), Value::Null));
    }
    if !hangs {
        pieces.push(piece(json!({}), json!(end)));
        if asked["stream_options"]["include_usage"] == true {
            let mut last = piece(json!({}), Value::Null);
            last["choices"] = json!([]);
            last["usage"] = usage;
            pieces.push(last);
        }
    }
    let mut sent: Vec<String> = pieces.iter().map(|p| format!("data: {p}\n\n")).collect();
    if !hangs {
        sent.push("data: [DONE]\n\n".into());
    }
    // It notices when nobody listens any more.
    let hung_up = HungUp(model.hung_up.clone());
    let rest = match hangs {
        true => stream::pending().left_stream(),
        false => stream::empty().right_stream(),
    };
    let body = stream::iter(sent).chain(rest).map(move |piece: String| {
        let _ = &hung_up;
        Ok::<_, std::convert::Infallible>(piece)
    });
    let kind = [(header::CONTENT_TYPE, "text/event-stream")];
    (kind, Body::from_stream(body)).into_response()
}
