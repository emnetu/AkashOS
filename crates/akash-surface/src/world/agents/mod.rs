//! Agents: starting one, following it, its questions, and what it changed.
//!
//! A clear place for the area "agents". A question of an agent is a
//! [`Need`](akash_proto::Need) of its place. The frame shows it and counts it, so nothing
//! has to be done here for the flag.

use akash_proto::Deed;
use akash_space::Size;
use leptos::prelude::*;

use super::{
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

pub fn things_in(_world: World, _place: Place) -> Vec<New> {
    Vec::new()
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(_world: World, deed: Deed) -> Option<Deed> {
    Some(deed)
}

pub fn wants(_world: World, _request: &mut StreamRequest) {}

pub fn hears(_world: World, _event: &StreamEvent) {}

/// "4 agents", when there are any.
#[component]
pub fn Rail() -> impl IntoView {}
