//! AkashOS itself: settings, connections, the first start, the machine, and recovery.
//!
//! The settings are sentences. What someone asks for ([asked]) and what they choose on the
//! page ([settings]) are changed and saved in one place ([saving]).

mod asked;
mod changes;
mod list;
mod page;
mod past;
mod row;
mod saving;
mod sentences;
mod settings;
mod undo;

use akash_proto::{Deed, Offer};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Pressed, Words},
    state::{Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use saving::Saving;
use undo::Which;

#[derive(Clone)]
pub enum Body {
    Settings,
    Changes,
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Settings => Size { w: 440.0, h: 0.0 },
            Self::Changes => Size { w: 440.0, h: 560.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Self::Settings => settings::draw(world, thing),
            Self::Changes => changes::draw(world, thing),
        }
    }
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    match deed {
        Deed::Set { to, .. } => Saving::of(world).wish(to),
        Deed::ShowSettings { about } => settings::open(world, about),
        Deed::ShowHistory => changes::open(world),
        Deed::Undo { change } => {
            Saving::of(world).undo(change.map_or(Which::Newest, Which::Change));
        }
        deed => return Some(deed),
    }
    None
}

pub fn wants(_world: World, _request: &mut StreamRequest) {}

pub fn hears(_world: World, _event: &StreamEvent) {}

/// The keys that work anywhere, for the page about keys: `("Ctrl P", "Find a file")`.
pub const KEYS: &[(&str, &str)] = &[
    ("Ctrl ,", "Settings, and back"),
    ("Alt H", "What changed, and back"),
    ("Alt Shift Z", "Bring back what was undone"),
];

/// Whether this area took the key.
pub fn press(world: World, key: &Pressed) -> bool {
    let event = key.event;
    let alt = event.alt_key() && !event.ctrl_key() && !event.meta_key();
    let alt_shift_z = alt && event.shift_key() && event.key().eq_ignore_ascii_case("z");
    if key.ctrl(",") {
        settings::turn(world);
    } else if alt && !event.shift_key() && event.key().eq_ignore_ascii_case("h") {
        changes::turn(world);
    } else if alt_shift_z || (!key.writing && key.ctrl_shift("z")) {
        // Held down, it would bring back everything there is.
        if !event.repeat() {
            Saving::of(world).undo(Which::Undone);
        }
    } else {
        return false;
    }
    true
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
        .collect()
}

#[component]
pub fn Rail() -> impl IntoView {}

#[component]
pub fn Foot() -> impl IntoView {}

#[component]
pub fn Load() -> impl IntoView {
    let world = World::expect();
    view! {
        <button class="w-system-open" on:click=move |_| settings::turn(world)>
            "Settings "
            <kbd>"Ctrl ,"</kbd>
        </button>
        <button class="w-system-open" on:click=move |_| changes::turn(world)>
            "What changed "
            <kbd>"Alt H"</kbd>
        </button>
    }
}
