//! Run only against a disposable project and its isolated worker, never
//! against a host shell. See akash-live's README.

use std::time::Duration;

use akash_proto::{
    ChangeKind, ProjectFile, Repository, SessionId, StreamEvent, TerminalOutput, TerminalSession,
    TerminalSize,
};
use axum::body::BodyDataStream;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use tokio::time::{sleep, timeout};

use super::*;

async fn stream(app: &Router, id: &SessionId, after: u64) -> BodyDataStream {
    let req = request(
        "/api/stream",
        json!({"terminals":[{"session_id":id,"after":after}]}),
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

async fn resize(app: &Router, id: &SessionId, cols: u16, rows: u16) {
    let body = json!({"session_id":id,"size":{"cols":cols,"rows":rows}});
    let response = post(app, "/api/live/terminal/resize", body).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
}

async fn close(app: &Router, id: &SessionId) -> StatusCode {
    post(app, "/api/live/terminal/close", json!({"session_id":id}))
        .await
        .status
}

async fn until(stream: &mut BodyDataStream, marker: &[u8]) -> u64 {
    timeout(Duration::from_secs(15), async {
        let mut output = Vec::new();
        while let Some(chunk) = stream.next().await {
            let line = chunk.unwrap();
            assert!(line.ends_with(b"\n"));
            let StreamEvent::Terminal { event, .. } = serde_json::from_slice(&line).unwrap();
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
            output.drain(..output.len().saturating_sub(marker.len().saturating_sub(1)));
        }
        panic!("the terminal stream ended too soon")
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for {:?}",
            String::from_utf8_lossy(marker)
        )
    })
}

async fn launch(app: &Router, body: &Value, command: &str, marker: &[u8]) -> SessionId {
    let response = post(app, OPEN, body.clone()).await;
    assert_eq!(response.status, StatusCode::OK);
    let id = response.json::<TerminalSession>().session_id;
    let mut output = stream(app, &id, 0).await;
    input(app, &id, command).await;
    until(&mut output, marker).await;
    id
}

async fn interactive_tools(app: &Router, body: &Value, shell: &SessionId) {
    // Leave real, unsaved editor state, a live full-screen monitor and a
    // foreground server behind when all HTTP streams disappear.
    let vim = launch(
        app,
        body,
        concat!(
            "vim -Nu NONE -i NONE -n -c 'call setline(1,\"vim-\".getline(1))' shared.txt && ",
            "test \"$(stty size)\" = '36 120' && printf 'vim-%s\\n' saved\r",
        ),
        b"vim-editor",
    )
    .await;
    let htop = launch(app, body, "htop && printf 'htop-%s\\n' stopped\r", b"Help").await;
    let server = launch(
        app,
        body,
        "python3 -m http.server 8000 --bind 127.0.0.1\r",
        b"Serving HTTP on 127.0.0.1",
    )
    .await;
    for id in [&vim, &htop, &server] {
        resize(app, id, 120, 36).await;
    }
    let live = boot(app).await.live;
    assert_eq!(live.terminals.len(), 4);
    for id in [&vim, &htop, &server] {
        let resumed = live.terminals.iter().find(|s| s.session_id == *id).unwrap();
        assert_eq!(
            resumed.size,
            TerminalSize {
                cols: 120,
                rows: 36
            }
        );
    }

    let mut editor = stream(app, &vim, 0).await;
    until(&mut editor, b"vim-editor").await;
    input(app, &vim, ":wq\r").await;
    until(&mut editor, b"vim-saved").await;
    let mut monitor = stream(app, &htop, 0).await;
    until(&mut monitor, b"Help").await;
    input(app, &htop, "q").await;
    until(&mut monitor, b"htop-stopped").await;

    let mut http = stream(app, &server, 0).await;
    until(&mut http, b"Serving HTTP on 127.0.0.1").await;
    input(app, &server, "\u{1a}").await;
    until(&mut http, b"Stopped").await;
    input(app, &server, "fg\r").await;
    let mut output = stream(app, shell, 0).await;
    input(
        app,
        shell,
        concat!(
            "test \"$(curl -fsS --max-time 8 http://127.0.0.1:8000/shared.txt)\" = vim-editor && ",
            "printf 'server-%s\\n' responded\r",
        ),
    )
    .await;
    until(&mut output, b"server-responded").await;
    input(app, &server, "\u{3}").await;
    until(&mut http, b"Keyboard interrupt received").await;
    for id in [&vim, &htop, &server] {
        assert_eq!(close(app, id).await, StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
#[ignore = "requires an isolated Linux worker, private volumes and a disposable test grant"]
async fn real_pty_through_the_service() {
    let kernel = Arc::new(LinuxKernel::from_env().unwrap());
    let router = app(kernel, Surface::Bundled(SURFACE)).unwrap();
    let app = window::opened(router, &LinuxKernel::window_ticket().unwrap()).await;
    let project = &boot(&app).await.live.projects[0];
    let body = json!({"project_id":project.project_id, "size":{"cols":80,"rows":24}});
    let session = post(&app, OPEN, body.clone())
        .await
        .json::<TerminalSession>();
    let id = &session.session_id;
    let mut first = stream(&app, id, 0).await;
    input(
        &app,
        id,
        concat!(
            "stty -echo; state=here; test -t 0 && test -t 1 && test -t 2 && ",
            "test \"$(stty size)\" = '24 80' && test \"$(id -u)\" = 65531 && ",
            "test \"$PWD\" = /work && test \"$HOME\" = /home/workspace && test -w \"$HOME\" && ",
            "test ! -e /keys && test ! -e /data && test ! -e /state && test ! -e /var/run/docker.sock && ",
            "test \"$(cat /proc/1/comm)\" = akash-pty && ! pgrep -x akashd >/dev/null && ",
            "test -n \"$BASH_VERSION\" && type -P git curl vim less htop python3 ssh >/dev/null && ",
            "test -z \"${!AKASH_@}\" && test -z \"$SSH_AUTH_SOCK\" && test ! -e \"$HOME/.ssh\" && ",
            "printf '\\033[32mrea\\033]2;title\\007dy-\\303\\251\\033[0m\\n'\r",
        ),
    )
    .await;
    let cursor = until(&mut first, b"\x1b[32mready-\xc3\xa9\x1b[0m").await;
    drop(first);
    input(&app, id, "sleep 1; printf 'still %s\\n' \"$state\"\r").await;
    sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        boot(&app).await.live.terminals,
        std::slice::from_ref(&session)
    );
    let mut second = stream(&app, id, cursor).await;
    until(&mut second, b"still here").await;
    resize(&app, id, 132, 45).await;
    input(&app, id, "stty size\r").await;
    until(&mut second, b"45 132").await;

    input(
        &app,
        id,
        concat!(
            "test ! -e .git && git init -q -b main && ",
            "(set -C; printf 'from bash' > shared.txt) && ",
            "test \"$(git status --porcelain)\" = '?? shared.txt' && ",
            "(set -C; printf 'kept' > \"$HOME/smoke\") && ",
            "touch .env && printf 'workspace-%s\\n' written\r",
        ),
    )
    .await;
    until(&mut second, b"workspace-written").await;
    for path in [".env", ".git/HEAD"] {
        let body = json!({"project_id":project.project_id, "path":path});
        assert_eq!(
            post(&app, "/api/live/read", body).await.status,
            StatusCode::FORBIDDEN
        );
    }
    let file = json!({"project_id":project.project_id, "path":"shared.txt"});
    let written = post(&app, "/api/live/read", file.clone())
        .await
        .json::<ProjectFile>();
    assert_eq!(written.text, "from bash");
    let repo = post(
        &app,
        "/api/live/repository",
        json!({"project_id":project.project_id}),
    )
    .await
    .json::<Repository>();
    assert_eq!(repo.branch.as_deref(), Some("main"));
    assert!(
        repo.changes
            .iter()
            .any(|c| c.path == "shared.txt" && c.unstaged == Some(ChangeKind::Untracked))
    );
    let mut save = file.clone();
    save["revision"] = json!(written.revision);
    save["text"] = json!("editor");
    assert_eq!(
        post(&app, "/api/live/save", save).await.status,
        StatusCode::OK
    );
    input(&app, id, "printf 'seen:%s\\n' \"$(cat shared.txt)\"\r").await;
    until(&mut second, b"seen:editor").await;
    drop(second);
    interactive_tools(&app, &body, id).await;
    let saved = post(&app, "/api/live/read", file.clone())
        .await
        .json::<ProjectFile>();
    assert_eq!(saved.text, "vim-editor\n");

    // Nobody is draining HTTP during this burst. The file change tells us
    // Bash got to the end without relying on the speed of the Docker host.
    input(
        &app,
        id,
        "seq 1 100000 && printf 'burst-%s\\n' finished && printf done > shared.tmp && mv shared.tmp shared.txt\r",
    )
    .await;
    let mut watch = file;
    watch["revision"] = json!(saved.revision);
    let changed = post(&app, "/api/live/watch", watch)
        .await
        .json::<ProjectFile>();
    assert_eq!(changed.text, "done");
    let mut replay = stream(&app, id, 0).await;
    let first_line = replay.next().await.unwrap().unwrap();
    let StreamEvent::Terminal { event: gap, .. } = serde_json::from_slice(&first_line).unwrap();
    assert!(matches!(gap.event, TerminalOutput::Gap));
    until(&mut replay, b"burst-finished").await;
    input(
        &app,
        id,
        "(trap '' HUP; exec sleep 60) </dev/null >/dev/null 2>&1 & echo $! > \"$HOME/job\"; printf 'job-%s\\n' started\r",
    )
    .await;
    until(&mut replay, b"job-started").await;
    assert_eq!(close(&app, id).await, StatusCode::NO_CONTENT);
    until(&mut replay, b"").await;
    assert_eq!(close(&app, id).await, StatusCode::GONE);

    let next = post(&app, OPEN, body).await.json::<TerminalSession>();
    let mut output = stream(&app, &next.session_id, 0).await;
    input(
        &app,
        &next.session_id,
        concat!(
            "job=$(cat \"$HOME/job\"); while kill -0 \"$job\" 2>/dev/null; do sleep .1; done; ",
            "printf 'saved:%s:%s\\n' \"$(cat \"$HOME/smoke\")\" \"$(cat shared.txt)\"\r",
        ),
    )
    .await;
    until(&mut output, b"saved:kept:done").await;

    // No user key, SSH agent or interactive prompt. A refusal after the
    // SSH handshake is success; a DNS failure or TCP timeout is not.
    input(
        &app,
        &next.session_id,
        concat!(
            "ssh -T -F /dev/null -o BatchMode=yes -o ConnectTimeout=8 ",
            "-o IdentityAgent=none -o IdentityFile=none -o PreferredAuthentications=none ",
            "-o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=/tmp/smoke-hosts ",
            "git@github.com\r",
        ),
    )
    .await;
    until(&mut output, b"Permission denied (publickey)").await;
    assert_eq!(close(&app, &next.session_id).await, StatusCode::NO_CONTENT);
}
