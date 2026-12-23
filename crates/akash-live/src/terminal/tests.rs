use akash_kernel::{LinuxKernel, MemoryKernel};
use akash_proto::{
    MouseEncoding, ProjectRef, RestoreProject, RestoreScope, TerminalColor, TerminalMouse,
    TerminalScreen,
};
use tokio::sync::Mutex as AsyncMutex;

use super::*;

mod saving;

const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

// A byte transport for testing the service on non-Linux hosts, not a shell.
struct Transport {
    output: AsyncMutex<mpsc::Receiver<Vec<u8>>>,
    input: mpsc::Sender<Attempt>,
    sizes: mpsc::Sender<TerminalSize>,
}

struct Attempt {
    bytes: Vec<u8>,
    accepted: oneshot::Sender<usize>,
}

async fn accept(input: &mut mpsc::Receiver<Attempt>) -> Vec<u8> {
    let Attempt { bytes, accepted } = input.recv().await.unwrap();
    accepted.send(bytes.len()).unwrap();
    bytes
}

#[async_trait::async_trait]
impl Terminal for Transport {
    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(chunk) = self.output.lock().await.recv().await else {
            return Ok(0);
        };
        buffer[..chunk.len()].copy_from_slice(&chunk);
        Ok(chunk.len())
    }

    async fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let (accepted, result) = oneshot::channel();
        self.input
            .send(Attempt {
                bytes: bytes.to_vec(),
                accepted,
            })
            .await
            .map_err(io::Error::other)?;
        result.await.map_err(io::Error::other)
    }

    async fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.sizes
            .try_send(TerminalSize { cols, rows })
            .map_err(io::Error::other)
    }
}

struct Peer {
    id: SessionId,
    output: mpsc::Sender<Vec<u8>>,
    input: mpsc::Receiver<Attempt>,
    sizes: mpsc::Receiver<TerminalSize>,
}

fn workspace() -> Workspace {
    Workspace::new(Arc::new(MemoryKernel::new(0).unwrap())).unwrap()
}

fn info(name: &str) -> TerminalSession {
    TerminalSession {
        project_id: ProjectId("a".into()),
        session_id: SessionId(name.into()),
        size: SIZE,
    }
}

async fn start(workspace: &Workspace, name: &str) -> Peer {
    start_as(workspace, info(name)).await
}

fn transport(id: SessionId) -> (Box<dyn Terminal>, Peer) {
    let (output, chunks) = mpsc::channel(1);
    let (writes, input) = mpsc::channel(1);
    let (resize, sizes) = mpsc::channel(1);
    let transport = Transport {
        output: AsyncMutex::new(chunks),
        input: writes,
        sizes: resize,
    };
    let peer = Peer {
        id,
        output,
        input,
        sizes,
    };
    (Box::new(transport), peer)
}

async fn start_as(workspace: &Workspace, info: TerminalSession) -> Peer {
    let (pty, peer) = transport(info.session_id.clone());
    let place = workspace.terminals.place(&info.project_id, info.size);
    let started = workspace
        .terminals
        .start(info, place.unwrap(), async { Ok(pty) });
    started.await.unwrap();
    peer
}

fn listen(workspace: &Workspace, id: &SessionId, after: u64) -> Listener {
    workspace
        .listen(TerminalCursor {
            session_id: id.clone(),
            after,
        })
        .unwrap()
}

async fn next(listener: &mut Listener) -> TerminalEvent {
    timeout(Duration::from_secs(2), listener.next_event())
        .await
        .unwrap()
        .unwrap()
}

fn screen(event: TerminalEvent) -> TerminalScreen {
    let TerminalOutput::Screen(screen) = event.event else {
        panic!("terminal ended before drawing")
    };
    screen
}

