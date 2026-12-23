use std::{io::Write, panic, sync::Arc};

use akash_kernel::LinuxKernel;
use akashd::Surface;

static BUNDLED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/surface.rs"));

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(command) = args.next() {
        if command != "window-ticket" || args.next().is_some() {
            anyhow::bail!("Usage: akashd [window-ticket]");
        }
        let ticket = LinuxKernel::window_ticket()
            .map_err(|_| anyhow::anyhow!("Run AkashOS before opening its window."))?;
        writeln!(std::io::stdout().lock(), "{ticket}")?;
        return Ok(());
    }
    run()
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
    akashd::serve(Arc::new(kernel), surface, stopped()).await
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
