//! What was asked stays in sight. The words stand in the field until their answer has its
//! place, and then the line goes there itself, so nobody sees a question vanish and come back.
//!
//! The end of its way is wherever the answer is in that very frame. A flight or a hand can
//! move the world meanwhile, and the line still arrives.

use std::time::Duration;

use akash_space::{Point, settling};
use leptos::{html, prelude::*, task::tick};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlElement, HtmlInputElement};

use super::Asking;
use crate::world::state::{Thing, World};

const LASTS_MS: f64 = 240.0;
const FRAME_MS: f64 = 1000.0 / 60.0;
/// An answer has its place long before that. If there is none, the field is free again.
const GIVES_UP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub struct Sent {
    pub waits: RwSignal<bool>,
    /// How often something was sent.
    count: StoredValue<u32>,
    goes: RwSignal<Option<Goes>>,
    way: StoredValue<Option<Way>, LocalStorage>,
    line: NodeRef<html::Span>,
}

/// The line as it sets off.
#[derive(Clone, PartialEq)]
struct Goes {
    words: String,
    from: Point,
    width: i32,
}

#[derive(Clone)]
struct Way {
    /// The answer it belongs to. It hides its own line until this one has arrived.
    answer: Element,
    from: Point,
    since: Option<f64>,
}

impl Sent {
    pub fn new() -> Self {
        Self {
            waits: RwSignal::new(false),
            count: StoredValue::new(0),
            goes: RwSignal::new(None),
            way: StoredValue::new_local(None),
            line: NodeRef::new(),
        }
    }

    /// It is there at once. Whoever does something else doesn't wait for it.
    pub fn arrive(self) {
        if let Some(way) = self.way.try_update_value(Option::take).flatten() {
            let _ = way.answer.remove_attribute("data-comes");
            self.goes.set(None);
        }
    }

    fn step(self) {
        let Some(way) = self.way.get_value() else {
            return;
        };
        let now = now();
        let since = way.since.unwrap_or(now);
        let share = ((now - since + FRAME_MS) / LASTS_MS).min(1.0);
        let rests = rests(&way.answer).filter(|rests| rests.is_connected());
        let (Some(line), Some(rests)) = (self.line.get_untracked(), rests) else {
            return self.arrive();
        };
        if share >= 1.0 {
            return self.arrive();
        }
        let eased = settling(share);
        let to = rests.get_bounding_client_rect();
        let scale = to.width() / f64::from(rests.offset_width().max(1));
        let between = |from: f64, to: f64| from + (to - from) * eased;
        let _ = HtmlElement::style(&line).set_property(
            "transform",
            &format!(
                "translate({:.2}px,{:.2}px) scale({:.4})",
                between(way.from.x, to.x()),
                between(way.from.y, to.y()),
                between(1.0, scale),
            ),
        );
        let since = Some(since);
        self.way.set_value(Some(Way { since, ..way }));
        request_animation_frame(move || self.step());
    }
}

impl Asking {
    /// The words are on their way to whoever answers. They still stand in the field, and
    /// everything that was above them is gone.
    pub(super) fn send(&self) {
        let (asking, sent) = (*self, self.sent);
        sent.arrive();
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

    /// Something has just got its place. If it answers what stands in the field, the line
    /// goes there before anybody has seen the answer without it.
    pub fn answered(&self, world: World, thing: Thing) {
        if !self.sent.waits.get_untracked() {
            return;
        }
        let asking = *self;
        spawn_local(async move {
            // By then the page has it as well.
            tick().await;
            let answer = document().get_element_by_id(&format!("thing-{}", thing.key));
            let words = asking.text.get_untracked();
            let is_said = |answer: &Element| {
                let said = rests(answer).and_then(|rests| rests.text_content());
                said.is_some_and(|said| said.trim() == words.trim())
            };
            if let Some(answer) = answer.filter(is_said)
                && asking.sent.waits.get_untracked()
            {
                asking.go(world, answer);
            }
        });
    }

    fn go(&self, world: World, answer: Element) {
        let sent = self.sent;
        let words = self.text.get_untracked();
        let from = self.field.get_untracked().zip(rests(&answer));
        let from = from.map(|(field, rests)| (begins(&field, &rests), rests.offset_width()));
        self.close();
        let Some((from, width)) = from.filter(|_| !world.shell.motion.calm.get_untracked()) else {
            return;
        };
        let _ = answer.set_attribute("data-comes", "");
        // Its own width may have been rounded down.
        let width = width + 1;
        sent.goes.set(Some(Goes { words, from, width }));
        sent.way.set_value(Some(Way {
            answer,
            from,
            since: None,
        }));
        request_animation_frame(move || sent.step());
    }
}

/// Where the words come to rest in an answer.
fn rests(answer: &Element) -> Option<HtmlElement> {
    answer.query_selector("[data-asked]").ok()??.dyn_into().ok()
}

/// Where the line at the top of the answer would have to be to lie on the words in the field.
fn begins(field: &HtmlInputElement, rests: &HtmlElement) -> Point {
    let px = |element: &HtmlElement, name: &str| {
        let style = window().get_computed_style(element).ok().flatten();
        let value = style.and_then(|style| style.get_property_value(name).ok());
        value
            .and_then(|value| value.trim_end_matches("px").parse::<f64>().ok())
            .unwrap_or_default()
    };
    let bounds = field.get_bounding_client_rect();
    Point {
        x: bounds.x() + px(field, "padding-left"),
        y: bounds.y() + (bounds.height() - px(rests, "line-height")) / 2.0,
    }
}

fn now() -> f64 {
    window()
        .performance()
        .map_or(0.0, |performance| performance.now())
}

/// The line while it is under way.
#[component]
pub fn Line(sent: Sent) -> impl IntoView {
    move || {
        let Goes { words, from, width } = sent.goes.get()?;
        let style = format!(
            "width:{width}px;transform:translate({:.2}px,{:.2}px)",
            from.x, from.y
        );
        Some(view! {
            <span class="w-ask-sent" node_ref=sent.line aria-hidden="true" style=style>
                {words}
            </span>
        })
    }
}
