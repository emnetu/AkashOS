use std::future::pending;

use akash_kernel::MemoryKernel;
use akash_proto::{
    Actor, MemoryConsent, MemoryScope, MemorySource, PlaceId, Setting, WINDOW_HEADER,
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tower::ServiceExt;

use super::*;
use crate::{Surface, open, reply::Fault};

const CLEAR: &str = "I prefer red labels.";
const UNSURE: &str = "We use blue ink.";

struct Window {
    s: Arc<Services>,
    router: Router,
    proof: String,
}

impl Window {
    fn new() -> Self {
        let kernel = Arc::new(MemoryKernel::new(1000).unwrap());
        let (router, s) = open(kernel.clone(), Surface::Bundled(&[]), None).unwrap();
        let proof = s
            .window
            .enter(&kernel.window_ticket().unwrap())
            .unwrap()
            .unwrap()
            .proof;
        s.memories
            .set_consent(MemoryConsent {
                enabled: true,
                automatic: true,
            })
            .unwrap();
        s.fs.by(Actor::Person)
            .set(Setting::Provider(Some(ProviderId::Copilot)), None)
            .unwrap();
        Self { s, router, proof }
    }

    fn submit(&self, words: &str, scope: Value) {
        let ask = serde_json::from_value(json!({
            "ask": {"type": "request", "request": words},
            "memory": {"input": "typed", "scope": scope}
        }))
        .unwrap();
        let line = self.s.memories.candidate(&ask).unwrap().unwrap();
        self.s.conversation.submit(
            Arc::downgrade(&self.s),
            Some(line),
            Some(ProviderId::Copilot),
        );
    }

    async fn post(&self, path: &str, data: Value) -> Value {
        let request = Request::post(path)
            .header("host", "127.0.0.1:7777")
            .header("origin", "http://127.0.0.1:7777")
            .header(WINDOW_HEADER, &self.proof)
            .header("content-type", "application/json")
            .body(Body::from(data.to_string()))
            .unwrap();
        let reply = self.router.clone().oneshot(request).await.unwrap();
        assert!(reply.status().is_success(), "{}", reply.status());
        if reply.status() == StatusCode::NO_CONTENT {
            return Value::Null;
        }
        serde_json::from_slice(&to_bytes(reply.into_body(), usize::MAX).await.unwrap()).unwrap()
    }

    async fn interrupt(&self, during: impl Future<Output = ()>) -> Vec<Remembered> {
        let (started, choosing) = oneshot::channel();
        let selection = finish_with(&self.s, None, async move |_, _| {
            started.send(()).unwrap();
            pending().await
        });
        let stop = async {
            choosing.await.unwrap();
            during.await;
            shutdown(self.s.clone()).await.unwrap();
        };
        let (receipts, ()) = tokio::join!(selection, stop);
        receipts.unwrap()
    }
}

#[tokio::test]
async fn shutdown_keeps_only_clear_lines_in_their_own_scope_once() {
    let w = Window::new();
    w.submit(CLEAR, json!({"project":"lake"}));
    w.submit(UNSURE, json!("everywhere"));
    let mut saves = w.s.memory_saves.subscribe();
    shutdown(w.s.clone()).await.unwrap();
    let seq = saves.try_recv().unwrap();
    let saved = w.s.memories.current_receipt(seq).unwrap().unwrap().memory;
    assert_eq!(
        saved.fact.scope,
        MemoryScope::Project(PlaceId("lake".into()))
    );
    assert_eq!(saved.fact.sentence, CLEAR);
    assert!(saved.source.guessed());
    assert!(saves.try_recv().is_err());
    assert!(w.s.conversation.pending().is_empty());
}

#[tokio::test]
async fn a_waiting_leave_cannot_start_a_choice_at_shutdown() {
    let w = Window::new();
    w.submit(CLEAR, json!("everywhere"));
    let turn = w.s.conversation.finishing.lock().await;
    let mut leave = std::pin::pin!(finish_with(&w.s, None, async |_, _| panic!("new choice")));
    assert!(futures_util::poll!(&mut leave).is_pending());
    let mut stop = std::pin::pin!(shutdown(w.s.clone()));
    assert!(futures_util::poll!(&mut stop).is_pending());
    drop(turn);
    assert!(leave.await.unwrap().is_empty());
    stop.await.unwrap();
    assert_eq!(w.s.memories.export().unwrap().len(), 1);
}

#[tokio::test]
async fn shutdown_finishes_the_active_batch_before_the_newer_lines() {
    let w = Window::new();
    w.submit(CLEAR, json!("everywhere"));
    w.submit(UNSURE, json!("everywhere"));
    let newer = "I prefer green labels.";
    let receipts = w
        .interrupt(async { w.submit(newer, json!("everywhere")) })
        .await;
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].memory.fact.sentence, CLEAR);
    let saved = w.s.memories.export().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].fact.sentence, newer);
}

