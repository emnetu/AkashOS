//! Answers from the card library.

use akash_proto::{Deed, Offer, WhyNot};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::Words,
    state::{Thing, World},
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

/// Asking what was typed. There is no answer yet, and `Enter` says so.
pub fn offer(world: World, words: &Words) -> Option<Offer> {
    let asks = words.text.contains(' ') && world.asking.meant.offers(None).is_empty();
    asks.then(|| Offer {
        label: "Ask".into(),
        effect: "This window can't answer questions yet".into(),
        way_back: true,
        deed: Deed::NotPossible {
            what: "answer questions in this window".into(),
            why: WhyNot::Yet,
        },
    })
}
