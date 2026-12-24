//! The person's own list. Only the service keeps memories and decides which can be used.

mod citation;
mod files;
mod input;
mod page;

pub(super) use citation::{came, cited};
pub(super) use input::{Edit, context, listen};
pub use page::SettingLine;

use std::sync::Arc;

use akash_proto::{
    ConfirmForget, Deed, Forget, MemoryConsent, MemoryId, MemoryScope, MemoryStatus, Offer,
    Remember, Remembered,
};
use akash_space::Size;
use leptos::{prelude::*, task::spawn_local};

use super::{
    agents,
    areas::{self, Words},
    state::{New, Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use crate::live;

const TITLE: &str = "What do you remember?";
const PAGE: &str = "memories";

fn count(n: usize) -> String {
    match n {
        1 => "1 memory".into(),
        _ => format!("{n} memories"),
    }
}

#[derive(Clone, Copy)]
pub struct Body;

impl Body {
    pub fn size(&self) -> Size {
        Size { w: 440.0, h: 0.0 }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        page::draw(Book::of(world), thing)
    }
}

#[derive(Clone, Default, PartialEq)]
struct Filter {
    words: String,
    cited: Vec<MemoryId>,
}

#[derive(Clone, Copy, PartialEq)]
enum Transfer {
    Export,
    Import,
}

#[derive(Clone, Default)]
struct Draft {
    /// Import asks before the window even opens a file.
    fact: Option<Remember>,
    resume: Option<bool>,
}

#[derive(Clone)]
enum Pending {
    Focus(Transfer),
    Consent(Draft),
    Preview(Arc<files::Preview>),
}

/// Only enabling memory for an import returns to its button. Pausing ends that
/// request, so forgetting the remaining memories won't ask to import again.
fn after_consent(enabled: bool, pending: Option<&Pending>) -> Option<Pending> {
    if !enabled {
        return None;
    }
    match pending {
        Some(Pending::Consent(Draft { fact: None, .. }) | Pending::Focus(Transfer::Import)) => {
            Some(Pending::Focus(Transfer::Import))
        }
        _ => None,
    }
}

fn paused(status: &MemoryStatus) -> bool {
    matches!(
        status.offer.as_ref().map(|offer| &offer.deed),
        Some(Deed::ForgetMemories {
            target: Forget::All,
            ..
        })
    )
}

#[derive(Clone, Copy)]
struct Book {
    world: World,
    filter: RwSignal<Filter>,
    /// Only until the person answers the one question or closes the page.
    pending: RwSignal<Option<Pending>>,
    citations: StoredValue<citation::Waiting>,
    asked: StoredValue<bool>,
    saving: RwSignal<bool>,
    changes: RwSignal<u32>,
}

pub(super) fn is_writing(world: World) -> bool {
    Book::of(world).saving.get_untracked()
}

impl Book {
    fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let book = Self {
                    world,
                    filter: RwSignal::default(),
                    pending: RwSignal::new(None),
                    citations: StoredValue::new(Default::default()),
                    asked: StoredValue::new(false),
                    saving: RwSignal::new(false),
                    changes: RwSignal::new(0),
                };
                provide_context(book);
                book
            })
        })
    }

    fn page(self) -> Option<Thing> {
        self.world.loose.with_untracked(|all| {
            all.iter()
                .find(|thing| thing.id.with_value(|id| id == PAGE))
                .copied()
        })
    }

    fn open(self, filter: Filter, pending: Option<Pending>) {
        // Going back to a page in another project would scope the next ask there.
        let world = self.world;
        let here = world.here().or_else(|| world.desk()).map(|place| place.key);
        if let Some(elsewhere) = self.page().filter(|thing| thing.place != here) {
            world.close(elsewhere);
        }
        self.filter.set(filter);
        self.pending.set(pending);
        let new = New {
            id: PAGE.into(),
            title: TITLE.into(),
            line: String::new(),
            body: areas::Body::Memory(Body),
        };
        world.open(new, None);
    }

    fn changed(self) {
        self.changes.update(|n| *n = n.wrapping_add(1));
    }

    fn receipt(self, message: &str, undo: u64) {
        self.changed();
        self.world
            .say(message, Some(Deed::Undo { change: Some(undo) }));
    }

    fn write(self, work: impl Future<Output = Result<(), live::Refused>> + 'static) {
        if self.saving.get_untracked() {
            return self.world.trouble("Wait for the last change to finish.");
        }
        self.saving.set(true);
        spawn_local(async move {
            if let Err(error) = work.await {
                self.world.trouble(error.message);
                if matches!(error.status, Some(404 | 409)) {
                    self.changed();
                }
            }
            self.saving.set(false);
        });
    }

    fn request(self, fact: Remember) {
        if !akash_cards::typed_text(&fact.sentence, 280) {
            return self
                .world
                .trouble("Use one plain sentence of up to 280 characters.");
        }
        self.write(self.remember(fact));
    }

    async fn remember(self, fact: Remember) -> Result<(), live::Refused> {
        let status: MemoryStatus =
            live::post("/api/memory/status", &serde_json::json!({}), None).await?;
        if status.enabled {
            return self.save(fact).await;
        }
        let resume = paused(&status).then_some(status.automatic);
        self.open(
            Filter::default(),
            Some(Pending::Consent(Draft {
                fact: Some(fact),
                resume,
            })),
        );
        Ok(())
    }

    async fn save(self, fact: Remember) -> Result<(), live::Refused> {
        let saved: Remembered = live::post("/api/memory/remember", &fact, None).await?;
        self.receipt(&saved.message, saved.undo);
        Ok(())
    }

    /// Only for the page, which says before what this means.
    fn enable(self, automatic: bool) {
        let Draft { fact, resume } = match self.pending.get_untracked() {
            Some(Pending::Consent(draft)) => draft,
            _ => Draft::default(),
        };
        self.consent(true, resume.unwrap_or(automatic), fact);
    }

    fn consent(self, enabled: bool, automatic: bool, pending: Option<Remember>) {
        self.write(async move {
            let choice = MemoryConsent { enabled, automatic };
            let status: MemoryStatus = live::post("/api/memory/consent", &choice, None).await?;
            let how = if enabled {
                "Open your memories and press Pause memory."
            } else {
                "Open your memories and turn memory on again."
            };
            let ordered = agents::undo_elsewhere_first(self.world, how);
            self.pending
                .update(|at| *at = after_consent(status.enabled, at.as_ref()));
            self.changed();
            self.world.say(status.message, None);
            if let Some(fact) = pending {
                // This save has its own History entry, newer than the consent.
                ordered.await;
                self.save(fact).await?;
            } else {
                spawn_local(ordered);
            }
            Ok(())
        });
    }

    fn forget(self, target: Forget, seen: String) {
        self.write(async move {
            let message = match target {
                Forget::One(_) => "That memory is gone for good.",
                Forget::All => "All memories are gone for good.",
            };
            live::post::<()>("/api/memory/forget", &ConfirmForget { target, seen }, None).await?;
            agents::undo_elsewhere(self.world, "Forgotten memories can't be brought back.");
            // The paused list can also be opened through Import or Export. Once
            // emptied, it should not repeat the command that opened it.
            if self
                .pending
                .with_untracked(|at| matches!(at, Some(Pending::Focus(_))))
            {
                self.pending.set(None);
            }
            self.changed();
            self.world.say(message, None);
            Ok(())
        });
    }
}

