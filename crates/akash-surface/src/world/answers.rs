//! Answers from the card library.

use akash_space::Size;
use leptos::prelude::*;

use super::state::{Thing, World};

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
