//! AkashOS itself: settings, connections, the first start, the machine, and recovery.
//!
//! A clear place for the area "system". Everything it can stand in the world is a
//! [`Body`]. Open one with [`World::open`], and the frame does the rest.

use akash_proto::{Deed, Offer};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Pressed, Words},
    state::{Thing, World},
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

#[component]
pub fn Rail() -> impl IntoView {}

#[component]
pub fn Foot() -> impl IntoView {}

#[component]
pub fn Load() -> impl IntoView {}
