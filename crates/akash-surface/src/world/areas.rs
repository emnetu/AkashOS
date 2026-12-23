//! The three areas that stand on the frame, and the one file that knows all of them.
//!
//! An area is a folder with a [`Body`] of its own, which is everything it can stand in the
//! world, and a few functions. The frame calls them here and nowhere else, so people can
//! work in different areas without touching the same file.

use akash_proto::Deed;
use akash_space::Size;
use leptos::prelude::*;

use super::{
    agents, answers, sample,
    state::{New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
    system, work,
};

/// What a thing contains.
#[derive(Clone)]
pub enum Body {
    System(system::Body),
    Agents(agents::Body),
    Work(work::Body),
    Answer(answers::Body),
    Sample(sample::Body),
}

impl Body {
    /// How large the contents want to be. A height of 0 means as tall as they turn out.
    pub fn size(&self) -> Size {
        match self {
            Body::System(body) => body.size(),
            Body::Agents(body) => body.size(),
            Body::Work(body) => body.size(),
            Body::Answer(body) => body.size(),
            Body::Sample(body) => body.size(),
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Body::System(body) => body.draw(world, thing),
            Body::Agents(body) => body.draw(world, thing),
            Body::Work(body) => body.draw(world, thing),
            Body::Answer(body) => body.draw(world, thing),
            Body::Sample(body) => body.draw(world, thing),
        }
    }
}

/// What stands in a project. The first is the work itself, the next two stand beside it,
/// and the rest wait underneath. Asked once, when somebody comes near for the first time.
/// More can be added later with [`World::furnish`].
pub fn things_in(world: World, place: Place) -> Vec<New> {
    let mut things = work::things_in(world, place);
    things.extend(agents::things_in(world, place));
    things
}

/// Carries out a deed that belongs to an area. Gives it back if none of them knows it.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    system::run(world, deed)
        .and_then(|deed| agents::run(world, deed))
        .and_then(|deed| work::run(world, deed))
}

/// What the areas want to hear from the window's one stream.
pub fn wants(world: World, request: &mut StreamRequest) {
    system::wants(world, request);
    agents::wants(world, request);
    work::wants(world, request);
}

pub fn hears(world: World, event: &StreamEvent) {
    system::hears(world, event);
    agents::hears(world, event);
    work::hears(world, event);
}

/// The right end of the line at the top: what goes on, in a few words.
#[component]
pub fn Rail() -> impl IntoView {
    view! {
        <agents::Rail />
        <system::Rail />
    }
}

/// The two ends of the line at the bottom: what one often reaches for.
#[component]
pub fn FootLeft() -> impl IntoView {
    view! {
        <work::Foot />
        <system::Foot />
    }
}

#[component]
pub fn FootRight() -> impl IntoView {
    view! { <system::Load /> }
}
