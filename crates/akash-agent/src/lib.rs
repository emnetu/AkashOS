//! Understands a request, chooses cards and fills them with real items.

use std::sync::{Arc, Mutex, PoisonError};

use akash_cards::{MAX_REQUEST, typed_text};
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::{
    AgentEvent, Ask, AskRequest, Deed, DrillTarget, Glance, GlanceRequest, MemoryAnswer, MemoryCue,
    Notice, NoticeReason, Offer, Provenance, ProviderId, Recall, Stage, Timing, ViewSpec,
};
use tokio::sync::mpsc;

mod about;
mod compose;
mod gather;
mod intent;
mod offer;
mod providers;
mod resolve;
#[cfg(test)]
mod tests;

pub use about::about;
use gather::{Answer, Recent, world::World};
use intent::Day;
pub use offer::{Files, Here, Reader};
pub use providers::Workers;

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
    /// What was last put on the wall, so "what's attached?" means something.
    recent: Mutex<Option<Recent>>,
    /// The items as last indexed, so that a keystroke only has to look for changes.
    world: Mutex<Option<Arc<World>>>,
}

impl Agent {
    pub fn new(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        Ok(Self {
            fs,
            kernel,
            providers: providers::Providers::new()?,
            recent: Mutex::default(),
            world: Mutex::default(),
        })
    }

