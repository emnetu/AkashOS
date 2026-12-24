//! What was asked stays in sight. The words stand in the field until their answer has its
//! place, and in that same frame they stand above it. Nothing crosses the window in between:
//! what lies there is what somebody is about to read.

use std::time::Duration;

use leptos::{prelude::*, task::tick};
use wasm_bindgen_futures::spawn_local;
use web_sys::Element;

use super::Asking;
use crate::world::state::Thing;

/// An answer has its place long before that. If there is none, the field is free again.
const GIVES_UP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub struct Sent {
    pub waits: RwSignal<bool>,
    /// How often something was sent.
    count: StoredValue<u32>,
}

impl Sent {
    pub fn new() -> Self {
        Self {
            waits: RwSignal::new(false),
            count: StoredValue::new(0),
        }
    }
}

impl Asking {
    /// The words are on their way to whoever answers. They still stand in the field, and
    /// everything that was above them is gone.
    pub(super) fn send(&self) {
        let (asking, sent) = (*self, self.sent);
        sent.waits.set(true);
        self.open.set(false);
        sent.count.update_value(|count| *count += 1);
        let count = sent.count.get_value();
        set_timeout(
            move || {
                if sent.waits.get_untracked() && sent.count.get_value() == count {
                    asking.close();
                }
            },
            GIVES_UP,
        );
    }

    /// Something has just got its place. If it says what stands in the field, the words go on
    /// there.
    pub fn answered(&self, thing: Thing) {
        if !self.sent.waits.get_untracked() {
            return;
        }
        let (asking, count) = (*self, self.sent.count.get_value());
        spawn_local(async move {
            // By then the page has it as well.
            tick().await;
            let line = document()
                .get_element_by_id(&format!("thing-{}", thing.key))
                .and_then(|answer| answer.query_selector("[data-asked]").ok().flatten());
            let words = asking.text.get_untracked();
            let is_said = |line: &Element| {
                let said = line.text_content();
                said.is_some_and(|said| said.trim() == words.trim())
            };
            if let Some(line) = line.filter(is_said) {
                asking.hands_over(line, count);
            }
        });
    }

    /// The field is free in the frame in which the words can be read above the answer: never
    /// twice, and never nowhere. An answer beside the window comes into sight first.
    fn hands_over(self, line: Element, count: u32) {
        let sent = self.sent;
        if !sent.waits.get_untracked() || sent.count.get_value() != count {
            return;
        }
        if is_in_window(&line) {
            self.close();
        } else {
            request_animation_frame(move || self.hands_over(line, count));
        }
    }
}

fn is_in_window(line: &Element) -> bool {
    let at = line.get_bounding_client_rect();
    let within = |start: f64, length: i32| (0.0..f64::from(length)).contains(&start);
    document().document_element().is_some_and(|page| {
        within(at.x(), page.client_width()) && within(at.y(), page.client_height())
    })
}
