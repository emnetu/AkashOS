//! Run only against a disposable project and its isolated worker, never
//! against a host shell. See akash-live's README.

use std::time::Duration;

use akash_proto::{
    ChangeKind, MachineOwner, MachineScope, ProjectFile, Repository, SessionId, StreamEvent,
    TerminalColor, TerminalEvent, TerminalOutput, TerminalSession, TerminalSize,
};
use axum::body::BodyDataStream;
use futures_util::StreamExt;
use tokio::time::{sleep, timeout};

use super::*;

async fn stream(app: &Router, id: &SessionId, after: u64) -> BodyDataStream {
    subscribe(app, json!([{"session_id":id,"after":after}])).await
}

async fn subscribe(app: &Router, cursors: Value) -> BodyDataStream {
    let req = request("/api/stream", json!({"terminals":cursors}));
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/x-ndjson");
    response.into_body().into_data_stream()
}

async fn expect_session_usage(app: &Router, session_id: &SessionId) {
    let req = request("/api/stream", json!({"machine":true}));
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut lines = response.into_body().into_data_stream();
    let owner = MachineOwner::Terminal {
        session_id: session_id.clone(),
    };
    timeout(Duration::from_secs(5), async {
        while let Some(line) = lines.next().await {
            let StreamEvent::Machine { reading } = serde_json::from_slice(&line.unwrap()).unwrap()
            else {
                panic!("unexpected source in a machine-only stream");
            };
            if let Some(work) = reading.workloads.iter().find(|w| w.owner == owner) {
                assert_eq!(work.scope, MachineScope::WorkspaceContainer);
                assert!(work.resident_bytes.is_some_and(|n| n > 0));
                return;
            }
        }
        panic!("machine stream ended before the session reported");
    })
    .await
    .expect("no reading for the open terminal");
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

async fn until(stream: &mut BodyDataStream, marker: &str) -> TerminalEvent {
    timeout(Duration::from_secs(15), async {
        while let Some(chunk) = stream.next().await {
            let line = chunk.unwrap();
            assert!(line.ends_with(b"\n"));
            let StreamEvent::Terminal { event, .. } = serde_json::from_slice(&line).unwrap() else {
                panic!("unexpected source in a terminal-only stream");
            };
            match &event.event {
                TerminalOutput::Screen(screen) if !marker.is_empty() => {
                    if screen
                        .scrollback
                        .iter()
                        .chain(screen.rows.iter().map(|r| &r.line))
                        .any(|line| {
                            line.runs
                                .iter()
                                .map(|run| run.text.as_str())
                                .collect::<String>()
                                .contains(marker)
                        })
                    {
                        return event;
                    }
                }
                TerminalOutput::Screen(_) => {}
                TerminalOutput::Ended if marker.is_empty() => return event,
                TerminalOutput::Ended => panic!("shell exited before {marker}"),
            }
        }
        panic!("the terminal stream ended too soon")
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {marker}"))
}

async fn launch(app: &Router, body: &Value, command: &str, marker: &str) -> SessionId {
    let response = post(app, OPEN, body.clone()).await;
    assert_eq!(response.status, StatusCode::OK);
    let id = response.json::<TerminalSession>().session_id;
    let mut output = stream(app, &id, 0).await;
    input(app, &id, command).await;
    until(&mut output, marker).await;
    id
}

async fn shell_home(app: &Router, body: &Value) {
    let first = launch(
        app,
        body,
        "(set -C; printf 'workspace_test=river\\n' > ~/.bashrc) && printf 'rc-%s\\n' saved\r",
        "rc-saved",
    )
    .await;
    let mut output = stream(app, &first, 0).await;
    input(
        app,
        &first,
        "grep -q 'workspace_test=[r]iver' ~/.bash_history && printf 'history-%s\\n' saved\r",
    )
    .await;
    until(&mut output, "history-saved").await;
    assert_eq!(close(app, &first).await, StatusCode::NO_CONTENT);

    let next = launch(
        app,
        body,
        concat!(
            "test \"$workspace_test\" = river && history | grep -q 'workspace_test=[r]iver' && ",
            "printf 'home-%s\\n' restored\r",
        ),
        "home-restored",
    )
    .await;
    assert_eq!(close(app, &next).await, StatusCode::NO_CONTENT);
}

async fn twelve_terminals(app: &Router, body: &Value, shell: &SessionId) {
    let mut ids = vec![shell.clone()];
    for _ in 1..12 {
        let session = post(app, OPEN, body.clone())
            .await
            .json::<TerminalSession>();
        ids.push(session.session_id);
    }
    let cursors = ids
        .iter()
        .map(|id| json!({"session_id":id}))
        .collect::<Vec<_>>();
    let mut window = subscribe(app, json!(cursors)).await;
    let mut pending = ids.clone();
    timeout(Duration::from_secs(5), async {
        while !pending.is_empty() {
            let line = window.next().await.unwrap().unwrap();
            let StreamEvent::Terminal { session_id, event } =
                serde_json::from_slice(&line).unwrap()
            else {
                panic!("unexpected source in a terminal-only stream");
            };
            if pending.contains(&session_id) {
                assert!(matches!(event.event, TerminalOutput::Screen(screen) if screen.full));
                pending.retain(|id| *id != session_id);
            }
        }
    })
    .await
    .unwrap();
    let glance = post(app, "/api/glance", json!({"seq":7,"query":"mail"}));
    let answer = timeout(Duration::from_millis(100), glance).await.unwrap();
    assert_eq!(answer.json::<akash_proto::Glance>().seq, 7);
    for id in &ids[1..] {
        assert_eq!(close(app, id).await, StatusCode::NO_CONTENT);
    }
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
        "vim-editor",
    )
    .await;
    let htop = launch(app, body, "htop && printf 'htop-%s\\n' stopped\r", "Help").await;
    let server = launch(
        app,
        body,
        "python3 -m http.server 8000 --bind 127.0.0.1\r",
        "Serving HTTP on 127.0.0.1",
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
    let resumed = until(&mut editor, "vim-editor").await;
    assert!(matches!(resumed.event, TerminalOutput::Screen(screen) if screen.alternate));
    input(app, &vim, ":wq\r").await;
    until(&mut editor, "vim-saved").await;
    drop(editor);
    let mut monitor = stream(app, &htop, 0).await;
    until(&mut monitor, "Help").await;
    input(app, &htop, "q").await;
    until(&mut monitor, "htop-stopped").await;
    drop(monitor);

    let mut http = stream(app, &server, 0).await;
    until(&mut http, "Serving HTTP on 127.0.0.1").await;
    input(app, &server, "\u{1a}").await;
    until(&mut http, "Stopped").await;
    input(app, &server, "fg\r").await;
    drop(http);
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
    until(&mut output, "server-responded").await;
    drop(output);
    let mut http = stream(app, &server, 0).await;
    input(app, &server, "\u{3}").await;
    until(&mut http, "Keyboard interrupt received").await;
    drop(http);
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
            "test \"$(stty size)\" = '24 80' && test \"$(id -un)\" = workspace && ",
            "test \"$(id -u)\" = \"$(stat -c %u .)\" && test \"$(id -g)\" = \"$(stat -c %g .)\" && ",
            "test \"$(getent passwd \"$(id -u)\" | cut -d: -f6)\" = \"$HOME\" && ",
            "test \"$PWD\" = /work && test \"$HOME\" = /home/workspace && test -w \"$HOME\" && ",
            "test ! -e /keys && test ! -e /data && test ! -e /state && test ! -e /var/run/docker.sock && ",
            "test \"$(cat /proc/1/comm)\" = akash-pty && ! pgrep -x akashd >/dev/null && ",
            "test -n \"$BASH_VERSION\" && type -P git curl vim less htop python3 ssh >/dev/null && ",
            "test -z \"${!AKASH_@}\" && test -z \"$SSH_AUTH_SOCK\" && test ! -e \"$HOME/.ssh\" && ",
            "printf '\\033[32mrea\\033]2;title\\007dy-\\303\\251\\033[0m\\n'\r",
        ),
    )
    .await;
    let ready = until(&mut first, "ready-\u{e9}").await;
    let cursor = ready.seq;
    let TerminalOutput::Screen(screen) = ready.event else {
        panic!()
    };
    assert!(
        screen
            .rows
            .iter()
            .flat_map(|row| &row.line.runs)
            .any(|run| {
                run.text.contains("ready-\u{e9}") && run.style.fg == Some(TerminalColor::Index(2))
            })
    );
    drop(first);
    expect_session_usage(&app, id).await;
    input(&app, id, "sleep 1; printf 'still %s\\n' \"$state\"\r").await;
    sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        boot(&app).await.live.terminals,
        std::slice::from_ref(&session)
    );
    let mut second = stream(&app, id, cursor).await;
    until(&mut second, "still here").await;
    resize(&app, id, 132, 45).await;
    input(&app, id, "stty size\r").await;
    until(&mut second, "45 132").await;

    input(
        &app,
        id,
        concat!(
            "test ! -e .git && git init -q -b main && ",
            "(set -C; printf 'from bash' > shared.txt) && test -O shared.txt && ",
            "test \"$(git status --porcelain)\" = '?? shared.txt' && ",
            "(set -C; printf 'kept' > \"$HOME/smoke\") && ",
            "touch .env && printf 'workspace-%s\\n' written\r",
        ),
    )
    .await;
    until(&mut second, "workspace-written").await;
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
    let owner: u32 = std::env::var("AKASH_SERVICE_UID")
        .map(|uid| uid.parse().unwrap())
        .unwrap_or(65532);
    input(
        &app,
        id,
        &format!(
            "test \"$(stat -c %u shared.txt)\" = {owner} && printf 'seen:%s\\n' \"$(cat shared.txt)\"\r"
        ),
    )
    .await;
    until(&mut second, "seen:editor").await;
    drop(second);
    shell_home(&app, &body).await;
    twelve_terminals(&app, &body, id).await;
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
    let mut watch = file.clone();
    watch["revision"] = json!(saved.revision);
    let event = next_file_change(&app, watch).await;
    let changed = post(&app, "/api/live/read", file)
        .await
        .json::<ProjectFile>();
    assert_eq!(event["revision"], changed.revision);
    assert_eq!(changed.text, "done");
    let mut replay = stream(&app, id, 0).await;
    let burst = until(&mut replay, "burst-finished").await;
    assert!(matches!(burst.event, TerminalOutput::Screen(screen) if screen.scrollback_len == 512));
    input(
        &app,
        id,
        "(trap '' HUP; exec sleep 60) </dev/null >/dev/null 2>&1 & echo $! > \"$HOME/job\"; printf 'job-%s\\n' started\r",
    )
    .await;
    until(&mut replay, "job-started").await;
    assert_eq!(close(&app, id).await, StatusCode::NO_CONTENT);
    until(&mut replay, "").await;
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
    until(&mut output, "saved:kept:done").await;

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
    until(&mut output, "Permission denied (publickey)").await;
    assert_eq!(close(&app, &next.session_id).await, StatusCode::NO_CONTENT);
}
