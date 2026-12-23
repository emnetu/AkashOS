//! Linux workspace image only. No network listener or command argument.

#[cfg(not(target_os = "linux"))]
fn main() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => worker::serve(),
        Some("--seed") => worker::seed(),
        Some("--session") => worker::supervise(),
        Some("--shell") => worker::shell(),
        _ => Err(std::io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(target_os = "linux")]
mod worker {
    use std::{
        fs::{self, File},
        io::{self, ErrorKind, IoSlice, Read, Write},
        mem::MaybeUninit,
        os::{
            fd::{AsFd, OwnedFd},
            unix::{
                fs::{FileTypeExt, MetadataExt, PermissionsExt},
                net::{UnixListener, UnixStream},
                process::CommandExt,
            },
        },
        process::{Command, Stdio},
        sync::Arc,
        time::Duration,
    };

    use nix::{
        sys::{
            prctl,
            signal::{Signal, kill},
            wait::waitpid,
        },
        unistd::{Gid, Pid, Uid, chdir, chroot, setgid, setgroups, setuid},
    };
    use rustix::{
        net::{
            SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg, sockopt::socket_peercred,
        },
        pty::{OpenptFlags, grantpt, ioctl_tiocgptpeer, openpt, unlockpt},
        termios::{Winsize, tcsetwinsize},
    };

    const SOCKET: &str = "/bridge/pty.sock";
    const SERVICE: u32 = 65532;
    const SHELL: u32 = 65531;

    pub fn seed() -> io::Result<()> {
        drop_privileges()?;
        let files = std::env::var("AKASH_WORKSPACE_FILES").map_err(|_| ErrorKind::InvalidInput)?;
        let files: Vec<String> =
            serde_json::from_str(&files).map_err(|_| ErrorKind::InvalidInput)?;
        akash_kernel::seed_workspace(&files).map_err(io::Error::other)
    }

    pub fn serve() -> io::Result<()> {
        let bridge = File::open("/bridge")?;
        let meta = bridge.metadata()?;
        if meta.uid() != 0
            || meta.gid() != SERVICE
            || meta.mode() & 0o777 != 0o750
            || Gid::effective().as_raw() != SERVICE
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        bridge.try_lock().map_err(io::Error::from)?;
        let files = std::env::var_os("AKASH_WORKSPACE_FILES").unwrap_or_else(|| "[]".into());
        if !Command::new("/akash-pty")
            .arg("--seed")
            .env_clear()
            .env("AKASH_WORKSPACE_FILES", files)
            .status()?
            .success()
        {
            return Err(io::Error::other("Could not prepare the workspace."));
        }
        match fs::symlink_metadata(SOCKET) {
            Ok(m) if m.file_type().is_socket() && m.uid() == 0 => fs::remove_file(SOCKET)?,
            Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(SOCKET)?;
        fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660))?;
        let slots = Arc::new(tokio::sync::Semaphore::new(8));
        for connection in listener.incoming() {
            let socket = connection?;
            if socket_peercred(&socket)?.uid.as_raw() != SERVICE {
                continue;
            }
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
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
        Ok(())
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
        let root = fs::metadata("/project")?;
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
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let master = openpt(flags)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let slave = ioctl_tiocgptpeer(&master, flags)?;
        tcsetwinsize(
            &master,
            Winsize {
                ws_col: cols,
                ws_row: rows,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        let mut child = Command::new("/akash-pty")
            .arg("--shell")
            .env_clear()
            .stdin(slave.try_clone()?)
            .stdout(slave)
            .stderr(Stdio::piped())
            .spawn()?;
        let mut ready = [0];
        child
            .stderr
            .take()
            .ok_or(ErrorKind::BrokenPipe)?
            .read_exact(&mut ready)?;
        if ready != [1] {
            return Err(ErrorKind::PermissionDenied.into());
        }
        {
            let descriptors = [master.as_fd()];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = SendAncillaryBuffer::new(&mut space);
            if !control.push(SendAncillaryMessage::ScmRights(&descriptors)) {
                return Err(ErrorKind::InvalidData.into());
            }
            sendmsg(
                &socket,
                &[IoSlice::new(&ready)],
                &mut control,
                SendFlags::NOSIGNAL,
            )?;
        }
        drop(master);

        // Only the lease stays open. The worker never parses PTY traffic.
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        while child.try_wait()?.is_none() {
            match socket.read(&mut [0]) {
                Ok(_) => break,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn drop_privileges() -> io::Result<()> {
        prctl::set_no_new_privs()?;
        setgroups(&[])?;
        setgid(Gid::from_raw(SHELL))?;
        setuid(Uid::from_raw(SHELL))?;
        Ok(())
    }

    /// Run in a fresh, single-threaded process. No inherited environment,
    /// control socket, /proc, host home or service volumes inside the jail.
    pub fn shell() -> io::Result<()> {
        rustix::process::setsid()?;
        rustix::process::ioctl_tiocsctty(io::stdin())?;
        chroot("/jail")?;
        chdir("/")?;
        drop_privileges()?;
        chdir("/work")?;
        let error = io::stdout().as_fd().try_clone_to_owned()?;
        io::stderr().write_all(&[1])?;
        Err(Command::new("/bin/sh")
            .arg("-i")
            .env_clear()
            .env("HOME", "/tmp")
            .env("HISTFILE", "/dev/null")
            .env("PATH", "/bin")
            .env("TERM", "xterm-256color")
            .env("LANG", "C.UTF-8")
            .stderr(error)
            .exec())
    }
}
