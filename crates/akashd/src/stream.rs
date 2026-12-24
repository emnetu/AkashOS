//! Sends the agent's events to the surface as they happen, one JSON object per line.

use std::{convert::Infallible, future::Future};

use akash_kernel::SharedKernel;
use akash_proto::{AgentEvent, Notice, NoticeReason, Timing};
use axum::{
    body::{Body, Bytes},
    http::header,
    response::{IntoResponse, Response},
};
use futures_util::stream;
use tokio::{sync::mpsc, task::JoinSet};

/// Starts the work and streams what it sends.
///
/// The work belongs to the response. When the browser goes away the server drops the
/// response, which stops the work wherever it is.
pub fn answer<W>(kernel: SharedKernel, work: impl FnOnce(mpsc::Sender<AgentEvent>) -> W) -> Response
where
    W: Future<Output = ()> + Send + 'static,
{
    let (out, events) = mpsc::channel(8);
    let started_us = kernel.uptime_us();
    let mut running = JoinSet::new();
    running.spawn(work(out));
    let answer = Answer {
        events,
        kernel,
        started_us,
        stage: Stage::Waiting,
        _running: running,
    };
    let lines = stream::unfold(answer, |mut answer| async {
        let mut line = serde_json::to_vec(&answer.next().await?).ok()?;
        line.push(b'\n');
        Some((Ok::<_, Infallible>(Bytes::from(line)), answer))
    });
    (
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        Body::from_stream(lines),
    )
        .into_response()
}

struct Answer {
    events: mpsc::Receiver<AgentEvent>,
    kernel: SharedKernel,
    started_us: u64,
    stage: Stage,
    _running: JoinSet<()>,
}

enum Stage {
    Waiting,
    /// The view is there and somebody is saying something about it.
    Speaking,
    Answered,
    Finished,
}

impl Answer {
    async fn next(&mut self) -> Option<AgentEvent> {
        if let Stage::Finished = self.stage {
            return None;
        }
        let event = match self.events.recv().await {
            Some(event) => event,
            None => self.missing(),
        };
        match event {
            AgentEvent::Thinking { .. } | AgentEvent::Said { .. } => {}
            AgentEvent::View {
                coming: Some(_), ..
            } => self.stage = Stage::Speaking,
            AgentEvent::View { .. } | AgentEvent::Notice { .. } => self.stage = Stage::Answered,
            AgentEvent::Done { .. } => self.stage = Stage::Finished,
        }
        Some(event)
    }

    /// Completes the answer of an agent that stopped halfway. The surface can always
    /// count on a view or a notice, and then exactly one `Done`.
    fn missing(&self) -> AgentEvent {
        match self.stage {
            Stage::Speaking => AgentEvent::Notice {
                notice: Notice {
                    reason: NoticeReason::Internal,
                    title: "The words stopped".into(),
                    detail: "Something went wrong inside AkashOS. What you see here is right."
                        .into(),
                    can_compose_locally: false,
                    next: None,
                },
            },
            Stage::Waiting => AgentEvent::Notice {
                notice: Notice {
                    reason: NoticeReason::Internal,
                    title: "That didn't work".into(),
                    detail: "Something went wrong inside AkashOS. Your things are safe.".into(),
                    can_compose_locally: false,
                    next: None,
                },
            },
            Stage::Answered | Stage::Finished => AgentEvent::Done {
                memory: None,
                timing: Timing {
                    total_ms: (self.kernel.uptime_us() - self.started_us) as f64 / 1000.0,
                    ..Timing::default()
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{future::pending, sync::Arc, time::Duration};

    use akash_kernel::MemoryKernel;
    use akash_proto::Stage as Step;
    use axum::{Router, body::to_bytes, routing::get};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        sync::Notify,
        time::timeout,
    };

    use super::*;

    const THINKING: AgentEvent = AgentEvent::Thinking {
        stage: Step::Composing,
    };
    const DONE: AgentEvent = AgentEvent::Done {
        memory: None,
        timing: Timing {
            view_ms: 0.0,
            words_ms: None,
            gather_ms: 1.0,
            compose_ms: 2.0,
            check_ms: 3.0,
            total_ms: 6.0,
        },
    };

    fn notice() -> AgentEvent {
        AgentEvent::Notice {
            notice: Notice {
                reason: NoticeReason::NothingFound,
                title: "Nothing found".into(),
                detail: "Try another name.".into(),
                can_compose_locally: false,
                next: None,
            },
        }
    }

    fn kernel() -> SharedKernel {
        Arc::new(MemoryKernel::new(0).unwrap())
    }

    async fn heard<W: Future<Output = ()> + Send + 'static>(
        work: impl FnOnce(mpsc::Sender<AgentEvent>) -> W,
    ) -> Vec<AgentEvent> {
        let body = answer(kernel(), work).into_body();
        let bytes = timeout(Duration::from_secs(5), to_bytes(body, usize::MAX));
        String::from_utf8(bytes.await.unwrap().unwrap().into())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn an_agent_that_breaks_still_leaves_a_complete_answer() {
        let events = heard(|out| async move {
            out.send(THINKING).await.unwrap();
            panic!("on purpose, before answering");
        })
        .await;
        let [first, AgentEvent::Notice { notice: words }, last] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!((first, words.reason), (&THINKING, NoticeReason::Internal));
        assert!(matches!(last, AgentEvent::Done { .. }));

        let events = heard(|out| async move {
            out.send(notice()).await.unwrap();
        })
        .await;
        assert_eq!(events[0], notice());
        assert!(matches!(events[1..], [AgentEvent::Done { .. }]));
    }

    #[tokio::test]
    async fn done_is_the_end_even_if_the_agent_lingers() {
        let events = heard(|out| async move {
            for event in [notice(), DONE, THINKING] {
                out.send(event).await.unwrap();
            }
            pending().await
        })
        .await;
        assert_eq!(events, [notice(), DONE]);
    }

    #[tokio::test]
    async fn closing_the_window_stops_the_agent() {
        struct Working(Arc<Notify>);
        impl Drop for Working {
            fn drop(&mut self) {
                self.0.notify_one();
            }
        }

        let stopped = Arc::new(Notify::new());
        let working = stopped.clone();
        let app = Router::new().route(
            "/",
            get(move || async move {
                answer(kernel(), |out| async move {
                    let _working = Working(working);
                    out.send(THINKING).await.unwrap();
                    pending().await
                })
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });

        let mut window = TcpStream::connect(address).await.unwrap();
        window
            .write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut seen = String::new();
        while !seen.contains("composing") {
            let mut some = [0; 512];
            let count = window.read(&mut some).await.unwrap();
            assert!(count > 0, "the answer ended early: {seen}");
            seen.push_str(&String::from_utf8_lossy(&some[..count]));
        }
        drop(window);
        timeout(Duration::from_secs(5), stopped.notified())
            .await
            .expect("the agent should stop when nobody is listening");
    }
}
