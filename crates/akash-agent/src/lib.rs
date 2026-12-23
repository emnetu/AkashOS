//! Understands a request, chooses cards and fills them with real items.

use std::sync::Arc;

use akash_cards::{MAX_REQUEST, plain_text};
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::{
    AgentEvent, Ask, AskRequest, DrillTarget, Glance, GlanceRequest, Notice, NoticeReason,
    Provenance, ProviderId, Stage, Timing, ViewSpec,
};
use tokio::sync::mpsc;

mod compose;
mod gather;
mod intent;
mod providers;
mod resolve;
#[cfg(test)]
mod tests;

use gather::Selection;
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
    providers: providers::Providers,
}

impl Agent {
    pub fn new(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        Ok(Self {
            fs,
            kernel,
            providers: providers::Providers::new()?,
        })
    }

    /// The launcher's as-you-type answer. Local only.
    pub fn glance(&self, request: &GlanceRequest) -> Result<Glance> {
        let start = self.kernel.uptime_us();
        let day = Day {
            now: self.kernel.now_ms(),
            offset: request.utc_offset_min,
        };
        let mut glance = if plain_text(&request.query, MAX_REQUEST) {
            Selection::search(&self.fs, &request.query, day, true)?.glance(request.seq)
        } else {
            Glance {
                seq: request.seq,
                headline: None,
                detail: None,
                hits: vec![],
                suggestions: vec![
                    "What needs me today?".into(),
                    "Show my inbox".into(),
                    "My photos".into(),
                ],
                took_us: 0,
            }
        };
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
        let start = self.kernel.uptime_us();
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

    fn elapsed(&self, start: u64) -> f64 {
        self.kernel.uptime_us().saturating_sub(start) as f64 / 1000.0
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
        let start = self.kernel.uptime_us();
        let day = Day {
            now: self.kernel.now_ms(),
            offset: request.utc_offset_min,
        };
        let selection = Selection::gather(&self.fs, &request.ask, day).map_err(|_| {
            notice(
                NoticeReason::Internal,
                "The items could not be read.",
                false,
            )
        })?;
        timing.gather_ms = self.elapsed(start);
        // One item that can't be drawn must not keep the person from the others.
        let drawable = selection.map(|mut s| {
            s.hits.retain(|hit| akash_cards::valid_item(&hit.item));
            s
        });
        let Some(selection) = drawable.filter(|s| !s.hits.is_empty()) else {
            return Err(notice(
                NoticeReason::NothingFound,
                "Try another name, subject or date.",
                false,
            ));
        };
        thinking(out, Stage::Composing).await?;
        let start = self.kernel.uptime_us();
        let mut entropy = [0; 16];
        self.kernel
            .fill_random(&mut entropy)
            .map_err(|_| notice(NoticeReason::Internal, "Could not create a view id.", false))?;
        let id = format!("v-{:032x}", u128::from_be_bytes(entropy));
        if let Some(provider) = provider.filter(|_| !request.compose_locally) {
            return self.model_view(provider, selection, id, out, timing).await;
        }
        let plan = selection
            .plan()
            .ok_or_else(|| notice(NoticeReason::NothingFound, "Try another subject.", false))?;
        timing.compose_ms = self.elapsed(start);
        thinking(out, Stage::Checking).await?;
        let start = self.kernel.uptime_us();
        let view = selection.resolve(plan, id, Provenance::Local).map_err(|_| {
            notice(
                NoticeReason::InvalidView,
                "The items could not be shown safely.",
                false,
            )
        });
        timing.check_ms = self.elapsed(start);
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
        NoticeReason::UsageLimit => "You've reached a usage limit",
        NoticeReason::Internal => "Couldn't build the view",
    };
    Notice {
        reason,
        title: title.into(),
        detail: detail.into(),
        can_compose_locally,
    }
}
