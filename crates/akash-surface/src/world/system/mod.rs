//! AkashOS itself: settings, connections, the first start, the machine, and recovery.
//!
//! A clear place for the area "system". Everything it can stand in the world is a
//! [`Body`]. Open one with [`World::open`], and the frame does the rest.

use akash_proto::Deed;
use akash_space::Size;
use leptos::prelude::*;

use super::{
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

#[component]
pub fn Rail() -> impl IntoView {}

#[component]
pub fn Foot() -> impl IntoView {}

#[component]
pub fn Load() -> impl IntoView {}
