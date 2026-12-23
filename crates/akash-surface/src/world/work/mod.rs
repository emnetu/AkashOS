//! The work: files, terminals, changes and pages of a project.
//!
//! A clear place for the area "work". What a project contains comes from [`things_in`].
//! What a person asks for besides that is opened with [`World::open`].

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

#[component]
pub fn Foot() -> impl IntoView {}
