//! Asking: from the words somebody typed to an answer that stands in the world.

use std::time::Duration;

use akash_proto::{
    Acted, Ask, Deed, DrillTarget, Item, ItemAction, ItemId, NoticeReason, Offer, ProviderId,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Asks, Body, State, project, rows, said};
use crate::{
    canvas::cards::format::{Clock, capital, typeset},
    live,
    world::{
        areas,
        ask::words::Words,
        state::{Key, New, Place, World},
        system::connect::{self, Composer},
    },
};

/// After this long the person sees where they can cancel the request.
const SOON: Duration = Duration::from_millis(100);
/// Something asked, and where its answer is to stand.
pub struct Question {
    pub id: String,
    pub title: String,
    pub asks: Asks,
    pub about: Option<Key>,
    pub place: Option<Place>,
}

impl Question {
    /// Asks, and opens the answer. What is open already is gone to instead.
    pub fn put(self, world: World) {
        let Self {
            id,
            title,
            asks,
            about,
            place,
        } = self;
        // Someone may have gone on typing by the time the reply comes.
        let typed = matches!(
            &asks, Asks::Service(Ask::Request { request }) if world.asking.sent.asked(request)
        );
        let open = world.loose.with_untracked(|loose| {
            let mut loose = loose.iter();
            loose.find(|it| it.id.with_value(|own| *own == id)).copied()
        });
        if let Some(thing) = open {
            let new = New {
                id,
                title,
                line: String::new(),
                body: thing.body.get_value(),
            };
            world.open(new, None);
            return;
        }
        let coming = world.answers.coming;
        if coming.with_value(|coming| coming.contains(&id)) {
            return;
        }
        let body = world.lasting(|| Body::new(world, asks));
        // A submitted question has a unique number and can wait at the field. A drill
        // or project reading still gets its own place while it is under way.
        let number = typed.then(|| world.asking.sent.start(body));
        if !typed {
            coming.update_value(|coming| coming.push(id.clone()));
        }
        let stand = move || {
            let first = match number {
                Some(number) => world.asking.arrived(number),
                None => {
                    coming.try_update_value(|coming| {
                        let count = coming.len();
                        coming.retain(|other| *other != id);
                        coming.len() < count
                    }) == Some(true)
                }
            };
            if !first {
                return;
            }
            if let Some((question, said)) = body.miss(world) {
                let miss = said.no_needs || body.state.with_untracked(|state| {
                    matches!(state, State::Nothing(notice) if notice.reason == NoticeReason::NothingFound)
                });
                let told = if typed {
                    world.asking.tells(&question, said)
                } else {
                    world.said.set(Some(said));
                    true
                };
                if told || miss {
                    body.state.set(State::Gone);
                    return;
                }
                // A real answer or a retryable error still belongs with its own question.
            }
            let new = New {
                id: id.clone(),
                title: title.clone(),
                line: String::new(),
                body: areas::Body::Answer(body),
            };
            match place {
                Some(place) => world.open_in(place, new, about),
                None => world.open(new, about),
            };
        };
        if let Some(number) = number {
            body.begin(world, false, stand);
            set_timeout(move || world.asking.sent.waiting(number), SOON);
        } else {
            body.begin(world, false, stand.clone());
            set_timeout(stand, SOON);
        }
    }
}

/// Carries out a deed that asks for something or changes an item.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    match deed {
        Deed::Ask { request } => ask(world, request),
        Deed::ShowItem { id } => Question {
            id: format!("item-{id}"),
            title: "Opening\u{2026}".into(),
            asks: Ask::Drill {
                target: DrillTarget::Item { id },
            }
            .into(),
            about: None,
            place: None,
        }
        .put(world),
        Deed::AskProject { project, question } => project::ask(world, project, question),
        Deed::ActOnItem { id, action } => act(world, id, action),
        deed => return Some(deed),
    }
    None
}

/// Every question has an answer of its own, also one that was asked before.
pub fn next(world: World) -> String {
    let number = world.answers.asked.try_update_value(|asked| {
        *asked += 1;
        *asked
    });
    format!("ask-{}", number.unwrap_or_default())
}

