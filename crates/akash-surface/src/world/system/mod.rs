//! AkashOS itself: settings, connections, the first start, the machine, and recovery.
//!
//! The settings are sentences. What someone asks for ([asked]) and what they choose on the
//! page ([settings]) are changed and saved in one place ([saving]).

mod asked;
pub(super) mod connect;
mod row;
mod saving;
mod sentences;
mod settings;

use akash_proto::{Deed, Offer, ProviderId};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Pressed, Words},
    state::{Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use saving::Saving;

#[derive(Clone)]
pub enum Body {
    Settings,
    Connect(ProviderId),
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Settings => Size { w: 440.0, h: 0.0 },
            Self::Connect(_) => Size { w: 410.0, h: 0.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Self::Settings => settings::draw(world, thing),
            Self::Connect(id) => connect::draw(world, id),
        }
    }
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    match deed {
        Deed::Set { to, .. } => Saving::of(world).wish(to),
        Deed::ShowSettings { about } => settings::open(world, about),
        Deed::Connect { provider } => connect::open(world, provider),
        Deed::Disconnect { provider } => connect::remove(world, provider),
        Deed::Undo {
            change: Some(change),
        } => Saving::of(world).undo(change),
        deed => return Some(deed),
    }
    None
}

pub fn wants(_world: World, _request: &mut StreamRequest) {}

pub fn hears(_world: World, _event: &StreamEvent) {}

/// The keys that work anywhere, for the page about keys: `("Ctrl P", "Find a file")`.
pub const KEYS: &[(&str, &str)] = &[("Ctrl ,", "Settings, and back")];

/// Whether this area took the key.
pub fn press(world: World, key: &Pressed) -> bool {
    let is_ours = key.ctrl(",");
    if is_ours {
        settings::turn(world);
    }
    is_ours
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    let at_code = settings::is_at_code(world);
    let last = Saving::of(world).last_number();
    let now = world.shell.settings.get();
    let providers = world.shell.providers.get();
    asked::asked(&words.text, &now, at_code, last)
        .into_iter()
        .map(|meant| asked::offer(meant, &now, &providers))
        .chain(connect::offers(words, &providers))
        .collect()
}

#[component]
pub fn Rail() -> impl IntoView {}

#[component]
pub fn Foot() -> impl IntoView {
    World::expect().sample.then(|| {
        view! {
            <a class="link" href="#next">"Leave samples"</a>
        }
    })
}

#[component]
pub fn Load() -> impl IntoView {
    let world = World::expect();
    connect::follow(world);
    view! {
        <button class="w-system-open" on:click=move |_| settings::turn(world)>
            "Settings "
            <kbd>"Ctrl ,"</kbd>
        </button>
    }
}
