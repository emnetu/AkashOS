use akash_kernel::MemoryKernel;
use akash_proto::ProjectId;
use tokio::sync::Mutex as AsyncMutex;

use super::*;

const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

// A byte transport for testing the service on non-Linux hosts, not a shell.
struct Transport {
    output: AsyncMutex<mpsc::Receiver<Vec<u8>>>,
    input: mpsc::Sender<Vec<u8>>,
    sizes: mpsc::Sender<TerminalSize>,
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
        let bytes = &bytes[..bytes.len().min(64)];
        self.input
            .send(bytes.to_vec())
            .await
            .map_err(io::Error::other)?;
        Ok(bytes.len())
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.sizes
            .try_send(TerminalSize { cols, rows })
            .map_err(io::Error::other)
    }
}

struct Peer {
    id: SessionId,
    output: mpsc::Sender<Vec<u8>>,
    input: mpsc::Receiver<Vec<u8>>,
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
    let (output, chunks) = mpsc::channel(1);
    let (writes, input) = mpsc::channel(1);
    let (resize, sizes) = mpsc::channel(1);
    let transport = Transport {
        output: AsyncMutex::new(chunks),
        input: writes,
        sizes: resize,
    };
    let session = workspace
        .terminals
        .start(info(name), async {
            Ok(Box::new(transport) as Box<dyn Terminal>)
        })
        .await
        .unwrap();
    Peer {
        id: session.session_id,
        output,
        input,
        sizes,
    }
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

#[tokio::test]
async fn page_reconnect_keeps_split_utf8_and_escape_sequences_byte_exact() {
    let workspace = workspace();
    let peer = start(&workspace, "first").await;
    let mut first = listen(&workspace, &peer.id, 0);
    let initial = next(&mut first).await;
    assert!(matches!(
        initial.event,
        TerminalOutput::Resized { size: SIZE }
    ));
    drop(first);

    // More frames than the transport can hold: the PTY really must be
    // drained while no page is attached.
    timeout(Duration::from_secs(2), async {
        for part in [
            b"start\x1b[3".as_slice(),
            b"2m\xf0\x9f",
            b"\x8c\x8a\x1b[0m",
            b"\xff",
        ] {
            peer.output.send(part.to_vec()).await.unwrap();
        }
    })
    .await
    .unwrap();
    let mut second = listen(&workspace, &peer.id, initial.seq);
    let mut bytes = Vec::new();
    for seq in 2..=5 {
        let event = next(&mut second).await;
        assert_eq!(event.seq, seq);
        let line = serde_json::to_vec(&event).unwrap();
        let event = serde_json::from_slice::<TerminalEvent>(&line).unwrap();
        let TerminalOutput::Output { bytes_b64 } = event.event else {
            panic!()
        };
        bytes.extend(STANDARD.decode(bytes_b64).unwrap());
    }
    assert_eq!(bytes, b"start\x1b[32m\xf0\x9f\x8c\x8a\x1b[0m\xff");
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

#[tokio::test]
async fn a_replay_carries_screen_updates_but_no_links_clipboard_titles_or_queries() {
    let workspace = workspace();
    let peer = start(&workspace, "screen").await;
    for part in [
        b"\x1b[?1049h\x1b]8;;https://example.invalid\x1b".as_slice(),
        b"\\label\x1b]8;;\x07\x1b]5",
        b"2;c;AAAA\x07\x1b]2;title\x1b\\\x1b[8;90;100t\x1b[6n\x1b[?3h",
        b"\x1b[999999999b\x1b[2;4H\x1b[?1049l",
    ] {
        peer.output.send(part.to_vec()).await.unwrap();
    }
    let mut replay = listen(&workspace, &peer.id, 1);
    drop(peer.output);
    let mut bytes = Vec::new();
    while let TerminalOutput::Output { bytes_b64 } = next(&mut replay).await.event {
        bytes.extend(STANDARD.decode(bytes_b64).unwrap());
    }
    assert_eq!(bytes, b"\x1b[?1049hlabel\x1b[2;4H\x1b[?1049l");
}

#[test]
fn control_strings_have_no_payload_limit_to_overflow_and_do_not_consume_utf8_text() {
    let mut screen = screen::Filter::default();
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
    workspace.input(input()).await.unwrap();
    assert_eq!(a.input.try_recv().unwrap(), b"\x03\x1b[A\r");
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
    assert!(
        matches!(next(&mut listener).await.event, TerminalOutput::Resized { size: s } if s == size)
    );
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
    let peer = start(&workspace, "one").await;
    let mut listener = listen(&workspace, &peer.id, 1);
    let send = || {
        workspace.input(TerminalInput {
            session_id: peer.id.clone(),
            input: "x".into(),
        })
    };
    send().await.unwrap();
    let write = send();
    let close = async {
        peer.output.send(b"ready".to_vec()).await.unwrap();
        assert!(matches!(
            next(&mut listener).await.event,
            TerminalOutput::Output { .. }
        ));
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
    let result = send("é".repeat(80)).await;
    assert!(matches!(
        result,
        Err(Error::PartialInput {
            written: 64,
            total: 160
        })
    ));
    assert_eq!(peer.input.recv().await.unwrap(), "é".repeat(32).as_bytes());
    send("q".into()).await.unwrap();
    assert_eq!(peer.input.recv().await.unwrap(), b"q");
    assert_eq!(workspace.catalog().terminals.len(), 1);
}

#[tokio::test]
async fn an_invalid_open_never_contacts_the_worker() {
    let workspace = workspace();
    let mut session = info("one");
    session.size.rows = 0;
    let result = workspace
        .terminals
        .start(session, async { panic!("created a PTY") })
        .await;
    assert!(matches!(result, Err(Error::Size)));
    let request = TerminalOpen {
        project_id: ProjectId("unknown".into()),
        size: SIZE,
    };
    assert!(matches!(workspace.open(request).await, Err(Error::Ended)));
    assert!(workspace.catalog().terminals.is_empty());
}

#[test]
fn replay_signals_a_gap_before_restarting_at_retained_bytes() {
    let mut tail = Tail::new(info("one"));
    for _ in 0..40 {
        tail.push(TerminalOutput::Output {
            bytes_b64: "a".repeat(8192),
        });
    }
    for cursor in [0, u64::MAX] {
        let gap = tail.next(cursor).unwrap();
        assert!(matches!(gap.event, TerminalOutput::Gap));
        assert_eq!(gap.seq, 9);
        assert_eq!(tail.next(gap.seq).unwrap().seq, 10);
    }
    assert!(tail.next(41).is_none());
}