/// The answer stands in the project that the question names, or else beside what someone is
/// at.
fn ask(world: World, request: String) {
    let here = world.here();
    let named = world.places.with_untracked(|places| {
        let named = places
            .iter()
            .filter(|place| !place.desk && place.name.with_untracked(|name| names(&request, name)));
        // "akash-kernel" is meant by its own name, and not as "akash".
        named
            .max_by_key(|place| place.name.with_untracked(String::len))
            .copied()
    });
    let named = named.filter(|named| Some(*named) != here);
    Question {
        id: next(world),
        title: capital(&typeset(&request)),
        asks: Ask::Request { request }.into(),
        about: match named {
            Some(_) => None,
            None => world.at.get_untracked().thing,
        },
        place: named.or(here).or_else(|| world.desk()),
    }
    .put(world);
}

/// Whether a question names a project: all the words of its name, one after the other.
fn names(request: &str, name: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (request, name) = (words(request), words(name));
    !name.is_empty() && request.windows(name.len()).any(|words| words == name)
}

/// Whatever is typed can also be asked.
pub fn offer(world: World, words: &Words) -> Option<Offer> {
    if words.is_empty() {
        return None;
    }
    let local = "Answered on this computer, without a model";
    let effect = match connect::composer(world) {
        Composer::Model(provider) => format!(
            "{} gets the question and short extracts from what matches",
            name(provider)
        ),
        Composer::Missing(id) => format!("{} isn't connected. {local}", name(id)),
        Composer::Local => local.into(),
    };
    Some(Offer {
        label: "Ask".into(),
        effect,
        way_back: true,
        deed: Deed::Ask {
            request: words.text.clone(),
        },
    })
}

/// One thing as a line of the asking field: what it is, who it is from, and when. Anybody can
/// write under any name, so a message has its address as well.
pub fn found(item: &Item, clock: Clock) -> Offer {
    let kind = capital(rows::noun(Some(item.kind()), 1));
    let facts = said::facts(item, clock).into_iter().map(|(_, fact)| fact);
    let effect: Vec<String> = std::iter::once(kind).chain(facts).collect();
    Offer {
        label: typeset(&item.title),
        effect: effect.join(" \u{b7} "),
        way_back: true,
        deed: Deed::ShowItem {
            id: item.id.clone(),
        },
    }
}

/// Everything that belongs to one of those lines.
pub fn related(world: World, id: ItemId, title: &str) {
    Question {
        id: format!("with-{id}"),
        title: format!("What goes with {title}"),
        asks: Ask::Drill {
            target: DrillTarget::Related { id },
        }
        .into(),
        about: None,
        place: None,
    }
    .put(world);
}

/// Ticks something off or marks it as read. Every answer that shows it knows at once.
pub fn act(world: World, id: ItemId, action: ItemAction) {
    spawn_local(async move {
        let Acted { item, change } = match live::act(id.clone(), action).await {
            Ok(acted) => acted,
            Err(error) => return world.trouble(error),
        };
        let (what, back) = match action {
            ItemAction::SetDone { done } => (
                if done { "Done" } else { "Not done" },
                ItemAction::SetDone { done: !done },
            ),
            ItemAction::SetRead { read } => (
                if read { "Read" } else { "Unread" },
                ItemAction::SetRead { read: !read },
            ),
        };
        let said = format!("{what}: {}", typeset(&item.title));
        let since_ms = item.updated_ms;
        world.answers.is_now(item, since_ms);
        let back = match change {
            None => Deed::ActOnItem { id, action: back },
            change => Deed::Undo { change },
        };
        world.say(said, Some(back));
    });
}

pub fn name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "Claude",
        ProviderId::Gpt => "GPT",
        ProviderId::Copilot => "Copilot",
    }
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_project_is_named_by_all_its_words() {
        assert!(names("What changed in akash-kernel?", "akash-kernel"));
        assert!(names("is Paper Lanterns broken", "paper-lanterns"));
        assert!(!names("What changed in the kernel?", "akash-kernel"));
        assert!(!names("Which apps are open?", "app"));
        assert!(!names("What needs me?", ""));
    }
}
