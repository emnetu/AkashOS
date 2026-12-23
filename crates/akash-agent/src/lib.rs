//! Understands a request, chooses cards and fills them with real items.

use std::sync::Arc;

use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::{
    AgentEvent, AskRequest, Connect, Glance, GlanceRequest, Notice, NoticeReason, ProviderId,
    ProviderStatus, Stage, Timing, ViewSpec,
};
use tokio::sync::mpsc;

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Fs(#[from] akash_fs::FsError),
    /// Safe to show to the person. Must never contain a credential.
    #[error("{0}")]
    Provider(String),
}

pub type Result<T> = std::result::Result<T, AgentError>;

pub struct Agent {
    _fs: Arc<AkashFs>,
    _kernel: SharedKernel,
}

impl Agent {
    pub fn new(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        Ok(Self {
            _fs: fs,
            _kernel: kernel,
        })
    }

    /// The launcher's as-you-type answer. Local only.
    pub fn glance(&self, request: &GlanceRequest) -> Result<Glance> {
        Ok(Glance {
            seq: request.seq,
            headline: None,
            detail: None,
            hits: Vec::new(),
            suggestions: Vec::new(),
            took_us: 0,
        })
    }

    /// Sends `Thinking` at once, then a `View` or a `Notice`, then `Done`.
    /// Dropping the receiver cancels the work. `provider: None` stays local.
    pub async fn ask(
        &self,
        _request: AskRequest,
        _provider: Option<ProviderId>,
        out: mpsc::Sender<AgentEvent>,
    ) {
        let stage = Stage::Listening;
        let notice = Notice {
            reason: NoticeReason::NothingFound,
            title: "Nothing here yet".into(),
            detail: "The agent has not been built.".into(),
            can_compose_locally: false,
        };
        for event in [
            AgentEvent::Thinking { stage },
            AgentEvent::Notice { notice },
            AgentEvent::Done {
                timing: Timing::default(),
            },
        ] {
            if out.send(event).await.is_err() {
                return;
            }
        }
    }

    /// Re-reads every item in a pinned view so it shows current data. Cards whose
    /// items are all gone are dropped; `None` means nothing is left to show.
    pub fn refresh(&self, view: ViewSpec) -> Result<Option<ViewSpec>> {
        Ok(Some(view))
    }

    pub async fn providers(&self) -> Vec<ProviderStatus> {
        Vec::new()
    }

    pub async fn connect(&self, _id: ProviderId, _how: Connect) -> Result<ProviderStatus> {
        Err(AgentError::Provider("Not available yet.".into()))
    }

    pub async fn disconnect(&self, _id: ProviderId) -> Result<ProviderStatus> {
        Err(AgentError::Provider("Not available yet.".into()))
    }
}
