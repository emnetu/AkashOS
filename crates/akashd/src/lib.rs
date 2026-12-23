//! The AkashOS service: one process that serves the surface and answers it.

mod api;
mod guard;
mod live;
mod reply;
mod store;
mod stream;
mod surface;

use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

use akash_agent::Agent;
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_live::Workspace;
use axum::{Router, serve::ListenerExt};
use tokio::{net::TcpListener, sync::oneshot, time::sleep};

pub use surface::Surface;

/// How long an answer in progress may hold up a shutdown.
const PATIENCE: Duration = Duration::from_secs(3);

struct Services {
    fs: Arc<AkashFs>,
    kernel: SharedKernel,
    agent: Agent,
    live: Workspace,
    /// Held while something is read, changed and written back.
    changing: Mutex<()>,
}

/// Opens the person's data and returns everything that answers requests about it.
pub fn app(kernel: SharedKernel, surface: Surface) -> anyhow::Result<Router> {
    // Writable files must never become same-origin scripts with terminal access.
    if !kernel.projects().is_empty() && matches!(surface, Surface::Folder(_)) {
        anyhow::bail!("Live projects require a trusted, embedded surface.");
    }
    let live = Workspace::new(kernel.clone())?;
    let fs = Arc::new(AkashFs::open(kernel.clone())?);
    let agent = Agent::new(fs.clone(), kernel.clone())?;
    let services = Services {
        fs,
        kernel,
        agent,
        live,
        changing: Mutex::new(()),
    };
    Ok(api::router(Arc::new(services), surface))
}

/// Runs until `stop` finishes.
pub async fn serve(
    kernel: SharedKernel,
    surface: Surface,
    stop: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let app = app(kernel.clone(), surface)?;
    let listener = TcpListener::from_std(kernel.surface_listener()?)?;
    tracing::info!("AkashOS is listening on {}", listener.local_addr()?);

    // An answer is many small writes, each of which should leave at once.
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    let (stopping, stopped) = oneshot::channel();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        stop.await;
        let _ = stopping.send(());
    });
    tokio::select! {
        result = server => result?,
        () = async { let _ = stopped.await; sleep(PATIENCE).await } => {}
    }
    Ok(())
}