    /// The as-you-type answer, and what the words ask to be done. Local only.
    pub fn glance(
        &self,
        request: &GlanceRequest,
        here: Here,
        files: Files<'_>,
        reader: Reader<'_>,
    ) -> Result<Glance> {
        let start = self.kernel.uptime_us();
        let day = Day {
            now: self.kernel.now_ms(),
            offset: request.utc_offset_min,
        };
        let query = if typed_text(&request.query, MAX_REQUEST) {
            &request.query
        } else {
            ""
        };
        let world = self.world()?;
        let recent = self.recent();
        let here = Here {
            at: request.at.clone(),
            in_code: request.in_code,
            ..here
        };
        let past = offer::Past {
            undoable: &|| self.fs.newest_undoable().ok().flatten(),
            undone: &|| self.fs.newest_undone().ok().flatten(),
        };
        let mut offers = offer::offers(query, &here, past, files);
        if offers.is_empty() {
            offers = offer::kept(query, &here);
        }
        // "Light" by itself is a setting, and may be a subject of theirs as well. So may the
        // name of a file.
        let file = |offer: &Offer| matches!(offer.deed, Deed::OpenFile { .. } | Deed::Find { .. });
        let named = || {
            offers.iter().any(file) || world.labelled(&intent::words::stem(&query.to_lowercase()))
        };
        let prepares = |offer: &Offer| matches!(offer.deed, Deed::PrepareRun { .. });
        // The wall can't do what is offered, so only what is true there as well is a headline.
        let refused = |offer: &&Offer| matches!(offer.deed, Deed::NotPossible { .. });
        let refusal = offers.first().filter(refused);
        let mut glance = match offers.first() {
            Some(_) if !named() => Glance {
                seq: request.seq,
                headline: refusal.map(|offer| offer.label.clone()),
                detail: refusal
                    .map(|offer| offer.effect.clone())
                    .filter(|s| !s.is_empty()),
                hits: vec![],
                suggestions: vec![],
                took_us: 0,
                offers,
            },
            _ => {
                let read = Answer::glance(&world, query, day, recent.as_ref(), request.seq);
                let mut offers = offers;
                let one = |offer: &Offer| {
                    matches!(offer.deed, Deed::Delete { .. } | Deed::ShowItem { .. })
                };
                if offers.is_empty() {
                    let told = || offer::Told {
                        exact: read.offers.iter().any(one),
                        ..Answer::told(&world, query, day)
                    };
                    offers = offer::tasks(query, &here, files, &told);
                    if offers.is_empty() {
                        offers = offer::questions(query, &here, files, &told, reader);
                    }
                }
                // Whoever can have it done needn't hear that AkashOS can't do it. But when every
                // word fits one of their things as well, that may have been meant.
                let prepared = offers.iter().any(prepares);
                let others = read.offers.into_iter().filter(|it| !prepared || one(it));
                offers.extend(others.take(offer::MOST_OFFERS.saturating_sub(offers.len())));
                Glance { offers, ..read }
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
        self.ask_with_memory(request, provider, Recall::default(), out)
            .await;
    }

    /// The service, not the request or a model, supplies the local selection.
    pub async fn ask_with_memory(
        &self,
        request: AskRequest,
        provider: Option<ProviderId>,
        recall: Recall,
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
            result = self.answer(request, provider, &recall.memories, &out, &mut timing) => result,
        };
        let memory = match &result {
            Ok(ViewSpec {
                provenance: Provenance::Model { provider, .. },
                ..
            }) if !recall.memories.is_empty() => Some(MemoryAnswer::Matched {
                ids: recall.memories.into_iter().map(|m| m.id).collect(),
                confidence: recall.confidence,
                sent_to: Some(*provider),
            }),
            _ => None,
        };
        let event = match result {
            Ok(view) => AgentEvent::View { view },
            Err(notice) => AgentEvent::Notice { notice },
        };
        timing.total_ms = self.elapsed(start);
        if out.send(event).await.is_ok() {
            let _ = out.send(AgentEvent::Done { timing, memory }).await;
        }
    }

    fn recent(&self) -> Option<Recent> {
        let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.clone()
    }

    fn world(&self) -> akash_fs::Result<Arc<World>> {
        let last = || self.world.lock().unwrap_or_else(PoisonError::into_inner);
        let known = last().clone();
        let world = World::load(&self.fs, known)?;
        *last() = Some(world.clone());
        Ok(world)
    }

    fn elapsed(&self, start: u64) -> f64 {
        self.kernel.uptime_us().saturating_sub(start) as f64 / 1000.0
    }

    async fn answer(
        &self,
        request: AskRequest,
        provider: Option<ProviderId>,
        memories: &[MemoryCue],
        out: &mpsc::Sender<AgentEvent>,
        timing: &mut Timing,
    ) -> std::result::Result<ViewSpec, Notice> {
        if let Ask::Request { request }
        | Ask::Drill {
            target: DrillTarget::Ask { request },
        } = &request.ask
            && !typed_text(request, MAX_REQUEST)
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
        let recent = self.recent();
        let answer = self
            .world()
            .and_then(|world| Answer::gather(&self.fs, &world, &request.ask, day, recent.as_ref()));
        let answer = answer.map_err(|_| {
            notice(
                NoticeReason::Internal,
                "The items could not be read.",
                false,
            )
        })?;
        timing.gather_ms = self.elapsed(start);
        let Some(answer) = answer else {
            return Err(notice(
                NoticeReason::NothingFound,
                "It may have been removed.",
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
        let recent = Recent::of(&answer);
        // With nothing to choose from, a model has nothing to add to "No, you're free."
        let local = request.compose_locally || answer.stays_local();
        let view = if let Some(provider) = provider.filter(|_| !local) {
            self.model_view(provider, answer.for_model(), memories, id, out, timing)
                .await
        } else {
            let plan = answer.plan().ok_or_else(|| answer.notice())?;
            timing.compose_ms = self.elapsed(start);
            thinking(out, Stage::Checking).await?;
            let start = self.kernel.uptime_us();
            let view = answer.resolve(plan, id, Provenance::Local).map_err(|_| {
                notice(
                    NoticeReason::InvalidView,
                    "The items could not be shown safely.",
                    false,
                )
            });
            timing.check_ms = self.elapsed(start);
            view
        }?;
        if let Some(recent) = recent {
            let mut last = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
            *last = Some(recent.showing(&view));
        }
        Ok(view)
    }
}

async fn thinking(out: &mpsc::Sender<AgentEvent>, stage: Stage) -> std::result::Result<(), Notice> {
    out.send(AgentEvent::Thinking { stage })
        .await
        .map_err(|_| notice(NoticeReason::Internal, "Request cancelled.", false))
}

fn notice(reason: NoticeReason, detail: &str, can_compose_locally: bool) -> Notice {
    let title = match reason {
        NoticeReason::Memory => "Memory",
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
