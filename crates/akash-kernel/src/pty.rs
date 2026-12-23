//! Only the isolated worker can start a process. The service gets a Linux
//! PTY master over a private Unix socket, never a path to a shell or runtime.

use std::{
    io::{self, ErrorKind, IoSliceMut},
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};

use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg},
    termios::{Winsize, tcsetwinsize},
};
use tokio::{
    io::{AsyncWriteExt, Interest, unix::AsyncFd},
    net::UnixStream,
};

use crate::{KernelError, Terminal};

#[cfg(any(test, feature = "pty-worker"))]
pub fn open_pty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    use nix::pty::{Winsize, openpty};
    use rustix::io::{FdFlags, fcntl_setfd};

    let size = Winsize {
        ws_col: cols,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // The session supervisor is single-threaded. Only its standard streams
    // may reach the shell, not the master or a second copy of the slave.
    let pair = openpty(&size, None)?;
    fcntl_setfd(&pair.master, FdFlags::CLOEXEC)?;
    fcntl_setfd(&pair.slave, FdFlags::CLOEXEC)?;
    Ok((pair.master, pair.slave))
}

pub(super) fn check_bridge(path: &Path) -> crate::Result<PathBuf> {
    let meta = path.symlink_metadata()?;
    if !path.is_absolute()
        || !meta.is_dir()
        || meta.uid() != 0
        || meta.gid() != 65532
        || meta.mode() & 0o777 != 0o750
    {
        return Err(KernelError::UnsafeProject);
    }
    Ok(path.canonicalize()?)
}

struct Pty {
    master: AsyncFd<OwnedFd>,
    _lease: UnixStream,
}

pub(super) async fn connect(
    dir: &Path,
    device: u64,
    inode: u64,
    cols: u16,
    rows: u16,
) -> io::Result<Box<dyn Terminal>> {
    let mut socket = UnixStream::connect(dir.join("pty.sock")).await?;
    if socket.peer_cred()?.uid() != 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    // A bridge wired to another grant must not start a shell in that project.
    socket.write_u64(device).await?;
    socket.write_u64(inode).await?;
    socket.write_u16(cols).await?;
    socket.write_u16(rows).await?;
    attach(socket).await
}

async fn attach(socket: UnixStream) -> io::Result<Box<dyn Terminal>> {
    let fd = socket
        .async_io(Interest::READABLE, || receive(&socket))
        .await?;
    // Refuse anything but a PTY master, even from the trusted worker.
    rustix::pty::ptsname(&fd, Vec::new())?;
    fcntl_setfl(&fd, fcntl_getfl(&fd)? | OFlags::NONBLOCK)?;
    Ok(Box::new(Pty {
        // SAFETY: OwnedFd stays open and is never replaced while registered.
        master: unsafe { AsyncFd::register(fd) }?,
        _lease: socket,
    }))
}

fn receive(socket: &UnixStream) -> io::Result<OwnedFd> {
    let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut storage);
    let mut byte = [0];
    let message = recvmsg(
        socket,
        &mut [IoSliceMut::new(&mut byte)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    if message.bytes == 1
        && byte == [1]
        && let Some(RecvAncillaryMessage::ScmRights(mut fds)) = control.drain().next()
        && let Some(master) = fds.next()
        && fds.next().is_none()
    {
        return Ok(master);
    }
    Err(ErrorKind::InvalidData.into())
}

#[async_trait::async_trait]
impl Terminal for Pty {
    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        self.master
            .async_io(Interest::READABLE, |fd| {
                match rustix::io::read(fd, &mut *buffer) {
                    // Linux reports EIO when the last slave side closes.
                    Err(rustix::io::Errno::IO) => Ok(0),
                    result => Ok(result?),
                }
            })
            .await
    }

    async fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let n = self
                .master
                .async_io(Interest::WRITABLE, |fd| Ok(rustix::io::write(fd, bytes)?))
                .await?;
            if n == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            bytes = &bytes[n..];
        }
        Ok(())
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        Ok(tcsetwinsize(
            self.master.get_ref(),
            Winsize {
                ws_col: cols,
                ws_row: rows,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?)
    }
}

#[cfg(test)]
mod tests {
    use std::{io::IoSlice, os::fd::AsFd, time::Duration};

    use rustix::{
        net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg},
        termios::{OptionalActions, tcgetattr, tcgetwinsize, tcsetattr},
    };
    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn transfer_a_real_pty_resize_and_round_trip_raw_bytes() {
        let (service, worker) = UnixStream::pair().unwrap();
        let (master, slave) = open_pty(80, 24).unwrap();
        let size = tcgetwinsize(&slave).unwrap();
        assert_eq!((size.ws_col, size.ws_row), (80, 24));
        let mut mode = tcgetattr(&slave).unwrap();
        mode.make_raw();
        tcsetattr(&slave, OptionalActions::Now, &mode).unwrap();
        {
            let fds = [master.as_fd()];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut ancillary = SendAncillaryBuffer::new(&mut space);
            assert!(ancillary.push(SendAncillaryMessage::ScmRights(&fds)));
            sendmsg(
                &worker,
                &[IoSlice::new(&[1])],
                &mut ancillary,
                SendFlags::NOSIGNAL,
            )
            .unwrap();
        }
        drop(master);
        timeout(Duration::from_secs(3), async {
            let pty = attach(service).await.unwrap();
            pty.resize(132, 45).unwrap();
            let size = tcgetwinsize(&slave).unwrap();
            assert_eq!((size.ws_col, size.ws_row), (132, 45));
            let mut bytes = [0; 128];
            pty.write(b"\x1b[A").await.unwrap();
            let n = rustix::io::read(&slave, &mut bytes[..]).unwrap();
            assert_eq!(&bytes[..n], b"\x1b[A");
            rustix::io::write(&slave, b"\x1b[32m\xf0\x9f").unwrap();
            let n = pty.read(&mut bytes).await.unwrap();
            assert_eq!(&bytes[..n], b"\x1b[32m\xf0\x9f");
            drop(slave);
            assert_eq!(pty.read(&mut bytes).await.unwrap(), 0);
            drop(pty);
            worker.readable().await.unwrap();
            assert_eq!(worker.try_read(&mut bytes).unwrap(), 0);
        })
        .await
        .unwrap();
    }
}
