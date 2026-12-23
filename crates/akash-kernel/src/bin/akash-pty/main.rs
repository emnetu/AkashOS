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
        collections::HashSet,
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
        time::Duration,
    };

    use akash_kernel::{WorkerPty, WorkspaceIds};
    use nix::sys::stat::{Mode, umask};
    use rustix::{
        io::{Errno, retry_on_intr},
        process::{
            Pid, Signal, WaitId, WaitIdOptions, WaitOptions, WaitStatus, kill_process, wait, waitid,
        },
    };
    use tokio::{
        net::UnixListener,
        signal::unix::{SignalKind, signal},
        time::{sleep, timeout},
    };

    use super::sandbox::{HOME, PROJECT};

    const SOCKET: &str = "/bridge/pty.sock";
    const MAX_SESSIONS: usize = 16;
    const ALL_CHILDREN: u32 = nix::libc::__WALL as u32;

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
        let mut sessions = HashSet::new();
        let mut exited = signal(SignalKind::child())?;
        let mut stop = signal(SignalKind::terminate())?;
        loop {
            let retry = match collect_children(&mut sessions)? {
                Some(_) => Duration::from_millis(25),
                None => Duration::from_secs(1),
            };
            let (socket, _) = tokio::select! {
                _ = stop.recv() => return Ok(()),
                _ = exited.recv() => continue,
                _ = sleep(retry) => continue,
                incoming = listener.accept() => incoming?,
            };
            if sessions.len() >= MAX_SESSIONS || !ids.peer(socket.peer_cred()?, ids.service) {
                continue;
            }
            match Command::new("/akash-pty")
                .arg("--session")
                .env_clear()
                .envs(ids.session_env())
                .stdin(OwnedFd::from(socket.into_std()?))
                .spawn()
            {
                Ok(child) => {
                    sessions.insert(Pid::from_child(&child));
                }
                Err(error) => eprintln!("The workspace could not start a terminal: {error}"),
            }
        }
    }

    fn next_exit() -> io::Result<Option<(Pid, WaitStatus)>> {
        let options = WaitOptions::NOHANG | WaitOptions::from_bits_retain(ALL_CHILDREN);
        match retry_on_intr(|| wait(options)) {
            Ok(status) => Ok(status),
            Err(Errno::CHILD) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn finished(pid: Pid, options: WaitIdOptions) -> io::Result<bool> {
        let flags = WaitIdOptions::EXITED
            | WaitIdOptions::NOWAIT
            | WaitIdOptions::from_bits_retain(ALL_CHILDREN)
            | options;
        match retry_on_intr(|| waitid(WaitId::Pid(pid), flags)) {
            Ok(status) => Ok(status.is_some()),
            Err(Errno::CHILD) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    fn end_unowned(children: &str, sessions: &HashSet<Pid>) -> io::Result<Option<Pid>> {
        let mut pending = None;
        for child in children.split_ascii_whitespace() {
            let pid = child
                .parse::<i32>()
                .ok()
                .filter(|&id| id > 0)
                .and_then(Pid::from_raw)
                .ok_or(ErrorKind::InvalidData)?;
            if sessions.contains(&pid) || finished(pid, WaitIdOptions::NOHANG)? {
                continue;
            }
            match kill_process(pid, Signal::KILL) {
                Ok(()) => pending = Some(pid),
                Err(Errno::SRCH) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(pending)
    }

    fn collect_exits(sessions: &mut HashSet<Pid>) -> io::Result<bool> {
        let mut collected = false;
        while let Some((pid, status)) = next_exit()? {
            if sessions.remove(&pid) && status.exit_status() != Some(0) {
                eprintln!("The workspace terminal disconnected unexpectedly.");
            }
            collected = true;
        }
        Ok(collected)
    }

    fn collect_children(sessions: &mut HashSet<Pid>) -> io::Result<Option<Pid>> {
        loop {
            let children = fs::read_to_string("/proc/thread-self/children")?;
            let pending = end_unowned(&children, sessions)?;
            if pending.is_some() || !collect_exits(sessions)? {
                return Ok(pending);
            }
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
        let mut sessions = HashSet::new();
        while let Some(pid) = collect_children(&mut sessions)? {
            finished(pid, WaitIdOptions::empty())?;
        }
        Ok(())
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
            while let Some((pid, _)) = next_exit()? {
                if pid == shell_pid {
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
        Ok(Pid::from_child(&command.spawn()?))
    }

    #[cfg(test)]
    mod tests {
        use std::process::Stdio;

        use super::*;

        #[test]
        fn collect_finished_work_and_keep_the_other_terminal_running() {
            let start = || {
                Command::new("/bin/cat")
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap()
            };
            let mut ongoing = start();
            let mut closing = start();
            let mut job = start();
            let live = Pid::from_child(&ongoing);
            let done = Pid::from_child(&closing);
            let extra = Pid::from_child(&job);
            let mut sessions = HashSet::from([live, done]);
            drop(closing.stdin.take());
            assert!(finished(done, WaitIdOptions::empty()).unwrap());

            let children = format!("{live} {done} {extra} ");
            assert_eq!(end_unowned(&children, &sessions).unwrap(), Some(extra));
            assert!(finished(extra, WaitIdOptions::empty()).unwrap());
            assert_eq!(end_unowned(&children, &sessions).unwrap(), None);
            assert!(collect_exits(&mut sessions).unwrap());
            assert_eq!(sessions, HashSet::from([live]));
            for child in [&mut closing, &mut job] {
                assert_eq!(
                    child.wait().unwrap_err().raw_os_error(),
                    Some(nix::libc::ECHILD)
                );
            }
            assert!(ongoing.try_wait().unwrap().is_none());
            drop(ongoing.stdin.take());
            assert!(ongoing.wait().unwrap().success());
        }
    }
}
