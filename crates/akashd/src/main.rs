use std::{io::Write, panic, sync::Arc, time::Duration};

use akash_kernel::{Kernel, LinuxKernel};
use akashd::Surface;
use tokio::time::timeout;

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
    akashd::serve(Arc::new(kernel), surface, sample, stopped()).await
}

/// Ctrl-C, or the system asking politely. In a container this process is the first one,
/// which Linux only stops if it listens.
async fn stopped() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                () = interrupt => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    interrupt.await;
}
