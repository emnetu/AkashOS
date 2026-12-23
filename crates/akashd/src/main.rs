use std::sync::Arc;

use akash_agent::Agent;
use akash_fs::AkashFs;
use akash_kernel::{LinuxKernel, SharedKernel};
use akash_proto::{Boot, Settings};
use axum::{Json, Router, extract::State, routing::get};
use tower_http::services::ServeDir;

struct Services {
    kernel: SharedKernel,
    agent: Agent,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let kernel: SharedKernel = Arc::new(LinuxKernel::from_env()?);
    let fs = Arc::new(AkashFs::open(kernel.clone())?);
    fs.seed_if_empty()?;
    let agent = Agent::new(fs, kernel.clone())?;
    let listener = tokio::net::TcpListener::from_std(kernel.surface_listener()?)?;
    tracing::info!("AkashOS is ready at http://{}", listener.local_addr()?);

    let surface =
        std::env::var("AKASH_SURFACE").unwrap_or_else(|_| "crates/akash-surface/dist".into());
    let app = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/boot", get(boot))
        .fallback_service(ServeDir::new(surface))
        .with_state(Arc::new(Services { kernel, agent }));
    axum::serve(listener, app).await?;
    Ok(())
}

async fn boot(State(services): State<Arc<Services>>) -> Json<Boot> {
    Json(Boot {
        settings: Settings::default(),
        providers: services.agent.providers().await,
        canvas: Vec::new(),
        now_ms: services.kernel.now_ms(),
        vessel: services.kernel.info().vessel,
    })
}
