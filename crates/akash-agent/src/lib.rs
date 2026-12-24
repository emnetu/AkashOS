//! Understands a request, chooses cards and fills them with real items.

use std::sync::{Arc, Mutex, PoisonError};

use akash_cards::{MAX_REQUEST, typed_text};
use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::{
    AgentEvent, Ask, AskRequest, Coming, Deed, DrillTarget, Glance, GlanceRequest, Item,
    MemoryAnswer, Notice, NoticeReason, Offer, Provenance, ProviderId, Recall, Room, Sentence,
    Stage, Timing, ViewSpec,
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
use gather::{Answer, Recent, Selection, world::World};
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
        if let Some(offers) = offer::reserved(query, &here) {
            return Ok(Glance {
                seq: request.seq,
                headline: None,
                detail: None,
                hits: vec![],
                suggestions: vec![],
                offers,
                took_us: self.kernel.uptime_us().saturating_sub(start),
            });
        }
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
        // name of a file, but "sleep.ts" is nothing they slept.
        let file = |offer: &Offer| matches!(offer.deed, Deed::OpenFile { .. } | Deed::Find { .. });
        let written = query.split_whitespace().any(offer::is_name);
        let named = || {
            !written && offers.iter().any(file)
                || world.labelled(&intent::words::stem(&query.to_lowercase()))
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

    /// Sends what was found at once, then what a model says about it, then `Done`.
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
        // Nobody waits for a model to see what was found.
        let found = self.found(&request, provider, &mut timing);
        timing.view_ms = self.elapsed(start);
        let (view, telling) = match found {
            Ok(found) => found,
            Err(notice) => {
                timing.total_ms = timing.view_ms;
                if out.send(AgentEvent::Notice { notice }).await.is_ok() {
                    let memory = None;
                    let _ = out.send(AgentEvent::Done { timing, memory }).await;
                }
                return;
            }
        };
        let coming = telling.as_ref().map(|telling| telling.coming);
        if out.send(AgentEvent::View { view, coming }).await.is_err() {
            return;
        }
        let mut memory = None;
        if let Some(telling) = telling {
            let sent_to = Some(telling.coming.provider);
            let since = |start| self.elapsed(start);
            let mut speaker = Speaker::new(&out, telling.coming.room, || since(start));
            let ended = tokio::select! {
                biased;
                _ = out.closed() => return,
                ended = self.tell(telling, &recall.memories, &mut speaker, &mut timing) => ended,
            };
            timing.words_ms = speaker.first_ms;
            if speaker.first_ms.is_some() && !recall.memories.is_empty() {
                memory = Some(MemoryAnswer::Matched {
                    ids: recall.memories.into_iter().map(|m| m.id).collect(),
                    confidence: recall.confidence,
                    sent_to,
                });
            }
            if let Err(notice) = ended
                && out.send(AgentEvent::Notice { notice }).await.is_err()
            {
                return;
            }
        }
        timing.total_ms = self.elapsed(start);
        let _ = out.send(AgentEvent::Done { timing, memory }).await;
    }

    /// What somebody has themselves that can need them today, the most important first of each
    /// kind: mail that waits for a reply, tasks and appointments.
    pub fn waiting(&self, utc_offset_min: i32) -> Result<Vec<Item>> {
        let day = Day {
            now: self.kernel.now_ms(),
            offset: utc_offset_min,
        };
        let world = self.world()?;
        let answer = Answer::read(&world, "What needs me today?", day, None);
        Ok(answer.hits.iter().map(|hit| hit.item.clone()).collect())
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

    /// Finds what was asked for and lays it out, without a model. If one is to say more
    /// about it, this is what it gets.
    fn found(
        &self,
        request: &AskRequest,
        provider: Option<ProviderId>,
        timing: &mut Timing,
    ) -> std::result::Result<(ViewSpec, Option<Telling>), Notice> {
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
        let start = self.kernel.uptime_us();
        let mut entropy = [0; 16];
        self.kernel
            .fill_random(&mut entropy)
            .map_err(|_| notice(NoticeReason::Internal, "Could not create a view id.", false))?;
        let id = format!("v-{:032x}", u128::from_be_bytes(entropy));
        let plan = answer.plan().ok_or_else(|| answer.notice())?;
        timing.compose_ms = self.elapsed(start);
        let start = self.kernel.uptime_us();
        let view = answer.resolve(plan, id, Provenance::Local).map_err(|_| {
            notice(
                NoticeReason::InvalidView,
                "The items could not be shown safely.",
                false,
            )
        })?;
        timing.check_ms = self.elapsed(start);
        if let Some(recent) = Recent::of(&answer) {
            let mut last = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
            *last = Some(recent.showing(&view));
        }
        // With nothing to choose from, a model has nothing to add to "No, you're free."
        let local = request.compose_locally || answer.stays_local();
        let telling = provider.filter(|_| !local).map(|provider| Telling {
            coming: Coming {
                provider,
                room: room(&answer.request),
            },
            selection: answer.for_model(),
            view: view.clone(),
        });
        Ok((view, telling))
    }
}

/// What a model needs to say something about a view that somebody is looking at already.
struct Telling {
    coming: Coming,
    selection: Selection,
    view: ViewSpec,
}

/// Whether looking at it answers the question, or it takes thinking about.
fn room(request: &str) -> Room {
    const THINK: [&str; 16] = [
        "why",
        "how",
        "should",
        "explain",
        "compare",
        "summarise",
        "summarize",
        "summary",
        "write",
        "draft",
        "plan",
        "advise",
        "help",
        "suggest",
        "mean",
        "prepare",
    ];
    let request = request.to_lowercase();
    let mut words = request.split(|c: char| !c.is_alphanumeric());
    let count = |next: Option<&str>| matches!(next, Some("many" | "much" | "long" | "far" | "old"));
    // "How many" is a number, and that stands there.
    while let Some(word) = words.next() {
        if word == "how" && count(words.clone().next()) {
            continue;
        }
        if THINK.contains(&word) {
            return Room::Long;
        }
    }
    Room::Short
}

/// Hands on what a model says, never more than there is room for.
struct Speaker<'a, C> {
    out: &'a mpsc::Sender<AgentEvent>,
    left: usize,
    clock: C,
    /// When the first sentence was on its way.
    first_ms: Option<f64>,
}

impl<'a, C: Fn() -> f64> Speaker<'a, C> {
    fn new(out: &'a mpsc::Sender<AgentEvent>, room: Room, clock: C) -> Self {
        Self {
            out,
            left: room.letters(),
            clock,
            first_ms: None,
        }
    }

    /// `false` when nothing more fits, or nobody listens any more.
    async fn say(&mut self, model: &str, sentence: Sentence) -> bool {
        let Some(left) = self.left.checked_sub(sentence.text.chars().count()) else {
            return false;
        };
        self.left = left;
        self.first_ms.get_or_insert_with(&self.clock);
        let model = model.to_owned();
        let said = AgentEvent::Said { model, sentence };
        self.out.send(said).await.is_ok()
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
        next: None,
    }
}
