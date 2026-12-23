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
        cell::Cell,
        collections::HashSet,
        fs::{self, File},
        io::{self, ErrorKind},
        os::{
            fd::{AsFd, AsRawFd, OwnedFd},
            unix::{
                fs::{FileTypeExt, MetadataExt, PermissionsExt},
                net::UnixStream,
                process::CommandExt,
            },
        },
        path::Path,
        process::Command,
        time::Duration,
    };

    use akash_kernel::{WorkerPty, WorkspaceIds};
    use nix::sys::stat::{Mode, umask};
    use rustix::{
        fs::{OFlags, open},
        io::{Errno, retry_on_intr},
        process::{
            Pid, Signal, WaitId, WaitIdOptions, WaitOptions, WaitStatus, getpgid, getpgrp,
            kill_process, kill_process_group, wait, waitid,
        },
        termios::{OptionalActions, tcgetattr, tcsetattr},
    };
    use tokio::{
        net::UnixListener,
        signal::unix::{SignalKind, signal},
        time::{MissedTickBehavior, interval, sleep, timeout},
    };

    use super::sandbox::{HOME, PROJECT};

    const SOCKET: &str = "/bridge/pty.sock";
    const MAX_SESSIONS: usize = 16;
    const ALL_CHILDREN: u32 = nix::libc::__WALL as u32;

    struct Endpoint {
        listener: UnixListener,
        address: (u64, u64),
    }

    impl Endpoint {
        fn bind(path: &Path, worker: u32) -> io::Result<Self> {
            let listener = UnixListener::bind(path)?;
            let entry = File::from(open(
                path,
                OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )?);
            let meta = entry.metadata()?;
            if !meta.file_type().is_socket() || meta.uid() != worker {
                return Err(ErrorKind::PermissionDenied.into());
            }
            fs::set_permissions(
                format!("/proc/self/fd/{}", entry.as_raw_fd()),
                fs::Permissions::from_mode(0o660),
            )?;
            Ok(Self {
                listener,
                address: (meta.dev(), meta.ino()),
            })
        }

        fn maintain(&mut self, bridge: &File, path: &Path, worker: u32) -> io::Result<()> {
            if bridge.metadata()?.mode() & 0o7777 != 0o750 {
                bridge.set_permissions(fs::Permissions::from_mode(0o750))?;
            }
            match fs::symlink_metadata(path) {
                Ok(m) if (m.dev(), m.ino()) == self.address && m.mode() & 0o7777 == 0o660 => {
                    return Ok(());
                }
                Ok(m) if m.is_dir() => {
                    let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
                    let aside = tempfile::tempdir_in(parent)?.keep();
                    fs::rename(path, aside)?;
                }
                Ok(_) => fs::remove_file(path)?,
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            *self = Self::bind(path, worker)?;
            Ok(())
        }
    }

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
        let path = Path::new(SOCKET);
        let mut endpoint = Endpoint::bind(path, ids.worker)?;
        let mut sessions = HashSet::new();
        let mut exited = signal(SignalKind::child())?;
        let mut check = interval(Duration::from_secs(1));
        check.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            let retry = match collect_children(&mut sessions)? {
                Some(_) => Duration::from_millis(25),
                None => Duration::from_secs(1),
            };
            let (socket, _) = tokio::select! {
                _ = check.tick() => {
                    if let Err(error) = endpoint.maintain(&bridge, path, ids.worker) {
                        eprintln!("The workspace will retry its terminal address: {error}");
                    }
                    continue;
                }
                _ = exited.recv() => continue,
                _ = sleep(retry) => continue,
                incoming = endpoint.listener.accept() => incoming?,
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

    fn next_change(also: WaitOptions) -> io::Result<Option<(Pid, WaitStatus)>> {
        let options = WaitOptions::NOHANG | WaitOptions::from_bits_retain(ALL_CHILDREN) | also;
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
            match end_job(pid) {
                Ok(()) => pending = Some(pid),
                Err(Errno::SRCH) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(pending)
    }

    // A whole job in one step: programs that multiply start new ones faster
    // than they could be ended one by one. The child itself comes first, so it
    // ends even if it has just left its group. A group never spans two terminals,
    // because each shell has its own session; ours holds the supervisors.
    fn end_job(pid: Pid) -> Result<(), Errno> {
        kill_process(pid, Signal::KILL)?;
        let group = getpgid(Some(pid))?;
        if group == getpgrp() {
            return Ok(());
        }
        match kill_process_group(group, Signal::KILL) {
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn collect_exits(sessions: &mut HashSet<Pid>) -> io::Result<bool> {
        let mut collected = false;
        while let Some((pid, status)) = next_change(WaitOptions::UNTRACED)? {
            if status.stopped() {
                if sessions.contains(&pid) {
                    match kill_process(pid, Signal::CONT) {
                        Ok(()) | Err(Errno::SRCH) => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                continue;
            }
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
            let collected = collect_exits(sessions)?;
            if pending.is_some() || !collected {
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
        let mode = tcgetattr(&slave)?;
        let shell_pid = shell(slave.try_clone()?, false)?;
        // Keep the same PTY open through an early exit, but never carry input to a new shell.
        let spare = Cell::new(Some(slave));
        let relay = terminal.relay_with_first_command(|| drop(spare.take()));
        tokio::pin!(relay);
        let shells = async {
            let first = reap(shell_pid);
            tokio::pin!(first);
            match timeout(Duration::from_secs(2), &mut first).await {
                Ok(exited) => exited?,
                Err(_) => {
                    drop(spare.take());
                    return first.await;
                }
            }
            if let Some(slave) = spare.take() {
                stop_children()?;
                tcsetattr(&slave, OptionalActions::Flush, &mode)?;
                reap(shell(slave, true)?).await?;
            }
            Ok(())
        };
        tokio::select! {
            biased;
            result = &mut relay => result,
            exited = shells => {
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
            while let Some((pid, _)) = next_change(WaitOptions::empty())? {
                if pid == shell_pid {
                    return Ok(());
                }
            }
            sleep(Duration::from_millis(250)).await;
        }
    }

    fn shell(slave: OwnedFd, skip_startup: bool) -> io::Result<Pid> {
        let mut command = Command::new("/bin/bash");
        let prompt = if skip_startup {
            command.arg("--norc");
            "echo 'Bash closed during startup. This shell skipped ~/.bashrc.'; PROMPT_COMMAND='history -a'"
        } else {
            "history -a"
        };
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
            .env("PROMPT_COMMAND", prompt)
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

        #[tokio::test]
        async fn renew_the_address_without_interrupting_an_open_session() {
            use std::io::Write;
            use tokio::io::AsyncReadExt;

            let root = tempfile::tempdir().unwrap();
            let dir = File::open(root.path()).unwrap();
            let path = root.path().join("service");
            let uid = dir.metadata().unwrap().uid();
            let mut endpoint = Endpoint::bind(&path, uid).unwrap();
            let first = endpoint.address;
            let mut client = UnixStream::connect(&path).unwrap();
            let (mut session, _) = endpoint.listener.accept().await.unwrap();

            endpoint.maintain(&dir, &path, uid).unwrap();
            assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o750);
            assert_eq!(first, endpoint.address);
            fs::rename(&path, root.path().join("old")).unwrap();
            fs::create_dir(&path).unwrap();
            fs::write(path.join("note"), "kept").unwrap();
            endpoint.maintain(&dir, &path, uid).unwrap();
            assert_ne!(first, endpoint.address);
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o660);
            let _next = UnixStream::connect(&path).unwrap();
            timeout(Duration::from_secs(1), endpoint.listener.accept())
                .await
                .unwrap()
                .unwrap();
            client.write_all(b"a").unwrap();
            let mut byte = [0];
            session.read_exact(&mut byte).await.unwrap();
            assert_eq!(byte, *b"a");
        }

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
            kill_process(live, Signal::STOP).unwrap();
            waitid(
                WaitId::Pid(live),
                WaitIdOptions::STOPPED | WaitIdOptions::NOWAIT,
            )
            .unwrap()
            .unwrap();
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
            let resumed = waitid(
                WaitId::Pid(live),
                WaitIdOptions::CONTINUED | WaitIdOptions::NOHANG,
            )
            .unwrap();
            if resumed.is_none() {
                ongoing.kill().unwrap();
            }
            drop(ongoing.stdin.take());
            assert!(ongoing.wait().unwrap().success());
        }

        #[test]
        fn end_a_whole_job_whose_first_program_is_gone() {
            use std::io::Read;

            let mut first = Command::new("/bin/cat")
                .process_group(0)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let mut job = Command::new("/bin/sh")
                .args(["-c", "(sleep 20 & sleep 20) & echo; wait"])
                .process_group(first.id() as i32)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut output = job.stdout.take().unwrap();
            output.read_exact(&mut [0]).unwrap();
            drop(first.stdin.take());
            // The other test collects every child that ended.
            let _ = first.wait();
            let shell = Pid::from_child(&job);
            assert_eq!(
                end_unowned(&format!("{shell} "), &HashSet::new()).unwrap(),
                Some(shell)
            );
            // Open as long as any of them lives.
            let started = std::time::Instant::now();
            output.read_to_end(&mut Vec::new()).unwrap();
            assert!(started.elapsed() < Duration::from_secs(10));
            let _ = job.wait();
        }
    }
}
