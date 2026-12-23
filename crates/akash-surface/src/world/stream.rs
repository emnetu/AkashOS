//! One stream from the service for everything that changes by itself.
//!
//! A window never has more than one open, however much it shows: Chrome allows six
//! connections to an address and would let everything else wait behind them. When the
//! areas want to hear something else, this one is replaced, and it goes on where the last
//! one stopped.

use leptos::prelude::*;

use super::state::World;

/// What this window wants to hear. The service's contract for it is on its way.
#[derive(Default)]
pub struct StreamRequest {}

/// One line of the stream.
pub enum StreamEvent {}

#[derive(Clone, Copy)]
pub struct Stream {
    /// Rises when the areas want to hear something else.
    asked: RwSignal<u32>,
}

impl Stream {
    pub fn new() -> Self {
        Self {
            asked: RwSignal::new(0),
        }
    }

    /// An area calls this when something it wants to hear has changed.
    pub fn listen_again(&self) {
        self.asked.update(|asked| *asked += 1);
    }
}

pub fn follow(_world: World) {}
