//! What ends AkashOS and what doesn't, tried on the program itself.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
};

use tempfile::TempDir;

const AKASHD: &str = env!("CARGO_BIN_EXE_akashd");

/// AkashOS on a free port and with folders of its own. Whatever showed its log is gone, as it
/// is when a terminal was closed.
struct Running {
    program: Child,
    address: String,
    _folders: TempDir,
}

impl Running {
    fn start(command: &mut Command) -> Self {
        let folders = tempfile::tempdir().unwrap();
        let program = command
            .env("AKASH_DATA", folders.path().join("data"))
            .env("AKASH_KEYS", folders.path().join("keys"))
            .env("AKASH_ADDR", "127.0.0.1:0")
            .env("RUST_LOG", "trace")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut running = Self {
            program,
            address: String::new(),
            _folders: folders,
        };
        drop(running.program.stderr.take());
        running.address = BufReader::new(running.program.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .find_map(|line| Some(line.split_once("AkashOS is listening on ")?.1.to_owned()))
            .expect("AkashOS ended before it listened");
        running
    }

    fn answers(&self) -> bool {
        let request = format!(
            "GET /api/health HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.address
        );
        let mut answer = String::new();
        TcpStream::connect(&self.address)
            .and_then(|mut tcp| {
                tcp.write_all(request.as_bytes())?;
                tcp.read_to_string(&mut answer)
            })
            .is_ok_and(|_| answer.starts_with("HTTP/1.1 200 "))
    }

    #[cfg(unix)]
    fn signal(&self, signal: libc::c_int) {
        // SAFETY: nobody has waited for the program yet, so this is still its number.
        assert_eq!(
            unsafe { libc::kill(self.program.id() as libc::pid_t, signal) },
            0
        );
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

#[test]
fn a_log_that_nobody_shows_any_more_ends_nothing() {
    let akashos = Running::start(&mut Command::new(AKASHD));
    assert!(akashos.answers() && akashos.answers());
}

#[cfg(unix)]
#[test]
fn a_closed_terminal_ends_it_like_ctrl_c_does() {
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
        let mut akashos = Running::start(&mut Command::new(AKASHD));
        assert!(akashos.answers());
        akashos.signal(signal);
        let ended = akashos.program.wait().unwrap();
        assert!(ended.success(), "signal {signal}: {ended}");
    }
}

#[cfg(unix)]
#[test]
fn a_closed_terminal_leaves_it_alone_when_nohup_started_it() {
    let mut akashos = Running::start(Command::new("nohup").arg(AKASHD));
    assert!(akashos.answers());
    akashos.signal(libc::SIGHUP);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(akashos.answers());
    akashos.signal(libc::SIGTERM);
    assert!(akashos.program.wait().unwrap().success());
}

/// The page is one that opens but never gives AkashOS a single letter.
#[cfg(unix)]
#[test]
fn it_ends_in_time_even_while_a_file_never_answers() {
    let surface = tempfile::tempdir().unwrap();
    let page = surface.path().join("index.html");
    assert!(
        Command::new("mkfifo")
            .arg(&page)
            .status()
            .unwrap()
            .success()
    );
    let mut akashos = Running::start(Command::new(AKASHD).env("AKASH_SURFACE", surface.path()));
    let mut window = TcpStream::connect(&akashos.address).unwrap();
    write!(
        window,
        "GET / HTTP/1.1\r\nHost: {}\r\n\r\n",
        akashos.address
    )
    .unwrap();
    // Returns as soon as AkashOS reads it.
    let _page = std::fs::File::options().write(true).open(page).unwrap();
    akashos.signal(libc::SIGTERM);
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(akashos.program.try_wait().unwrap().is_some());
}
