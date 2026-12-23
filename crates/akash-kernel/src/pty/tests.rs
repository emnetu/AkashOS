use std::{
    fs::File,
    io::Read,
    os::fd::OwnedFd,
    time::{Duration, Instant},
};

use rustix::{
    fs::{fcntl_getfl, fcntl_setfl},
    termios::{OptionalActions, tcgetattr, tcgetwinsize, tcsetattr},
};
use tokio::time::timeout;

use super::*;
use crate::TERMINAL_INPUT_TIMEOUT;
use worker::WorkerPty;

#[tokio::test]
async fn the_bridge_accepts_a_socket_not_a_link_to_one() {
    let bridge = tempfile::tempdir().unwrap();
    let socket = bridge.path().join("pty.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    endpoint(bridge.path()).await.unwrap();
    let other = bridge.path().join("other");
    std::fs::rename(&socket, &other).unwrap();
    std::os::unix::fs::symlink(other, socket).unwrap();
    assert_eq!(
        endpoint(bridge.path()).await.unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
}

async fn pair() -> (Pty, OwnedFd, JoinHandle<io::Result<()>>) {
    let (service, worker) = UnixStream::pair().unwrap();
    let (pty, (slave, relay)) = tokio::join!(attach(service, 1, 2, 80, 24), async {
        let (terminal, slave) = WorkerPty::open(worker, 1, 2).await.unwrap();
        let mut mode = tcgetattr(&slave).unwrap();
        mode.make_raw();
        tcsetattr(&slave, OptionalActions::Now, &mode).unwrap();
        (slave, tokio::spawn(terminal.relay()))
    });
    (pty.unwrap(), slave, relay)
}

#[tokio::test]
async fn resize_and_round_trip_raw_bytes_through_a_worker_owned_pty() {
    timeout(Duration::from_secs(3), async {
        let (pty, slave, relay) = pair().await;
        let size = tcgetwinsize(&slave).unwrap();
        assert_eq!((size.ws_col, size.ws_row), (80, 24));
        pty.resize(132, 45).await.unwrap();
        let size = tcgetwinsize(&slave).unwrap();
        assert_eq!((size.ws_col, size.ws_row), (132, 45));
        let mut bytes = [0; 128];
        assert_eq!(pty.write(b"\x1b[A").await.unwrap(), 3);
        let n = rustix::io::read(&slave, &mut bytes[..]).unwrap();
        assert_eq!(&bytes[..n], b"\x1b[A");
        rustix::io::write(&slave, b"\x1b[32m\xf0\x9f").unwrap();
        let n = pty.read(&mut bytes).await.unwrap();
        assert_eq!(&bytes[..n], b"\x1b[32m\xf0\x9f");
        drop(slave);
        assert_eq!(pty.read(&mut bytes).await.unwrap(), 0);
        relay.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_blocked_paste_leaves_only_acknowledged_bytes_and_the_lease_is_still_usable() {
    timeout(Duration::from_secs(8), async {
        let (mut pty, slave, relay) = pair().await;
        // Cut off reporting during this paste. Its next write must not
        // interrupt the worker's output or the pending acknowledgement.
        let mut reports = pty.reports.take().unwrap();
        assert!(reports.read(&mut [0; 64]).await.unwrap() > 0);
        drop(reports);
        let mut written = 0;
        let start = Instant::now();
        loop {
            let accepted = pty.write(&[b'x'; MAX_INPUT]).await.unwrap();
            written += accepted;
            if accepted < MAX_INPUT {
                break;
            }
            assert!(written < 2 << 20);
        }
        assert!(start.elapsed() >= TERMINAL_INPUT_TIMEOUT);
        assert!(written > 0);
        rustix::io::write(&slave, b"output").unwrap();
        let mut bytes = [0; MAX_INPUT];
        let n = pty.read(&mut bytes).await.unwrap();
        assert_eq!(&bytes[..n], b"output");
        let drain = tokio::task::spawn_blocking(move || {
            let mut delivered = vec![0; written + 1];
            File::from(slave).read_exact(&mut delivered).unwrap();
            assert!(delivered[..written].iter().all(|&byte| byte == b'x'));
            assert_eq!(delivered[written], b'q');
        });
        assert_eq!(pty.write(b"q").await.unwrap(), 1);
        drain.await.unwrap();
        drop(pty);
        relay.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

async fn endpoints() -> (Pty, UnixStream, [OwnedFd; 2]) {
    let (service, mut worker) = UnixStream::pair().unwrap();
    let (pty, pipes) = tokio::join!(attach(service, 1, 2, 80, 24), async {
        let pipes = worker
            .async_io(Interest::READABLE, || worker::receive_pipes(&worker))
            .await
            .unwrap();
        worker.read_exact(&mut [0; 20]).await.unwrap();
        worker.write_u8(VERSION).await.unwrap();
        pipes
    });
    (pty.unwrap(), worker, pipes)
}

#[tokio::test]
async fn changing_the_workers_flags_cannot_make_service_reads_blocking() {
    let (pty, _worker, [output, usage]) = endpoints().await;
    for (writer, reader) in [
        (&output, &pty.output),
        (&usage, pty.reports.as_ref().unwrap()),
    ] {
        fcntl_setfl(writer, OFlags::empty()).unwrap();
        assert!(!fcntl_getfl(writer).unwrap().contains(OFlags::NONBLOCK));
        assert!(fcntl_getfl(reader).unwrap().contains(OFlags::NONBLOCK));
    }
    rustix::io::write(&usage, b"report").unwrap();
    rustix::io::write(&output, b"a").unwrap();
    let mut byte = [0];
    assert_eq!(pty.read(&mut byte).await.unwrap(), 1);
    assert_eq!(byte, *b"a");
    assert!(
        timeout(Duration::from_millis(30), pty.read(&mut [0; 1]))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_late_reply_never_acknowledges_the_next_key() {
    timeout(Duration::from_secs(3), async {
        let (pty, mut worker, _pipes) = endpoints().await;
        tokio::select! {
            _ = pty.write(b"abc") => panic!("no reply yet"),
            _ = async {
                assert_eq!(worker.read_u16().await.unwrap(), 3);
                worker.read_exact(&mut [0; 3]).await.unwrap();
                worker.write_u8(0).await.unwrap();
            } => {}
        }
        let (result, ()) = tokio::join!(pty.write(b"q"), async {
            worker.write_u8(3).await.unwrap();
            assert_eq!(worker.read_u16().await.unwrap(), 1);
            assert_eq!(worker.read_u8().await.unwrap(), b'q');
            worker.write_u16(1).await.unwrap();
        });
        assert_eq!(result.unwrap(), 1);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_lease_for_another_folder_never_gets_a_terminal() {
    let (service, worker) = UnixStream::pair().unwrap();
    let (pty, result) = tokio::join!(attach(service, 1, 2, 80, 24), WorkerPty::open(worker, 1, 3));
    assert!(pty.is_err());
    assert!(matches!(result, Err(e) if e.kind() == ErrorKind::PermissionDenied));
}
