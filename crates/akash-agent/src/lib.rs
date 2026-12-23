//! Understands a request, chooses cards and fills them with real items.

use std::sync::{Arc, Mutex, PoisonError};

use akash_cards::{MAX_REQUEST, plain_text};
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::{
    AgentEvent, Ask, AskRequest, Connect, DrillTarget, Glance, GlanceRequest, Notice, NoticeReason,
    Provenance, ProviderId, ProviderStatus, Stage, Timing, ViewSpec,
};
use tokio::sync::mpsc;

mod compose;
mod gather;
mod intent;
mod resolve;
#[cfg(test)]
mod tests;

use gather::{Recent, Selection, world::World};
use intent::Day;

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
    fs: Arc<AkashFs>,
    kernel: SharedKernel,
    /// What was last put on the wall, so "what's attached?" means something.
    recent: Mutex<Option<Recent>>,
}

impl Agent {
    pub fn new(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        Ok(Self {
            fs,
            kernel,
            recent: Mutex::default(),
        })
    }

    /// The launcher's as-you-type answer. Local only.
    pub fn glance(&self, request: &GlanceRequest) -> Result<Glance> {
        let start = self.kernel.uptime_us();
        let day = Day {
            now: self.kernel.now_ms(),
            offset: request.utc_offset_min,
        };
        let query = if plain_text(&request.query, MAX_REQUEST) {
            &request.query
        } else {
            ""
        };
        let world = Arc::new(World::load(&self.fs)?);
        let recent = self.recent();
        let mut glance = Selection::glance(&world, query, day, recent.as_ref(), request.seq);
        glance.took_us = self.kernel.uptime_us().saturating_sub(start);
        Ok(glance)
    }

    /// Sends `Thinking` at once, then a `View` or a `Notice`, then `Done`.
    /// Dropping the receiver cancels the work. `provider: None` stays local.
    pub async fn ask(
        &self,
        request: AskRequest,
        provider: Option<ProviderId>,
        out: mpsc::Sender<AgentEvent>,
    ) {
        let start = self.kernel.now_ms();
        let mut timing = Timing::default();
        if thinking(&out, Stage::Listening).await.is_err() {
            return;
        }
        let result = tokio::select! {
            biased;
            _ = out.closed() => return,
            result = self.answer(request, provider, &out, &mut timing) => result,
        };
        let event = match result {
            Ok(view) => AgentEvent::View { view },
            Err(notice) => AgentEvent::Notice { notice },
        };
        timing.total_ms = self.elapsed(start);
        if out.send(event).await.is_ok() {
            let _ = out.send(AgentEvent::Done { timing }).await;
        }
    }

    fn recent(&self) -> Option<Recent> {
        let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.clone()
    }

    fn elapsed(&self, start: i64) -> f64 {
        self.kernel.now_ms().saturating_sub(start).max(0) as f64
    }

    async fn answer(
        &self,
        request: AskRequest,
        provider: Option<ProviderId>,
        out: &mpsc::Sender<AgentEvent>,
        timing: &mut Timing,
    ) -> std::result::Result<ViewSpec, Notice> {
        if let Ask::Request { request }
        | Ask::Drill {
            target: DrillTarget::Ask { request },
        } = &request.ask
            && !plain_text(request, MAX_REQUEST)
        {
            return Err(notice(
                NoticeReason::InvalidView,
                "Use a short, plain-text request without links.",
                false,
            ));
        }
        thinking(out, Stage::Gathering).await?;
        let day = Day {
            now: self.kernel.now_ms(),
            offset: request.utc_offset_min,
        };
        let recent = self.recent();
        let selection =
            Selection::gather(&self.fs, &request.ask, day, recent.as_ref()).map_err(|_| {
                notice(
                    NoticeReason::Internal,
                    "The items could not be read.",
                    false,
                )
            })?;
        timing.gather_ms = self.elapsed(day.now);
        let Some(selection) = selection else {
            return Err(notice(
                NoticeReason::NothingFound,
                "It may have been removed.",
                false,
            ));
        };
        thinking(out, Stage::Composing).await?;
        let start = self.kernel.now_ms();
        let mut entropy = [0; 16];
        self.kernel
            .fill_random(&mut entropy)
            .map_err(|_| notice(NoticeReason::Internal, "Could not create a view id.", false))?;
        let id = format!("v-{:032x}", u128::from_be_bytes(entropy));
        if provider.is_some() && !request.compose_locally {
            return Err(notice(
                NoticeReason::ProviderRejected,
                "Connect this provider before asking.",
                true,
            ));
        }
        let plan = selection.plan().ok_or_else(|| selection.notice())?;
        timing.compose_ms = self.elapsed(start);
        thinking(out, Stage::Checking).await?;
        let start = self.kernel.now_ms();
        let view = selection.resolve(plan, id, Provenance::Local).map_err(|_| {
            notice(
                NoticeReason::InvalidView,
                "The items could not be shown safely.",
                false,
            )
        });
        timing.check_ms = self.elapsed(start);
        if let (Ok(_), Some(recent)) = (&view, Recent::of(&selection)) {
            *self.recent.lock().unwrap_or_else(PoisonError::into_inner) = Some(recent);
        }
        view
    }
}

async fn thinking(out: &mpsc::Sender<AgentEvent>, stage: Stage) -> std::result::Result<(), Notice> {
    out.send(AgentEvent::Thinking { stage })
        .await
        .map_err(|_| notice(NoticeReason::Internal, "Request cancelled.", false))
}

fn notice(reason: NoticeReason, detail: &str, can_compose_locally: bool) -> Notice {
    let title = match reason {
        NoticeReason::InvalidView => "This view didn't pass its checks",
        NoticeReason::NothingFound => "Nothing found",
        NoticeReason::ProviderUnreachable => "Couldn't reach the provider",
        NoticeReason::ProviderRejected => "The provider declined the request",
        NoticeReason::Internal => "Couldn't build the view",
    };
    Notice {
        reason,
        title: title.into(),
        detail: detail.into(),
        can_compose_locally,
    }
}

impl Agent {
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
