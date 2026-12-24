//! The AkashOS service: one process that serves the surface and answers it.

mod answers;
mod api;
mod conversation;
mod guard;
mod reply;
mod runs;
mod store;
mod stream;
mod surface;
mod window;
mod world;

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use akash_agent::Agent;
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_live::Workspace;
use akash_memory::Memories;
pub use akash_run::Moment;
use akash_run::Runs;
use axum::{Router, serve::ListenerExt};
use tokio::{net::TcpListener, sync::oneshot, time::timeout};

pub use surface::Surface;
use window::Window;

/// How long an answer in progress may hold up a shutdown.
const PATIENCE: Duration = Duration::from_secs(3);

struct Services {
    fs: Arc<AkashFs>,
    memories: Memories,
    conversation: conversation::Conversation,
    memory_saves: tokio::sync::broadcast::Sender<u64>,
    kernel: SharedKernel,
    agent: Arc<Agent>,
    live: Workspace,
    runs: Runs,
    standings: world::Standings,
    window: Arc<Window>,
    changing: Mutex<()>,
}

impl Services {
    /// Held while something is read, changed and written back, so that nothing saved in
    /// between is lost.
    fn alone(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Opens the person's data and starts renewing the launcher's ticket on the Tokio runtime.
pub fn app(kernel: SharedKernel, surface: Surface) -> anyhow::Result<Router> {
    Ok(open(kernel, surface, None)?.0)
}

/// The same with the sample day, opened at a moment, in place of projects and agents.
pub fn sample_app(
    kernel: SharedKernel,
    surface: Surface,
    moment: Moment,
) -> anyhow::Result<Router> {
    Ok(open(kernel, surface, Some(moment))?.0)
}

fn open(
    kernel: SharedKernel,
    surface: Surface,
    sample: Option<Moment>,
) -> anyhow::Result<(Router, Arc<Services>)> {
    // Writable files must never become same-origin scripts with terminal access.
    if !kernel.projects().is_empty() && matches!(surface, Surface::Folder) {
        anyhow::bail!("Live projects require a trusted, embedded surface.");
    }
    if sample.is_some() && !kernel.projects().is_empty() {
        anyhow::bail!("The sample day never stands beside real projects. Start it without any.");
    }
    let live = Workspace::new(kernel.clone())?;
    let fs = Arc::new(AkashFs::open(kernel.clone())?);
    let agent = Arc::new(Agent::new(fs.clone(), kernel.clone())?);
    let runs = match sample {
        Some(moment) => Runs::sample(kernel.clone(), moment),
        None => runs::open(&kernel, &live, &live.checkpoints(), &agent)?,
    };
    let services = Arc::new(Services {
        memories: Memories::open(fs.clone(), kernel.clone())?,
        conversation: conversation::Conversation::new(),
        memory_saves: tokio::sync::broadcast::Sender::new(32),
        window: Window::open(kernel.clone())?,
        runs,
        fs,
        kernel,
        agent,
        live,
        standings: world::Standings::new(),
        changing: Mutex::new(()),
    });
    Ok((api::router(services.clone(), surface), services))
}

/// A container has an address of its own, and the start script decides who reaches it.
fn may_listen_on(address: IpAddr, vessel: &str) -> bool {
    address.is_loopback() || vessel == "docker"
}

/// Runs until `stop` finishes. With `sample`, the sample day takes the place of projects and
/// agents.
pub async fn serve(
    kernel: SharedKernel,
    surface: Surface,
    sample: Option<Moment>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let (app, services) = open(kernel.clone(), surface, sample)?;
    let listener = TcpListener::from_std(kernel.surface_listener()?)?;
    let address = listener.local_addr()?;
    if !may_listen_on(address.ip(), &kernel.info().vessel) {
        anyhow::bail!(
            "AkashOS only answers the computer it runs on, so it can't listen on {address}. \
             Leave AKASH_ADDR out, or set it to 127.0.0.1 and a port."
        );
    }
    tracing::info!("AkashOS is listening on {address}");
    // Nobody can ask anything yet, so only an earlier run can have left a conversation.
    services.agent.clean_up();

    // An answer is many small writes, each of which should leave at once.
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    let (stop_accepting, stopping) = oneshot::channel();
    let server = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = stopping.await;
        })
        .into_future();
    tokio::pin!(server);
    tokio::select! {
        // First, so that whoever has an answer from AkashOS can also stop it.
        biased;
        () = stop => {}
        result = &mut server => return Ok(result?),
    }
    // Stop generation first. An open window can keep HTTP busy for the
    // whole deadline even when every conversation has been deleted.
    let _ = stop_accepting.send(());
    // Interrupt runs before their provider closes. Noticing finishes locally
    // within the same deadline, even when the pause timer started it.
    services.runs.close();
    let (noticed, closed, served) = tokio::join!(
        biased;
        timeout(PATIENCE, conversation::shutdown(services.clone())),
        timeout(PATIENCE, services.agent.close_questions()),
        timeout(PATIENCE, server),
    );
    if !matches!(noticed, Ok(Ok(()))) {
        tracing::warn!("Could not finish noticing memories before shutdown.");
    }
    if closed.is_err() {
        tracing::warn!("Copilot didn't confirm in time that its conversations were deleted.");
    }
    if let Ok(result) = served {
        result?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_container_may_listen_beyond_this_computer() {
        for (address, vessel, allowed) in [
            ("127.0.0.1", "host", true),
            ("::1", "vm", true),
            ("0.0.0.0", "docker", true),
            ("0.0.0.0", "host", false),
            ("::", "vm", false),
            ("192.168.1.20", "host", false),
        ] {
            let address = address.parse().unwrap();
            assert_eq!(
                may_listen_on(address, vessel),
                allowed,
                "{address} in {vessel}"
            );
        }
    }
}