#[tokio::test]
async fn a_reload_gets_a_complete_styled_screen_even_after_split_utf8_and_csi() {
    let workspace = workspace();
    let mut peer = start(&workspace, "first").await;
    let mut first = listen(&workspace, &peer.id, 0);
    let initial = next(&mut first).await;
    let after = initial.seq;
    assert!(screen(initial).full);
    drop(first);

    // More chunks than the transport can hold, with nobody listening.
    timeout(Duration::from_secs(2), async {
        for part in [
            b"start\x1b[1;3".as_slice(),
            b"2;48;2;12;34;56m\xf0\x9f",
            b"\x8c\x8a\x1b[0m",
            b"\x1b[6n!",
        ] {
            peer.output.send(part.to_vec()).await.unwrap();
        }
        assert_eq!(accept(&mut peer.input).await, b"\x1b[1;8R");
    })
    .await
    .unwrap();
    let mut second = listen(&workspace, &peer.id, after);
    let mut delta = screen(next(&mut second).await);
    while delta.cursor.col < 8 {
        delta = screen(next(&mut second).await);
    }
    assert!(!delta.full);
    assert_eq!(delta.rows.len(), 1);
    let mut reload = listen(&workspace, &peer.id, 0);
    let json = serde_json::to_string(&next(&mut reload).await).unwrap();
    assert!(!json.contains("\\u001b"));
    let full = screen(serde_json::from_str(&json).unwrap());
    assert!(full.full);
    assert_eq!(full.rows.len(), usize::from(SIZE.rows));
    assert_eq!(full.rows[0], delta.rows[0]);
    let runs = &full.rows[0].line.runs;
    assert_eq!(runs[0].text, "start");
    assert_eq!(runs[1].text, "\u{1f30a}");
    assert_eq!(runs[1].cells, 2);
    assert!(runs[1].style.bold);
    assert_eq!(runs[1].style.fg, Some(TerminalColor::Index(2)));
    assert_eq!(runs[1].style.bg, Some(TerminalColor::Rgb([12, 34, 56])));
    assert_eq!(runs[2].text, "!");
    assert!(peer.input.try_recv().is_err());
    drop(peer.output);
    assert!(matches!(
        next(&mut second).await.event,
        TerminalOutput::Ended
    ));
    assert!(second.next_event().await.is_none());
    assert!(workspace.catalog().terminals.is_empty());
    assert!(matches!(
        workspace.listen(TerminalCursor {
            session_id: peer.id,
            after: 5
        }),
        Err(Error::Ended)
    ));
}

#[test]
fn only_display_queries_get_replies_at_the_position_where_they_were_asked() {
    let mut display = Display::new(SIZE);
    for part in [
        b"main\x1b[?1049h\x1b]8;;https://example.invalid\x1b".as_slice(),
        b"\\label\x1b]8;;\x07\x1b]5",
        b"2;c;AAAA\x07\x1b]2;title\x1b\\\x1b[8;90;100t\x1b[6n\x1b[?3h",
        b"\x1b[999999999b\x1b[2;4H\x1b[?6n\x1b[5n\x1b[c\x1b[>0c\x1b[18t",
        b"\x1b]52;c;?\x07\x1b]11;?\x1b\\\x1b]10;?x\x07",
        b"\x1b[?1;1002;1004;1006;2004h\x1b[?25l\x1b[?2026$p\x1b=",
    ] {
        display.process(part);
    }
    assert_eq!(
        display.replies(),
        b"\x1b[1;6R\x1b[?2;4R\x1b[0n\x1b[?1;2c\x1b[>0;1;0c\x1b[8;24;80t\x1b]11;rgb:1818/1818/1818\x1b\\\x1b[?2026;2$y"
    );
    let frame = display.capture(None);
    let alt = frame.after(0);
    assert!(alt.alternate && !alt.cursor.visible);
    assert_eq!(alt.rows[0].line.runs[0].text, "label");
    assert_eq!(alt.size, SIZE);
    assert!(alt.modes.focus && alt.modes.application_cursor && alt.modes.application_keypad);
    assert!(alt.modes.bracketed_paste);
    assert_eq!(alt.modes.mouse, TerminalMouse::ButtonMotion);
    assert_eq!(alt.modes.mouse_encoding, MouseEncoding::Sgr);
    display.process(b"\x1b[?1049l\x1b[?1004;1002l");
    let main = display.capture(Some(&frame)).after(frame.seq);
    assert!(main.full && !main.alternate && !main.modes.focus);
    assert_eq!(main.rows[0].line.runs[0].text, "main");
    assert!(display.replies().is_empty());
}

#[test]
fn control_strings_have_no_payload_limit_to_overflow_and_do_not_consume_utf8_text() {
    let mut screen = filter::Filter::default();
    let mut text = Vec::new();
    for chunk in [
        "\u{9d}0;title\u{9c}\u{dd}\u{1f30a}".as_bytes(),
        b"\x90pass-through\x1b\\\x9d52;c;",
        &[b'a'; 32_768],
        b"\x07\x1b_ignored\x1b\\\x1b[",
        &[b'1'; 512],
        b"b\x1b[38;2;255;255;0mOK",
    ] {
        for byte in chunk.chunks(1) {
            screen.push(byte, &mut text);
        }
    }
    assert_eq!(text, "\u{dd}\u{1f30a}\x1b[38;2;255;255;0mOK".as_bytes());
}

