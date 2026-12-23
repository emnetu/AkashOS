//! Run only against a disposable project and its isolated worker, never
//! against a host shell. See akash-live's README.

use std::time::Duration;

use akash_proto::{SessionId, TerminalEvent, TerminalOutput, TerminalSession};
use axum::body::BodyDataStream;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use tokio::time::{sleep, timeout};

use super::*;

async fn stream(app: &Router, id: &SessionId, after: u64) -> BodyDataStream {
    let req = request(
        "/api/live/terminal/stream",
        json!({"session_id":id,"after":after}),
    );
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/x-ndjson");
    response.into_body().into_data_stream()
}

async fn input(app: &Router, id: &SessionId, text: &str) {
    let body = json!({"session_id":id,"input":text});
    let response = post(app, "/api/live/terminal/input", body).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
}

async fn until(stream: &mut BodyDataStream, marker: &[u8]) -> u64 {
    timeout(Duration::from_secs(5), async {
        let mut output = Vec::new();
        while let Some(chunk) = stream.next().await {
            let line = chunk.unwrap();
            assert!(line.ends_with(b"\n"));
            let event: TerminalEvent = serde_json::from_slice(&line).unwrap();
            match event.event {
                TerminalOutput::Output { bytes_b64 } => {
                    output.extend(STANDARD.decode(bytes_b64).unwrap())
                }
                TerminalOutput::Resized { .. } => continue,
                TerminalOutput::Ended if marker.is_empty() => return event.seq,
                _ => panic!("unexpected gap or early exit"),
            }
            if !marker.is_empty() && output.windows(marker.len()).any(|bytes| bytes == marker) {
                return event.seq;
            }
        }
        panic!("the terminal stream ended too soon")
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires an isolated Linux worker, private volumes and a disposable test grant"]
async fn real_pty_through_the_service() {
    let kernel = Arc::new(LinuxKernel::from_env().unwrap());
    let router = app(kernel, Surface::Bundled(SURFACE)).unwrap();
    let app = window::opened(router, &LinuxKernel::window_ticket().unwrap()).await;
    let project = &boot(&app).await.live.projects[0];
    let body = json!({"project_id":project.project_id, "size":{"cols":80,"rows":24}});
    let session = post(&app, OPEN, body).await.json::<TerminalSession>();
    let id = &session.session_id;
    let mut first = stream(&app, id, 0).await;
    input(
        &app,
        id,
        concat!(
            "stty -echo; state=here; test -t 0 && test -t 1 && test -t 2 && ",
            "test \"$(stty size)\" = '24 80' && test \"$(id -u)\" = 65531 && ",
            "test \"$PWD\" = /work && test ! -e /keys && test ! -e /project && ",
            "test ! -e /proc && test ! -e /bridge && test ! -e /data && ",
            "test -z \"$AKASH_KEYS$AKASH_DATA$AKASH_PROJECTS\" && ",
            "printf '\\033[32mready\\033[0m\\n'\r",
        ),
    )
    .await;
    let cursor = until(&mut first, b"\x1b[32mready\x1b[0m").await;
    drop(first);
    input(&app, id, "sleep 1; printf 'still %s\\n' \"$state\"\r").await;
    sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        boot(&app).await.live.terminals,
        std::slice::from_ref(&session)
    );
    let mut second = stream(&app, id, cursor).await;
    until(&mut second, b"still here").await;
    let resize = json!({"session_id":id,"size":{"cols":132,"rows":45}});
    assert_eq!(
        post(&app, "/api/live/terminal/resize", resize).await.status,
        StatusCode::NO_CONTENT
    );
    input(&app, id, "stty size\r").await;
    until(&mut second, b"45 132").await;
    let close = json!({"session_id":id});
    assert_eq!(
        post(&app, "/api/live/terminal/close", close.clone())
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    until(&mut second, b"").await;
    assert_eq!(
        post(&app, "/api/live/terminal/close", close).await.status,
        StatusCode::GONE
    );
}
