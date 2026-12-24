//! What was asked stays where it was written. The words stand in the field from `Enter` on,
//! and go on standing there for as long as somebody is at their answer. The answer opens above
//! and doesn't say them again, so they are neither wiped nor brought back.
//!
//! What somebody writes comes first. No answer, however late, takes a draft or the caret away.

use std::time::Duration;

use akash_proto::{Deed, Offer};
use leptos::prelude::*;

use super::Asking;
use crate::world::{
    answers::Body,
    areas,
    deeds::Said,
    state::{Thing, World},
};

/// If nothing picked up the question, the words are a draft again.
const GIVES_UP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub struct Sent {
    /// The words in the field are on their way to whoever answers.
    pub waits: RwSignal<bool>,
    /// What stands above the field because nothing answers them.
    pub missed: RwSignal<Option<Said>>,
    /// The line that sent them, to be taken once more.
    pub(super) line: StoredValue<Option<Offer>>,
    /// How often something was sent.
    count: StoredValue<u32>,
    /// A typed question has no place in the world until it actually has an answer.
    pending: StoredValue<Option<Body>>,
    /// Which submission has been waiting long enough to offer Cancel.
    slow: RwSignal<Option<u32>>,
}

impl Sent {
    pub fn new() -> Self {
        Self {
            waits: RwSignal::new(false),
            missed: RwSignal::new(None),
            line: StoredValue::new(None),
            count: StoredValue::new(0),
            pending: StoredValue::new(None),
            slow: RwSignal::new(None),
        }
    }

    pub fn start(&self, body: Body) -> u32 {
        self.pending.set_value(Some(body));
        self.count.get_value()
    }

    pub fn waiting(&self, number: u32) {
        if self.count.try_get_value() == Some(number) && self.pending.with_value(Option::is_some) {
            self.slow.set(Some(number));
        }
    }

    fn take(&self, number: u32) -> Option<Body> {
        if self.count.try_get_value() != Some(number) {
            return None;
        }
        let body = self.pending.try_update_value(Option::take)??;
        self.slow.set(None);
        Some(body)
    }

    fn cancel(&self, number: u32) -> bool {
        let Some(body) = self.take(number) else {
            return false;
        };
        body.stop();
        true
    }

    /// Whether the words stand there as they were sent, and nobody has touched them since.
    pub(super) fn rests(&self) -> bool {
        self.waits.get_untracked() || self.missed.with_untracked(Option::is_some)
    }

    /// Whether this is what the words in the field asked. The chosen line can say it in other
    /// words than those that were typed.
    pub fn asked(&self, question: &str) -> bool {
        self.line
            .with_value(|line| match line.as_ref().map(|line| &line.deed) {
                Some(
                    Deed::Ask { request: asked }
                    | Deed::AskProject {
                        question: asked, ..
                    },
                ) => asked == question,
                _ => false,
            })
    }
}

impl Asking {
    /// The words are on their way. They stay in the field with the caret, and only what was
    /// above them goes.
    pub(super) fn send(&self) {
        let sent = self.sent;
        sent.cancel(sent.count.get_value());
        sent.missed.set(None);
        sent.waits.set(true);
        self.open.set(false);
        sent.count.update_value(|count| *count += 1);
        let count = sent.count.get_value();
        set_timeout(
            move || {
                if sent.waits.get_untracked()
                    && sent.count.get_value() == count
                    && sent.pending.with_value(Option::is_none)
                {
                    sent.waits.set(false);
                }
            },
            GIVES_UP,
        );
    }

    /// A draft may be ahead of a successful answer. Cancelling, dismissing the field
    /// or sending another question retires this submission.
    pub fn arrived(&self, number: u32) -> bool {
        self.sent.take(number).is_some()
            && (self.sent.waits.get_untracked()
                || self.open.get_untracked()
                || !self.text.with_untracked(String::is_empty))
    }

    pub fn waiting(&self) -> Option<u32> {
        self.sent.slow.get().filter(|_| self.sent.waits.get())
    }

    pub fn cancel(&self, world: World, number: u32) {
        if self.sent.waits.get_untracked() && self.sent.cancel(number) {
            self.end(world);
        }
    }

    /// An answer has just got its place. If the words in the field are what it answers, they
    /// are its question from now on, and no draft. An answer to something asked earlier leaves
    /// them alone.
    pub fn answered(&self, thing: Thing) {
        if !self.open.get_untracked() && areas::asks(thing).is_some_and(|it| self.sent.asked(&it)) {
            self.close();
        }
    }

    /// The question of the answer somebody is at. It stands in the field until something else
    /// is written there.
    pub fn question(&self, world: World) -> Option<String> {
        if self.open.get() || !self.text.with(String::is_empty) {
            return None;
        }
        areas::asks(world.thing(world.at.get().thing?)?)
    }

    /// Whether the field shows the question of this answer, which then doesn't say it too.
    pub fn shows(&self, world: World, thing: Thing) -> bool {
        if world.at.get().thing != Some(thing.key) {
            return false;
        }
        areas::asks(thing).is_some_and(|asked| {
            let text = self.text.get();
            match text.is_empty() {
                true => !self.open.get(),
                false => text == asked && self.given.get() == asked,
            }
        })
    }

    /// Whether somebody writes the next thing already when what they asked for last opens. What
    /// comes from the service is never there at once.
    pub fn is_ahead_of(&self, thing: Thing) -> bool {
        let comes_late = || matches!(thing.body.get_value(), areas::Body::Answer(_));
        self.open.get_untracked() && comes_late()
    }

    /// Nothing answers this question. A line above the field says so and where was looked,
    /// with at most one thing to press. Nothing else moves, and the words are still there to
    /// be changed. `false` if somebody writes something else by now, who then
    /// doesn't hear of it here.
    pub fn tells(&self, question: &str, said: Said) -> bool {
        let stands = !self.open.get_untracked() && self.sent.asked(question);
        if stands {
            // Enter must neither repeat a miss nor choose the suggestion beside it.
            if !said.wrong {
                self.given.set(self.text.get_untracked());
                self.sent.line.set_value(None);
            }
            self.sent.waits.set(false);
            self.sent.missed.set(Some(said));
        }
        stands
    }

    /// A retry keeps its question. A new action gets the field for its own words.
    pub fn goes_further(&self) {
        // Giving focus back to the caller can already have hidden the line. What was
        // sent is still a question, unless somebody has started writing again.
        let given = self.given.get_untracked();
        if !self.open.get_untracked() && !given.is_empty() && self.text.get_untracked() == given {
            self.close();
        } else if self.sent.missed.with_untracked(Option::is_some) {
            self.send();
        }
    }
}
