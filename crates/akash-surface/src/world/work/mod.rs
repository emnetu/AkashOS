//! The work: files, terminals, changes and pages of a project.
//!
//! A clear place for the area "work". What a project contains comes from [`things_in`].
//! What a person asks for besides that is opened with [`World::open`].

use akash_proto::{Deed, Offer};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Found, Pressed, Words},
    state::{New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
};

#[derive(Clone)]
pub enum Body {}

impl Body {
    pub fn size(&self) -> Size {
        match *self {}
    }

    pub fn draw(self, _world: World, _thing: Thing) -> AnyView {
        match self {}
    }
}

/// What stands in a project, the work itself first.
pub fn things_in(_world: World, _place: Place) -> Vec<New> {
    Vec::new()
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(_world: World, deed: Deed) -> Option<Deed> {
    Some(deed)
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
pub fn offers(_world: World, _words: &Words) -> Vec<Offer> {
    Vec::new()
}

/// Files and lines that match the words.
pub fn found(_world: World) -> Option<Found> {
    None
}

pub fn open_found(_world: World, _row: usize) {}

#[component]
pub fn Foot() -> impl IntoView {}