#[tokio::test]
async fn keystrokes_resizes_and_close_target_only_the_named_session() {
    let workspace = workspace();
    let mut a = start(&workspace, "one").await;
    let mut b = start(&workspace, "two").await;
    let mut listener = listen(&workspace, &a.id, 1);
    let input = || TerminalInput {
        session_id: a.id.clone(),
        input: "\u{3}\u{1b}[A\r".into(),
    };
    let (result, bytes) = tokio::join!(workspace.input(input()), accept(&mut a.input));
    result.unwrap();
    assert_eq!(bytes, b"\x03\x1b[A\r");
    assert!(b.input.try_recv().is_err());
    let resize = |cols| TerminalResize {
        session_id: a.id.clone(),
        size: TerminalSize { cols, rows: 42 },
    };
    for cols in [0, 513] {
        assert!(matches!(
            workspace.resize(resize(cols)).await,
            Err(Error::Size)
        ));
    }
    let size = resize(120).size;
    workspace.resize(resize(120)).await.unwrap();
    assert_eq!(a.sizes.try_recv().unwrap(), size);
    let resized = screen(next(&mut listener).await);
    assert!(resized.full);
    assert_eq!(resized.size, size);
    let sessions = workspace.catalog().terminals;
    assert_eq!((sessions[0].size, sessions[1].size), (size, SIZE));
    workspace
        .close(TerminalClose {
            session_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert!(a.output.is_closed());
    assert!(matches!(
        next(&mut listener).await.event,
        TerminalOutput::Ended
    ));
    assert!(matches!(workspace.input(input()).await, Err(Error::Ended)));
    assert!(matches!(
        workspace.resize(resize(80)).await,
        Err(Error::Ended)
    ));
    assert_eq!(workspace.catalog().terminals, vec![info("two")]);
    drop(workspace);
    timeout(Duration::from_secs(2), b.output.closed())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_blocked_writer_does_not_stop_output_or_hold_a_lease_open() {
    let workspace = workspace();
    let mut peer = start(&workspace, "one").await;
    let mut listener = listen(&workspace, &peer.id, 1);
    let write = workspace.input(TerminalInput {
        session_id: peer.id.clone(),
        input: "x".into(),
    });
    let close = async {
        let _pending = peer.input.recv().await.unwrap();
        peer.output.send(b"ready".to_vec()).await.unwrap();
        assert_eq!(
            screen(next(&mut listener).await).rows[0].line.runs[0].text,
            "ready"
        );
        workspace
            .close(TerminalClose {
                session_id: peer.id.clone(),
            })
            .await
            .unwrap();
    };
    let (result, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(biased; write, close)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::Ended)));
    assert!(peer.output.is_closed());
}

#[tokio::test(start_paused = true)]
async fn a_stalled_paste_reports_the_prefix_and_does_not_close_or_retry() {
    let workspace = workspace();
    let mut peer = start(&workspace, "paste").await;
    let send = |input| {
        workspace.input(TerminalInput {
            session_id: peer.id.clone(),
            input,
        })
    };
    let confirm_prefix = async {
        let attempt = peer.input.recv().await.unwrap();
        assert_eq!(attempt.bytes, "é".repeat(80).as_bytes());
        tokio::time::sleep(TERMINAL_INPUT_TIMEOUT + Duration::from_millis(1)).await;
        attempt.accepted.send(64).unwrap();
    };
    let (result, ()) = tokio::join!(send("é".repeat(80)), confirm_prefix);
    assert!(matches!(
        result,
        Err(Error::PartialInput {
            written: 64,
            total: 160
        })
    ));
    let (result, bytes) = tokio::join!(send("q".into()), accept(&mut peer.input));
    result.unwrap();
    assert_eq!(bytes, b"q");
    assert_eq!(workspace.catalog().terminals.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn no_reply_is_not_a_claim_that_zero_bytes_were_written() {
    let workspace = workspace();
    let mut peer = start(&workspace, "unconfirmed").await;
    let result = workspace
        .input(TerminalInput {
            session_id: peer.id.clone(),
            input: "x".into(),
        })
        .await;
    assert!(matches!(result, Err(Error::UnconfirmedInput)));
    assert_eq!(peer.input.try_recv().unwrap().bytes, b"x");
    assert!(peer.input.try_recv().is_err());
    assert_eq!(workspace.catalog().terminals.len(), 1);
}

#[tokio::test]
async fn a_project_only_goes_back_while_it_has_no_terminal() {
    let tmp = tempfile::tempdir().unwrap();
    let at = |name: &str| tmp.path().join(name);
    std::fs::create_dir(at("river")).unwrap();
    let kernel = LinuxKernel::new(at("data"), at("keys"), "127.0.0.1:0").unwrap();
    let kernel = kernel.with_project(at("river")).unwrap();
    let workspace = Workspace::new(Arc::new(kernel)).unwrap();
    let project_id = workspace.catalog().projects[0].project_id.clone();
    let session = |name: &str| TerminalSession {
        project_id: project_id.clone(),
        ..info(name)
    };
    let project = ProjectRef {
        project_id: project_id.clone(),
    };
    let saved = workspace.save_checkpoint(project).await.unwrap().id;
    let restore = || {
        workspace.restore(RestoreProject {
            project_id: project_id.clone(),
            to: saved.clone(),
            seen: saved.clone(),
            scope: RestoreScope::Files,
        })
    };

    let mut peers = Vec::new();
    for name in ["one", "two"] {
        peers.push(start_as(&workspace, session(name)).await);
    }
    while let Some(peer) = peers.pop() {
        let Err(Error::OpenTerminal { project, open }) = restore().await else {
            panic!("went back");
        };
        assert_eq!((&*project, open), ("river", peers.len() + 1));
        let session_id = peer.id;
        workspace.close(TerminalClose { session_id }).await.unwrap();
    }
    assert_eq!(restore().await.unwrap().files, 0);

    let _going_back = workspace.terminals.pause(&project_id).unwrap();
    let refused = workspace.terminals.place(&project_id, SIZE);
    assert!(matches!(refused, Err(Error::Busy)));
}

#[tokio::test]
async fn an_invalid_open_never_contacts_the_worker() {
    let workspace = workspace();
    let nowhere = TerminalSize { rows: 0, ..SIZE };
    let result = workspace.terminals.place(&ProjectId("a".into()), nowhere);
    assert!(matches!(result, Err(Error::Size)));
    let request = TerminalOpen {
        project_id: ProjectId("unknown".into()),
        size: SIZE,
        without_checkpoint: false,
    };
    assert!(matches!(workspace.open(request).await, Err(Error::Ended)));
    assert!(workspace.catalog().terminals.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_slow_second_terminal_opens_beside_the_first() {
    let workspace = workspace();
    let _first = start(&workspace, "one").await;
    let second = info("two");
    let (pty, _second) = transport(second.session_id.clone());
    let sessions = &workspace.terminals;
    let place = sessions.place(&second.project_id, second.size).unwrap();
    sessions
        .start(second, place, async {
            tokio::time::sleep(Duration::from_secs(9)).await;
            Ok(pty)
        })
        .await
        .unwrap();
    assert_eq!(sessions.catalog().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn opening_distinguishes_a_files_only_project_from_an_unresponsive_worker() {
    let sessions = Sessions::new();
    let place = || sessions.place(&ProjectId("a".into()), SIZE).unwrap();
    let failed =
        |kind: io::ErrorKind| sessions.start(info("one"), place(), async move { Err(kind.into()) });
    assert!(matches!(
        failed(io::ErrorKind::Unsupported).await,
        Err(Error::Terminal)
    ));
    assert!(matches!(
        failed(io::ErrorKind::ConnectionRefused).await,
        Err(Error::TerminalBlocked)
    ));
    let began = Instant::now();
    assert!(matches!(
        sessions
            .start(info("one"), place(), std::future::pending())
            .await,
        Err(Error::TerminalBlocked)
    ));
    assert_eq!(began.elapsed(), Duration::from_secs(10));
    assert!(sessions.catalog().is_empty());
}

#[test]
fn coalesce_rows_append_history_and_recover_from_a_gap_without_a_redraw() {
    let mut display = Display::new(TerminalSize { cols: 10, rows: 3 });
    display.process(b"one\r\ntwo\r\nthree\r\nfour");
    let first = display.capture(None);
    let all = first.after(0);
    assert_eq!(all.scrollback[0].runs[0].text, "one");
    display.process(b"\r\nfive");
    let second = display.capture(Some(&first));
    display.process(b"\x1b[2;1HFOUR");
    let third = display.capture(Some(&second));
    let one_row = third.after(second.seq);
    assert_eq!(one_row.rows.len(), 1);
    assert_eq!(one_row.rows[0].row, 1);
    assert!(one_row.scrollback.is_empty());
    let both = third.after(first.seq);
    assert!(!both.full);
    assert_eq!(both.scrollback.len(), 1);
    assert_eq!(both.scrollback[0].runs[0].text, "two");
    assert_eq!(both.rows[1].line.runs[0].text, "FOUR");

    for n in 1..=1000 {
        display.process(format!("\r\n{n}").as_bytes());
    }
    let burst = display.capture(Some(&third));
    for after in [0, first.seq, u64::MAX] {
        let snapshot = burst.after(after);
        assert!(snapshot.full);
        assert_eq!(snapshot.scrollback.len(), 512);
        assert_eq!(snapshot.scrollback.last().unwrap().runs[0].text, "997");
        assert_eq!(snapshot.rows[2].line.runs[0].text, "1000");
    }
    display.process(b"\r\nlast");
    let tail = display.capture(Some(&burst)).after(burst.seq);
    assert!(!tail.full);
    assert_eq!(tail.scrollback.len(), 1);
    assert_eq!(tail.scrollback[0].runs[0].text, "998");
    assert_eq!(tail.scrollback_len, 512);
}

#[tokio::test(start_paused = true)]
async fn a_busy_writer_waits_between_frames_but_typing_does_not() {
    let workspace = workspace();
    let busy = start(&workspace, "log").await;
    let mut other = start(&workspace, "other").await;
    let mut reader = listen(&workspace, &busy.id, 1);
    let mut slow = listen(&workspace, &busy.id, 0);
    busy.output.send(b"ready\r\n".to_vec()).await.unwrap();
    next(&mut reader).await;

    let flood = async move {
        let chunk = b"y\r\n".repeat(2048);
        for _ in 0..180 {
            busy.output.send(chunk.clone()).await.unwrap();
        }
        busy.output.send(b"done".to_vec()).await.unwrap();
        drop(busy.output);
    };
    tokio::pin!(flood);
    let half_frame = Duration::from_millis(16);
    assert!(timeout(half_frame, &mut flood).await.is_err());
    let key = workspace.input(TerminalInput {
        session_id: other.id,
        input: "x".into(),
    });
    let (result, bytes) = tokio::join!(key, accept(&mut other.input));
    result.unwrap();
    assert_eq!(bytes, b"x");
    assert!(timeout(half_frame, reader.next_event()).await.is_err());

    flood.await;
    while !matches!(next(&mut reader).await.event, TerminalOutput::Ended) {}
    let last = screen(next(&mut slow).await);
    assert!(last.full);
    assert_eq!(last.scrollback.len(), 512);
    assert_eq!(last.rows.last().unwrap().line.runs[0].text, "done");
}

#[test]
fn a_scrolling_log_preserves_the_reachable_lines_and_the_next_vt_command() {
    let mut display = Display::new(TerminalSize { cols: 10, rows: 3 });
    display.process(b"\x1b[32m");
    display.process(&b"before\r\n".repeat(600));
    for n in 1..=1000 {
        display.process(format!("{n}\r\n").as_bytes());
    }
    display.process(b"here\x1b[6n");
    assert_eq!(display.replies(), b"\x1b[3;5R");
    let frame = display.capture(None).after(0);
    assert_eq!(frame.scrollback.len(), 512);
    for (line, n) in frame.scrollback.iter().zip(487..=998) {
        assert_eq!(line.runs[0].text, n.to_string());
        assert_eq!(line.runs[0].style.fg, Some(TerminalColor::Index(2)));
    }
    assert_eq!(frame.rows[0].line.runs[0].text, "999");
    assert_eq!(frame.rows[1].line.runs[0].text, "1000");
    assert_eq!(frame.rows[2].line.runs[0].text, "here");

    display.process(b"\r\n");
    display.process(b"Z\r\n");
    display.process(&b"\r\n".repeat(600));
    display.process(b"\x1b[3b");
    let after = display.capture(None).after(0);
    assert_eq!(after.rows[2].line.runs[0].text, "ZZZ");
}

#[tokio::test(start_paused = true)]
async fn synchronized_drawing_never_hides_the_screen_indefinitely() {
    let workspace = workspace();
    let peer = start(&workspace, "sync").await;
    let mut listener = listen(&workspace, &peer.id, 1);
    peer.output
        .send(b"\x1b[?2026hworking".to_vec())
        .await
        .unwrap();
    assert!(
        timeout(Duration::from_millis(60), listener.next_event())
            .await
            .is_err()
    );
    let held = screen(next(&mut listener).await);
    assert!(held.modes.synchronized_output);
    assert_eq!(held.rows[0].line.runs[0].text, "working");
    peer.output.send(b"!\x1b[?2026l".to_vec()).await.unwrap();
    let painted = screen(next(&mut listener).await);
    assert!(!painted.modes.synchronized_output);
    assert_eq!(painted.rows[0].line.runs[0].text, "working!");
}