fn place(world: World, scope: &MemoryScope) -> String {
    let MemoryScope::Project(id) = scope else {
        return "All projects".into();
    };
    world.places.with(|places| {
        places
            .iter()
            .find(|p| p.id.with_value(|own| own == id))
            .map_or_else(|| format!("Closed project ({})", id.0), |p| p.called())
    })
}

pub fn offers(world: World, words: &Words) -> Option<Offer> {
    if world.sample || words.is_empty() {
        return None;
    }
    if let Some(sentence) = input::sentence(&words.text) {
        return Some(Offer {
            label: "Remember this".into(),
            effect: place(world, &input::scope(world)),
            way_back: true,
            deed: Deed::Remember {
                sentence: sentence.into(),
            },
        });
    }
    let name = words.after(&["show", "open"]);
    (name.fit("Memories") || name.are("Memory") || words.are(TITLE)).then(|| Offer {
        label: TITLE.into(),
        effect: "See, correct or forget your memories".into(),
        way_back: true,
        deed: Deed::ShowMemories {
            words: String::new(),
        },
    })
}

pub fn run(world: World, deed: Deed) -> Option<Deed> {
    match deed {
        Deed::ShowMemories { words } => {
            Book::of(world).open(
                Filter {
                    words,
                    ..Filter::default()
                },
                None,
            );
        }
        Deed::ShowMemoryExport => {
            Book::of(world).open(Filter::default(), Some(Pending::Focus(Transfer::Export)));
        }
        Deed::ShowMemoryImport => {
            Book::of(world).open(Filter::default(), Some(Pending::Focus(Transfer::Import)));
        }
        Deed::Remember { sentence } => input::remember(world, sentence),
        Deed::EnableMemory => {
            let book = Book::of(world);
            book.open(Filter::default(), book.pending.get_untracked());
        }
        Deed::ForgetMemories { target, seen } => Book::of(world).forget(target, seen),
        _ => return Some(deed),
    }
    None
}

pub fn follow(world: World) {
    Book::of(world).changed();
}

pub fn wants(world: World, request: &mut StreamRequest) {
    request.memory = !world.sample;
}

pub fn hears(world: World, event: &StreamEvent) {
    if let StreamEvent::Memory { receipt } = event {
        Book::of(world).receipt(&receipt.message, receipt.undo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_consent_for_import_returns_to_the_picker_button() {
        let first = Pending::Focus(Transfer::Import);
        let resume = Pending::Consent(Draft {
            fact: None,
            resume: Some(false),
        });
        for request in [first, resume] {
            let next = after_consent(true, Some(&request));
            assert!(matches!(next, Some(Pending::Focus(Transfer::Import))));
            assert!(after_consent(false, next.as_ref()).is_none());
        }
        assert!(after_consent(true, None).is_none());
        let export = Pending::Focus(Transfer::Export);
        assert!(after_consent(true, Some(&export)).is_none());
    }
}
