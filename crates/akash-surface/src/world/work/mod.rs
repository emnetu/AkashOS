//! The work: files, terminals, changes and pages of a project.
//!
//! A clear place for the area "work". What a project contains comes from [`things_in`].
//! What a person asks for besides that is opened with [`World::open`].

mod page;

use akash_proto::{Deed, Offer};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Found, Pressed, Words},
    state::{New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
};

#[derive(Clone)]
pub enum Body {
    Page(page::Page),
}

impl Body {
    pub fn size(&self) -> Size {
        match self {
            Self::Page(_) => page::SIZE,
        }
    }

    pub fn draw(self, _world: World, thing: Thing) -> AnyView {
        match self {
            Self::Page(page) => page::draw(page, thing),
        }
    }
}

/// What stands in a project, the work itself first.
pub fn things_in(world: World, place: Place) -> Vec<New> {
    if place.project.with_untracked(Option::is_none) {
        return Vec::new();
    }
    vec![page::thing(world, place)]
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    page::run(world, deed)
}

pub fn wants(_world: World, _request: &mut StreamRequest) {}

pub fn hears(_world: World, _event: &StreamEvent) {}

/// The keys that work anywhere, for the page about keys: `("Ctrl P", "Find a file")`.
pub const KEYS: &[(&str, &str)] = &[];

/// Whether this area took the key.
pub fn press(_world: World, _key: &Pressed) -> bool {
    false
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    if world
        .here()
        .is_some_and(|place| place.project.with(Option::is_some))
    {
        return page::offer(words).into_iter().collect();
    }
    Vec::new()
}

/// Files and lines that match the words.
pub fn found(_world: World) -> Option<Found> {
    None
}

pub fn open_found(_world: World, _row: usize) {}

#[component]
pub fn Foot() -> impl IntoView {}
