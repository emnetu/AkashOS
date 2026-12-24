//! One stream from the service for everything that changes by itself.
//!
//! A window never has more than one open, however much it shows: Chrome allows six
//! connections to an address and would let everything else wait behind them. When the
//! areas want to hear something else, this one is replaced, and it goes on where the last
//! one stopped.

use std::{cell::Cell, time::Duration};

pub use akash_proto::{StreamEvent, StreamRequest};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use super::{areas, source, state::World};
use crate::live;

/// After a stream broke off, the next attempt waits this long, and longer each time that
/// nothing comes.
const SOON: Duration = Duration::from_millis(500);
const LATE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
pub struct Stream {
    /// Rises when the areas want to hear something else.
    asked: RwSignal<u32>,
    open: StoredValue<Option<AbortController>, LocalStorage>,
    down: RwSignal<bool>,
}

impl Stream {
    pub fn new() -> Self {
        Self {
            asked: RwSignal::new(0),
            open: StoredValue::new_local(None),
            down: RwSignal::new(false),
        }
    }

    /// Whether nothing arrives any more: a stream broke off, and trying again right away
    /// brought nothing either. What changes by itself may be out of date until it is over.
    #[allow(dead_code)]
    pub fn is_down(&self) -> bool {
        self.down.get()
    }

    fn turn(&self, down: bool) {
        if self.down.get_untracked() != down {
            self.down.set(down);
        }
    }

    /// An area calls this when what it `wants` has changed.
    pub fn listen_again(&self) {
        self.asked.update(|asked| *asked += 1);
    }
}

pub fn follow(world: World) {
    let asked = world.stream.asked;
    Effect::new(move |_| {
        asked.track();
        if world.ready.get() {
            listen(world, SOON);
        }
    });
}

fn listen(world: World, patience: Duration) {
    let stream = world.stream;
    if let Some(open) = stream.open.try_update_value(Option::take).flatten() {
        open.abort();
    }
    let mut request = StreamRequest {
        world: !world.sample,
        machine: !world.sample,
        ..Default::default()
    };
    untrack(|| areas::wants(world, &mut request));
    let StreamRequest {
        terminals,
        files,
        world: places,
        runs,
        machine,
        checkpoints,
        memory,
        pulls,
    } = &request;
    let is_quiet = !places && !machine && !checkpoints && !memory && !pulls;
    if terminals.is_empty() && files.is_empty() && runs.is_none() && is_quiet {
        return;
    }
    let Ok(controller) = AbortController::new() else {
        return;
    };
    let signal = controller.signal();
    stream.open.set_value(Some(controller));
    spawn_local(async move {
        let heard = Cell::new(false);
        let ended = live::follow(&request, &signal, |event| {
            if !signal.aborted() {
                heard.set(true);
                stream.turn(false);
                if let StreamEvent::World = event {
                    spawn_local(source::refresh(world));
                }
                areas::hears(world, &event);
            }
        })
        .await;
        if signal.aborted() {
            return;
        }
        if let Err(error) = ended {
            leptos::logging::warn!("The stream broke off: {error}");
        }
        // What has ended said so, and nobody asks for it again. The rest goes on.
        let wait = if heard.get() { SOON } else { patience };
        if !heard.get() && patience > SOON {
            stream.turn(true);
        }
        set_timeout(
            move || {
                if !signal.aborted() {
                    listen(world, (wait * 2).min(LATE));
                }
            },
            wait,
        );
    });
}
