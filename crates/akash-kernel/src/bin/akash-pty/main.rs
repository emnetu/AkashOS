//! Only in the optional Linux workspace image. No command argument.

#[cfg(target_os = "linux")]
mod sandbox;

#[cfg(not(target_os = "linux"))]
fn main() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        None => {
            sandbox::check(false)?;
            worker::serve()
        }
        Some(arg) if arg == "--session" && args.next().is_none() => {
            sandbox::check(true)?;
            worker::supervise()
        }
        _ => Err(std::io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(target_os = "linux")]
mod worker {
    use std::{
        fs::{self, File},
        io::{self, ErrorKind, IoSlice, Read},
        mem::MaybeUninit,
        os::{
            fd::{AsFd, OwnedFd},
            unix::{
                fs::{FileTypeExt, MetadataExt, PermissionsExt},
                net::UnixStream,
                process::CommandExt,
            },
        },
        process::Command,
        sync::Arc,
        time::Duration,
    };

    use akash_kernel::{SERVICE_UID, WORKER_UID};
    use nix::{
        sys::{
            prctl,
            signal::{Signal, kill},
            stat::{Mode, umask},
            wait::{WaitPidFlag, WaitStatus, waitpid},
        },
        unistd::Pid,
    };
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use tokio::{
        net::UnixListener,
        signal::unix::{SignalKind, signal},
        sync::Semaphore,
    };

    use super::sandbox::{HOME, PROJECT};

    const SOCKET: &str = "/bridge/pty.sock";

    #[tokio::main(flavor = "current_thread")]
    pub async fn serve() -> io::Result<()> {
        let bridge = File::open("/bridge")?;
        bridge.try_lock().map_err(io::Error::from)?;
        match fs::symlink_metadata(SOCKET) {
            Ok(m) if m.file_type().is_socket() && m.uid() == WORKER_UID => fs::remove_file(SOCKET)?,
            Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(SOCKET)?;
        fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660))?;
        let slots = Arc::new(Semaphore::new(8));
        let mut stop = signal(SignalKind::terminate())?;
        loop {
            let (socket, _) = tokio::select! {
                _ = stop.recv() => return Ok(()),
                incoming = listener.accept() => incoming?,
            };
            let peer = socket.peer_cred()?;
            if peer.uid() != SERVICE_UID || peer.gid() != SERVICE_UID || peer.pid() != Some(0) {
                continue;
            }
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let socket = socket.into_std()?;
            socket.set_nonblocking(false)?;
            std::thread::Builder::new().spawn(move || {
                let _slot = slot;
                let status = Command::new("/akash-pty")
                    .arg("--session")
                    .env_clear()
                    .stdin(OwnedFd::from(socket))
                    .status();
                if !status.is_ok_and(|s| s.success()) {
                    eprintln!("The workspace terminal disconnected unexpectedly.");
                }
            })?;
        }
    }

    pub fn supervise() -> io::Result<()> {
        // One subreaper per lease: even a job which starts a new session
        // is our child when its parent exits, never another terminal's job.
        prctl::set_child_subreaper(true)?;
        let children = "/proc/thread-self/children";
        File::open(children)?;
        let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        let result = session(socket);
        loop {
            let pids = fs::read_to_string(children)?;
            if pids.trim().is_empty() {
                return result;
            }
            for child in pids.split_whitespace() {
                let pid = child.parse::<i32>().map_err(|_| ErrorKind::InvalidData)?;
                if pid <= 0 {
                    return Err(ErrorKind::InvalidData.into());
                }
                let pid = Pid::from_raw(pid);
                kill(pid, Signal::SIGKILL)?;
                waitpid(pid, None)?;
            }
        }
    }

    fn session(mut socket: UnixStream) -> io::Result<()> {
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        let root = fs::metadata(PROJECT)?;
        let mut id = [0; 8];
        socket.read_exact(&mut id)?;
        if u64::from_be_bytes(id) != root.dev() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        socket.read_exact(&mut id)?;
        if u64::from_be_bytes(id) != root.ino() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut size = [0; 4];
        socket.read_exact(&mut size)?;
        let [a, b, c, d] = size;
        let (cols, rows) = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));
        if !(1..=512).contains(&cols) || !(1..=512).contains(&rows) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let (master, slave) = akash_kernel::open_pty(cols, rows)?;
        let shell_pid = shell(slave)?;
        {
            let descriptors = [master.as_fd()];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = SendAncillaryBuffer::new(&mut space);
            if !control.push(SendAncillaryMessage::ScmRights(&descriptors)) {
                return Err(ErrorKind::InvalidData.into());
            }
            sendmsg(
                &socket,
                &[IoSlice::new(&[1])],
                &mut control,
                SendFlags::NOSIGNAL,
            )?;
        }
        drop(master);

        // Only the lease stays open. A lost reading must not cost a shell.
        let mut meter = Some(akash_kernel::SessionMeter::start());
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        loop {
            // Collect orphans as they exit, not just at the end of a long session.
            loop {
                let status = waitpid(None, Some(WaitPidFlag::WNOHANG))?;
                if status == WaitStatus::StillAlive {
                    break;
                }
                if status.pid() == Some(shell_pid) {
                    return Ok(());
                }
            }
            if let Some(readings) = &mut meter
                && let Err(error) = readings.update(&socket)
            {
                if !matches!(
                    error.kind(),
                    ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
                ) {
                    eprintln!("Usage readings stopped for a workspace session.");
                }
                meter = None;
            }
            match socket.read(&mut [0]) {
                Ok(_) => return Ok(()),
                // A closed lease with an unread report can reset the socket.
                Err(e) if e.kind() == ErrorKind::ConnectionReset => return Ok(()),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn shell(slave: OwnedFd) -> io::Result<Pid> {
        // Files created by Bash and by the editor share the service group.
        umask(Mode::S_IWOTH);
        let mut command = Command::new("/bin/bash");
        command
            .args(["--noprofile", "--norc", "-i"])
            .current_dir(PROJECT)
            .env_clear()
            .env("HOME", HOME)
            .env("SHELL", "/bin/bash")
            .env("USER", "workspace")
            .env("HISTFILE", "/dev/null")
            .env("PATH", "/home/workspace/.local/bin:/home/workspace/.cargo/bin:/usr/local/bin:/usr/bin:/bin")
            .env("TERM", "xterm-256color")
            .env("LANG", "C.UTF-8")
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        let stdin = io::stdin();
        // SAFETY: only setsid and TIOCSCTTY run between fork and exec. At this
        // point fd 0 has already been replaced with the PTY slave.
        unsafe {
            command.pre_exec(move || {
                rustix::process::setsid()?;
                rustix::process::ioctl_tiocsctty(&stdin)?;
                Ok(())
            });
        }
        Ok(Pid::from_raw(command.spawn()?.id() as i32))
    }
}