#[tokio::test]
async fn a_completed_rejection_is_never_a_local_choice() {
    for rejected in [Ok(Some(vec![])), Err(Fault::internal())] {
        let failed = rejected.is_err();
        let w = Window::new();
        w.submit(CLEAR, json!("everywhere"));
        let (started, choosing) = oneshot::channel();
        let (answer, result) = oneshot::channel();
        let selection = finish_with(&w.s, None, async move |_, _| {
            started.send(()).unwrap();
            result.await.unwrap()
        });
        let stop = async {
            choosing.await.unwrap();
            answer.send(rejected).unwrap();
            // Both the result and shutdown are ready on the next poll.
            shutdown(w.s.clone()).await.unwrap();
        };
        let (receipts, ()) = tokio::join!(selection, stop);
        assert_eq!(receipts.is_err(), failed);
        assert!(receipts.unwrap_or_default().is_empty());
        assert!(w.s.memories.export().unwrap().is_empty());
    }
}

#[tokio::test]
async fn revoking_then_restoring_consent_discards_both_batches() {
    let w = Window::new();
    w.submit(CLEAR, json!("everywhere"));
    let receipts = w
        .interrupt(async {
            w.submit("I always draw maps.", json!("everywhere"));
            let path = "/api/memory/consent";
            w.post(path, json!({"enabled":true})).await;
            w.post(path, json!({"enabled":true,"automatic":true})).await;
        })
        .await;
    assert!(receipts.is_empty());
    assert!(w.s.memories.export().unwrap().is_empty());
}

#[tokio::test]
async fn explicit_words_win_and_the_same_topic_in_another_project_survives() {
    let w = Window::new();
    w.submit(CLEAR, json!("everywhere"));
    let receipts = w
        .interrupt(async {
            w.submit("I prefer orange labels.", json!("everywhere"));
            w.submit(CLEAR, json!({"project":"lake"}));
            w.post(
                "/api/memory/remember",
                json!({
                    "sentence":"I prefer gold labels.", "scope":"everywhere"
                }),
            )
            .await;
        })
        .await;
    assert!(receipts.is_empty());
    let saved = w.s.memories.export().unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().any(|m| m.source == MemorySource::RememberThis
        && m.fact.sentence == "I prefer gold labels."
        && m.fact.scope == MemoryScope::Everywhere));
    assert!(saved.iter().any(|m| m.source.guessed()
        && m.fact.sentence == CLEAR
        && m.fact.scope == MemoryScope::Project(PlaceId("lake".into()))));
}

#[tokio::test]
async fn undo_and_forget_cannot_be_reversed_by_shutdown() {
    for undo in [true, false] {
        let w = Window::new();
        let saved = w
            .post(
                "/api/memory/remember",
                json!({
                    "sentence":"Keep the map dry.", "scope":"everywhere"
                }),
            )
            .await;
        w.submit(CLEAR, json!("everywhere"));
        let receipts = w
            .interrupt(async {
                w.submit("I always draw maps.", json!("everywhere"));
                if undo {
                    w.post(&format!("/api/history/{}/undo", saved["undo"]), json!({}))
                        .await;
                } else {
                    let preview = w.post("/api/memory/forget/preview", json!("all")).await;
                    w.post(
                        "/api/memory/forget",
                        json!({
                            "target":"all", "seen":preview["deed"]["seen"]
                        }),
                    )
                    .await;
                }
            })
            .await;
        assert!(receipts.is_empty());
        assert!(w.s.memories.export().unwrap().is_empty());
    }
}
