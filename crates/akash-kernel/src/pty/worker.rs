//! Worker side of a single terminal lease. Only the two pipe write ends
//! cross the socket. The master and slave never leave this container.

use std::{
    io::{self, ErrorKind, IoSliceMut},
    mem::MaybeUninit,
    os::fd::OwnedFd,
};

use nix::pty::openpty;
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::{Errno, FdFlags, fcntl_setfd},
    net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg},
    termios::{Winsize, tcsetwinsize},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, Interest, unix::AsyncFd},
    net::{UnixStream, unix::pipe},
    time::timeout,
};

use super::{FAILED, MAX_INPUT, VERSION};
use crate::TERMINAL_INPUT_TIMEOUT;

pub struct WorkerPty {
    socket: UnixStream,
    output: pipe::Sender,
    reports: pipe::Sender,
    master: AsyncFd<OwnedFd>,
}

impl WorkerPty {
    /// No shell until the lease, project identity and size all agree.
    pub async fn open(
        mut socket: UnixStream,
        device: u64,
        inode: u64,
    ) -> io::Result<(Self, OwnedFd)> {
        let [output, reports] = socket
            .async_io(Interest::READABLE, || receive_pipes(&socket))
            .await?;
        let output = pipe::Sender::from_owned_fd(output)?;
        let reports = pipe::Sender::from_owned_fd(reports)?;
        if socket.read_u64().await? != device || socket.read_u64().await? != inode {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let size = dimensions(&mut socket).await?;
        let pair = openpty(None, None)?;
        tcsetwinsize(&pair.master, size)?;
        fcntl_setfd(&pair.master, FdFlags::CLOEXEC)?;
        fcntl_setfd(&pair.slave, FdFlags::CLOEXEC)?;
        fcntl_setfl(&pair.master, fcntl_getfl(&pair.master)? | OFlags::NONBLOCK)?;
        // SAFETY: the supervisor owns the master and never replaces it.
        let master = unsafe { AsyncFd::register(pair.master) }?;
        Ok((
            Self {
                socket,
                output,
                reports,
                master,
            },
            pair.slave,
        ))
    }

    /// Called after the shell has acquired the slave as its controlling TTY.
    pub async fn relay(self) -> io::Result<()> {
        self.relay_with_first_command(|| {}).await
    }

    /// Notify the supervisor before the first command other than a resize.
    pub async fn relay_with_first_command(mut self, active: impl FnOnce()) -> io::Result<()> {
        self.socket.write_u8(VERSION).await?;
        let relay = async {
            tokio::select! {
                result = output(&self.master, self.output) => result,
                result = commands(&self.master, self.socket, active) => result,
            }
        };
        tokio::pin!(relay);
        let result = tokio::select! {
            result = &mut relay => result,
            // Lost readings never cancel an in-flight command or end the shell.
            result = crate::machine::report_session(self.reports) => {
                if let Err(error) = result && error.kind() != ErrorKind::BrokenPipe {
                    eprintln!("Workspace usage readings stopped: {}", error.kind());
                }
                relay.await
            }
        };
        match result {
            Err(e) if matches!(e.kind(), ErrorKind::BrokenPipe | ErrorKind::ConnectionReset) => {
                Ok(())
            }
            other => other,
        }
    }
}

pub(super) fn receive_pipes(socket: &UnixStream) -> io::Result<[OwnedFd; 2]> {
    let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = RecvAncillaryBuffer::new(&mut storage);
    let mut byte = [0];
    let message = recvmsg(
        socket,
        &mut [IoSliceMut::new(&mut byte)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    if message.bytes == 1
        && !message
            .flags
            .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
        && byte == [VERSION]
        && let Some(RecvAncillaryMessage::ScmRights(mut fds)) = control.drain().next()
        && let Some(output) = fds.next()
        && let Some(reports) = fds.next()
        && fds.next().is_none()
    {
        return Ok([output, reports]);
    }
    Err(ErrorKind::InvalidData.into())
}

async fn dimensions(socket: &mut UnixStream) -> io::Result<Winsize> {
    let cols = socket.read_u16().await?;
    let rows = socket.read_u16().await?;
    if !(1..=512).contains(&cols) || !(1..=512).contains(&rows) {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(Winsize {
        ws_col: cols,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    })
}

async fn output(master: &AsyncFd<OwnedFd>, mut pipe: pipe::Sender) -> io::Result<()> {
    let mut bytes = [0; MAX_INPUT];
    loop {
        let n = master
            .async_io(Interest::READABLE, |fd| {
                match rustix::io::read(fd, &mut bytes[..]) {
                    // Linux reports EIO when the last slave side closes.
                    Err(Errno::IO) => Ok(0),
                    result => Ok(result?),
                }
            })
            .await?;
        if n == 0 {
            return Ok(());
        }
        pipe.write_all(&bytes[..n]).await?;
    }
}

// Time out the PTY write, never its acknowledgment. A successful syscall
// advances `written` before the next await, even at the deadline.
async fn input(master: &AsyncFd<OwnedFd>, bytes: &[u8]) -> u16 {
    let mut written = 0;
    let write = async {
        while written < bytes.len() {
            match master
                .async_io(Interest::WRITABLE, |fd| {
                    match rustix::io::write(fd, &bytes[written..])? {
                        // WSL1 also returns zero when the input queue is full.
                        0 => Err(ErrorKind::WouldBlock.into()),
                        n => Ok(n),
                    }
                })
                .await
            {
                Ok(n) => written += n,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        io::Result::Ok(())
    };
    if let Ok(Err(error)) = timeout(TERMINAL_INPUT_TIMEOUT, write).await {
        eprintln!("Workspace terminal input interrupted: {}", error.kind());
    }
    written as u16
}

// A zero length carries a resize; any other length is one input request.
async fn commands(
    master: &AsyncFd<OwnedFd>,
    mut socket: UnixStream,
    active: impl FnOnce(),
) -> io::Result<()> {
    let mut first = Some(active);
    let mut bytes = [0; MAX_INPUT];
    loop {
        let len = match socket.read_u16().await {
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(()),
            result => usize::from(result?),
        };
        if len != 0
            && let Some(active) = first.take()
        {
            active();
        }
        let reply = match len {
            0 => {
                let size = dimensions(&mut socket).await?;
                match tcsetwinsize(master.get_ref(), size) {
                    Ok(()) => 0,
                    Err(_) => FAILED,
                }
            }
            1..=MAX_INPUT => {
                socket.read_exact(&mut bytes[..len]).await?;
                input(master, &bytes[..len]).await
            }
            _ => return Err(ErrorKind::InvalidData.into()),
        };
        socket.write_u16(reply).await?;
    }
}
