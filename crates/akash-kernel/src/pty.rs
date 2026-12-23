//! The PTY stays inside the worker. The service owns its lease socket and the
//! read ends of separate output and usage pipes. The worker cannot clear
//! O_NONBLOCK on any service read.

pub(crate) mod identity;
#[cfg(any(test, feature = "pty-worker"))]
pub(crate) mod worker;

use std::{
    io::{self, ErrorKind, IoSlice},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::{FileTypeExt, MetadataExt},
    },
    path::{Path, PathBuf},
};

use rustix::{
    fs::{Mode, OFlags, open},
    net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, Interest},
    net::{UnixStream, unix::pipe},
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use crate::{KernelError, Terminal};
use identity::WorkspaceIds;

const VERSION: u8 = 3;
const MAX_INPUT: usize = 8192;
const FAILED: u16 = u16::MAX;

pub(super) struct Bridge {
    pub(super) path: PathBuf,
    ids: WorkspaceIds,
}

pub(super) fn check_bridge(path: &Path, project: &Path) -> crate::Result<Bridge> {
    use nix::sys::statvfs::{FsFlags, statvfs};

    let ids = WorkspaceIds::from_env()?;
    ids.check(ids.service, project)?;
    let meta = path.symlink_metadata()?;
    if !path.is_absolute()
        || !meta.is_dir()
        || meta.uid() != ids.worker
        || meta.gid() != ids.group
        || meta.mode() & 0o777 != 0o750
        || !statvfs(path)
            .map_err(io::Error::from)?
            .flags()
            .contains(FsFlags::ST_RDONLY)
    {
        return Err(KernelError::UnsafeProject);
    }
    Ok(Bridge {
        path: path.canonicalize()?,
        ids,
    })
}

struct Pty {
    output: pipe::Receiver,
    reports: Option<pipe::Receiver>,
    usage: Option<crate::Workload>,
    requests: mpsc::Sender<Request>,
    lease: JoinHandle<()>,
}

struct Request {
    frame: Vec<u8>,
    reply: oneshot::Sender<io::Result<u16>>,
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.lease.abort();
    }
}

async fn endpoint(dir: &Path) -> io::Result<UnixStream> {
    // The other side can replace the socket entry. Pin that exact inode;
    // never resolve a worker-supplied link in the service's namespace.
    let entry = std::fs::File::from(open(
        dir.join("pty.sock"),
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    if !entry.metadata()?.file_type().is_socket() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    UnixStream::connect(format!("/proc/self/fd/{}", entry.as_raw_fd())).await
}

pub(super) async fn connect(
    bridge: &Bridge,
    device: u64,
    inode: u64,
    cols: u16,
    rows: u16,
) -> io::Result<Box<dyn Terminal>> {
    let socket = endpoint(&bridge.path).await?;
    if !bridge.ids.peer(socket.peer_cred()?, bridge.ids.worker) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(Box::new(attach(socket, device, inode, cols, rows).await?))
}

async fn attach(
    mut socket: UnixStream,
    device: u64,
    inode: u64,
    cols: u16,
    rows: u16,
) -> io::Result<Pty> {
    let (sender, output) = pipe::pipe()?;
    let (meter, reports) = pipe::pipe()?;
    socket
        .async_io(Interest::WRITABLE, || {
            let fds = [sender.as_fd(), meter.as_fd()];
            let mut storage = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
            let mut control = SendAncillaryBuffer::new(&mut storage);
            if !control.push(SendAncillaryMessage::ScmRights(&fds)) {
                return Err(ErrorKind::InvalidData.into());
            }
            let sent = sendmsg(
                &socket,
                &[IoSlice::new(&[VERSION])],
                &mut control,
                SendFlags::NOSIGNAL,
            )?;
            if sent != 1 {
                return Err(ErrorKind::WriteZero.into());
            }
            Ok(())
        })
        .await?;
    drop((sender, meter));
    socket.write_u64(device).await?;
    socket.write_u64(inode).await?;
    socket.write_u16(cols).await?;
    socket.write_u16(rows).await?;
    if socket.read_u8().await? != VERSION {
        return Err(ErrorKind::InvalidData.into());
    }
    let (requests, incoming) = mpsc::channel(1);
    Ok(Pty {
        output,
        reports: Some(reports),
        usage: None,
        requests,
        lease: tokio::spawn(control(socket, incoming)),
    })
}

// A caller's deadline can elapse halfway through an acknowledgment. Finish
// the exchange here so the next key never consumes the preceding reply.
async fn control(mut socket: UnixStream, mut incoming: mpsc::Receiver<Request>) {
    while let Some(Request { frame, reply }) = incoming.recv().await {
        if reply.is_closed() {
            continue;
        }
        let result = async {
            socket.write_all(&frame).await?;
            socket.read_u16().await
        }
        .await;
        let disconnected = result.is_err();
        let _ = reply.send(result);
        if disconnected {
            return;
        }
    }
}

impl Pty {
    async fn request(&self, frame: Vec<u8>) -> io::Result<u16> {
        let (reply, result) = oneshot::channel();
        self.requests
            .send(Request { frame, reply })
            .await
            .map_err(|_| ErrorKind::BrokenPipe)?;
        match result.await.map_err(|_| ErrorKind::BrokenPipe)?? {
            FAILED => Err(io::Error::other(
                "The workspace refused a terminal request.",
            )),
            value => Ok(value),
        }
    }
}

#[async_trait::async_trait]
impl Terminal for Pty {
    fn report_usage(&mut self, jobs: &crate::Workloads, owner: akash_proto::MachineOwner) -> bool {
        let Some(reports) = self.reports.take() else {
            return false;
        };
        self.usage = jobs.track_workspace(owner, reports);
        self.usage.is_some()
    }

    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            self.output.readable().await?;
            match self.output.try_read(buffer) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => continue,
                result => return result,
            }
        }
    }

    async fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        if !(1..=MAX_INPUT).contains(&bytes.len()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut frame = Vec::with_capacity(2 + bytes.len());
        frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        frame.extend_from_slice(bytes);
        let written = usize::from(self.request(frame).await?);
        if written > bytes.len() {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(written)
    }

    async fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let mut frame = vec![0, 0];
        frame.extend_from_slice(&cols.to_be_bytes());
        frame.extend_from_slice(&rows.to_be_bytes());
        match self.request(frame).await? {
            0 => Ok(()),
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }
}

#[cfg(test)]
mod tests;
