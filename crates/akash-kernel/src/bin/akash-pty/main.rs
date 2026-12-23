//! Only in the optional Linux workspace image. No command argument.

#[cfg(any(target_os = "linux", test))]
mod sandbox;

#[cfg(not(target_os = "linux"))]
fn main() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        None => worker::serve(sandbox::check(false)?),
        Some(arg) if arg == "--session" && args.next().is_none() => {
            worker::supervise(sandbox::check(true)?)
        }
        _ => Err(std::io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(target_os = "linux")]
mod worker {
    use std::{
        fs::{self, File},
        io::{self, ErrorKind},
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

    use akash_kernel::{WorkerPty, WorkspaceIds};
    use nix::{
        sys::{
            signal::{Signal, kill},
            stat::{Mode, umask},
            wait::{WaitPidFlag, WaitStatus, waitpid},
        },
        unistd::Pid,
    };
    use tokio::{
        net::UnixListener,
        signal::unix::{SignalKind, signal},
        sync::Semaphore,
        time::{sleep, timeout},
    };

    use super::sandbox::{HOME, PROJECT};

    const SOCKET: &str = "/bridge/pty.sock";

    #[tokio::main(flavor = "current_thread")]
    pub async fn serve(ids: WorkspaceIds) -> io::Result<()> {
        let bridge = File::open("/bridge")?;
        bridge.try_lock().map_err(io::Error::from)?;
        match fs::symlink_metadata(SOCKET) {
            Ok(m) if m.file_type().is_socket() && m.uid() == ids.worker => fs::remove_file(SOCKET)?,
            Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(SOCKET)?;
        fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660))?;
        let slots = Arc::new(Semaphore::new(16));
        let mut stop = signal(SignalKind::terminate())?;
        loop {
            let (socket, _) = tokio::select! {
                _ = stop.recv() => return Ok(()),
                incoming = listener.accept() => incoming?,
            };
            if !ids.peer(socket.peer_cred()?, ids.service) {
                continue;
            }
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let socket = socket.into_std()?;
            std::thread::Builder::new().spawn(move || {
                let _slot = slot;
                let status = Command::new("/akash-pty")
                    .arg("--session")
                    .env_clear()
                    .envs(ids.session_env())
                    .stdin(OwnedFd::from(socket))
                    .status();
                if !status.is_ok_and(|s| s.success()) {
                    eprintln!("The workspace terminal disconnected unexpectedly.");
                }
            })?;
        }
    }

    pub fn supervise(ids: WorkspaceIds) -> io::Result<()> {
        // Only the split desktop users need group-write on new project files.
        umask(if ids.worker == ids.service {
            Mode::S_IWGRP | Mode::S_IWOTH
        } else {
            Mode::S_IWOTH
        });
        let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        let result = session(socket);
        stop_children()?;
        result
    }

    // One subreaper per lease: even a job which starts a new session
    // is our child when its parent exits, never another terminal's job.
    fn stop_children() -> io::Result<()> {
        loop {
            let pids = fs::read_to_string("/proc/thread-self/children")?;
            if pids.trim().is_empty() {
                return Ok(());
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

    #[tokio::main(flavor = "current_thread")]
    async fn session(socket: UnixStream) -> io::Result<()> {
        let socket = tokio::net::UnixStream::from_std(socket)?;
        let root = fs::metadata(PROJECT)?;
        let (terminal, slave) = timeout(
            Duration::from_secs(3),
            WorkerPty::open(socket, root.dev(), root.ino()),
        )
        .await??;
        let shell_pid = shell(slave)?;
        let relay = terminal.relay();
        tokio::pin!(relay);
        tokio::select! {
            result = &mut relay => result,
            exited = reap(shell_pid) => {
                exited?;
                // Close inherited slave handles, then drain the shell's final output.
                stop_children()?;
                timeout(Duration::from_secs(3), relay).await?
            }
        }
    }

    async fn reap(shell_pid: Pid) -> io::Result<()> {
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
            sleep(Duration::from_millis(250)).await;
        }
    }

    fn shell(slave: OwnedFd) -> io::Result<Pid> {
        let mut command = Command::new("/bin/bash");
        command
            .args(["--noprofile", "-O", "histappend", "-i"])
            .current_dir(PROJECT)
            .env_clear()
            .env("HOME", HOME)
            .env("SHELL", "/bin/bash")
            .env("USER", "workspace")
            .env("HISTCONTROL", "ignoreboth")
            // A lease can end without an orderly Bash exit. Append at the
            // prompt so concurrent shells don't replace each other's history.
            .env("PROMPT_COMMAND", "history -a")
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
