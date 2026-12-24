use std::{
    future::pending,
    io::{self, Write},
    panic, process,
    sync::Arc,
    thread,
    time::Duration,
};

use akash_kernel::{Kernel, LinuxKernel};
use akashd::Surface;
use tokio::time::timeout;

/// How long AkashOS may take to end. Windows gives it five seconds once its window is closed.
const LIMIT: Duration = Duration::from_millis(4500);

static BUNDLED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/surface.rs"));

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.iter().map(|word| word.to_str()).collect::<Vec<_>>()[..] {
        [] => run(),
        [Some("window-ticket")] => {
            let ticket = LinuxKernel::window_ticket()
                .map_err(|_| anyhow::anyhow!("Run AkashOS before opening its window."))?;
            writeln!(std::io::stdout().lock(), "{ticket}")?;
            Ok(())
        }
        [Some("terminal-check")] => check_terminals(),
        _ => anyhow::bail!("Usage: akashd [window-ticket | terminal-check]"),
    }
}

/// Opens a terminal in every folder the way the window does, and closes it again.
#[tokio::main(flavor = "current_thread")]
async fn check_terminals() -> anyhow::Result<()> {
    for project in LinuxKernel::from_env()?.projects() {
        timeout(Duration::from_secs(10), project.terminal(80, 24)).await??;
    }
    Ok(())
}

#[tokio::main]
async fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        // The terminal can be gone before AkashOS is. A line it can't show ends nothing.
        .log_internal_errors(false)
        .init();
    // A formatted panic message can quote the person's own words, so only fixed ones and
    // the place in the code reach the log.
    panic::set_hook(Box::new(|bug| {
        tracing::error!(
            at = bug.location().map(tracing::field::display),
            reason = bug.payload().downcast_ref::<&'static str>(),
            "AkashOS hit a bug"
        );
    }));

    let mut kernel = LinuxKernel::from_env()?;
    let folder = std::env::var_os("AKASH_SURFACE").filter(|folder| !folder.is_empty());
    let surface = if folder.is_none() && !BUNDLED.is_empty() {
        Surface::Bundled(BUNDLED)
    } else {
        kernel = kernel.with_surface(folder.unwrap_or("crates/akash-surface/dist".into()));
        Surface::Folder
    };
    let sample = match std::env::var("AKASH_SAMPLE_DAY") {
        Ok(moment) if !moment.trim().is_empty() => Some(moment.parse()?),
        _ => None,
    };
    let stop = async {
        if let Err(error) = stopped().await {
            tracing::warn!(%error, "AkashOS won't notice Ctrl-C");
            pending::<()>().await;
        }
        // A disk or a program that never answers doesn't keep it from ending.
        thread::spawn(|| {
            thread::sleep(LIMIT);
            process::exit(1);
        });
    };
    akashd::serve(Arc::new(kernel), surface, sample, stop).await
}

/// Waits for Ctrl-C, for the terminal to close or for the system to ask politely. In a
/// container this process is the first one, which Linux only stops if it listens.
#[cfg(unix)]
async fn stopped() -> io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let stays = outlives_terminal();
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = (!stays).then(|| signal(SignalKind::hangup())).transpose()?;
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
        Some(()) = async { hangup.as_mut()?.recv().await } => {}
    }
    Ok(())
}

/// Whether whoever started AkashOS, `nohup` for example, wants it to stay when the terminal
/// closes.
#[cfg(unix)]
fn outlives_terminal() -> bool {
    let mut now = std::mem::MaybeUninit::<libc::sigaction>::uninit();
    // SAFETY: without a new action, this only writes the present one to `now`.
    unsafe {
        libc::sigaction(libc::SIGHUP, std::ptr::null(), now.as_mut_ptr()) == 0
            && now.assume_init().sa_sigaction == libc::SIG_IGN
    }
}

/// Waits for Ctrl-C, or for the window to close, the person to log off or Windows to shut
/// down. After the last three, Windows gives AkashOS five seconds.
#[cfg(windows)]
async fn stopped() -> io::Result<()> {
    use tokio::signal::windows::{ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};

    // These listen until AkashOS is gone. Once nobody does, Windows ends it at the next
    // event and cuts short what the first one began.
    let (interrupt, close, logoff, shutdown) = Box::leak(Box::new((
        ctrl_c()?,
        ctrl_close()?,
        ctrl_logoff()?,
        ctrl_shutdown()?,
    )));
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = close.recv() => {}
        _ = logoff.recv() => {}
        _ = shutdown.recv() => {}
    }
    Ok(())
}
