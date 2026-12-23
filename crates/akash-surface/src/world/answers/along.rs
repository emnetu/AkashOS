//! Reading along an answer that is taller than the window. The keys and the wheel that
//! scroll a page move the view along it, and stop where it begins and where it ends. What a
//! key leads to in it is in sight.

use akash_space::{Camera, Rect, Size};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusEvent, KeyboardEvent, WheelEvent};

use super::slide::Slide;
use crate::world::{
    layout::Room,
    state::{Thing, World},
    thing::scrolls,
};

/// How far an arrow key goes.
const LINES: f64 = 80.0;
/// The next page still shows the last lines of the one before.
const PAGE: f64 = 0.85;
/// A wheel that keeps turning goes on with what it has begun.
const SAME_TURN_MS: f64 = 300.0;

enum Step {
    By(f64),
    Start,
    End,
}

/// Where what is seen begins after a step, and never beyond the two ends, where a little
/// stays `clear`. A hand may have left it beyond one: then it comes back step by step, and
/// not in one leap. Nothing if all of it can be seen at once.
fn after(step: Step, seen: Rect, whole: Rect, clear: f64) -> Option<f64> {
    let first = whole.y - clear;
    let last = whole.y + whole.h + clear - seen.h;
    (last > first).then(|| match step {
        Step::Start => first,
        Step::End => last,
        Step::By(by) => (seen.y + by).clamp(first.min(seen.y), last.max(seen.y)),
    })
}

fn beginning_at(top: f64, seen: Rect, view: Camera) -> Camera {
    Camera {
        y: top + seen.h / 2.0,
        ..view
    }
}

#[derive(Clone, Copy)]
pub struct Along {
    world: World,
    thing: Thing,
    slide: Slide,
    /// Whether the wheel is turning along it, and until when.
    turn: StoredValue<(bool, f64)>,
    /// The view a key left, until the next frame: a second one may come before that.
    left: StoredValue<Option<Camera>>,
}

impl Along {
    pub fn new(world: World, thing: Thing) -> Self {
        Self {
            world,
            thing,
            slide: Slide::new(world),
            turn: StoredValue::new((false, 0.0)),
            left: StoredValue::new(None),
        }
    }

    /// Where the view will rest.
    fn goal(self) -> Camera {
        let goal = self.slide.goal();
        goal.unwrap_or_else(|| self.world.view.goal())
    }

    /// What the frame keeps clear around whatever it shows, on the screen.
    fn clear(self) -> Size {
        self.world.room.with_untracked(Room::margin)
    }

    /// A picture that can be read, and text that scrolls by itself, keep their keys.
    pub fn key(self, event: &KeyboardEvent) {
        let view = self.world.view;
        let goal = self.goal();
        let seen = goal.eye(view.screen());
        let step = match event.key().as_str() {
            "ArrowDown" => Step::By(LINES),
            "ArrowUp" => Step::By(-LINES),
            "PageDown" => Step::By(PAGE * seen.h),
            "PageUp" => Step::By(-PAGE * seen.h),
            "Home" => Step::Start,
            "End" => Step::End,
            _ => return,
        };
        let with = event.ctrl_key() || event.alt_key() || event.meta_key() || event.shift_key();
        let kept = element(event).is_none_or(|at| {
            let writes = at.closest("input, textarea, select").ok().flatten();
            writes.is_some() || scrolls(&at, 0.0, 1.0)
        });
        if with || kept || event.default_prevented() {
            return;
        }
        let clear = self.clear().h / goal.zoom;
        if let Some(top) = after(step, seen, self.world.rect(self.thing), clear) {
            event.prevent_default();
            self.slide.go(beginning_at(top, seen, goal));
        }
    }

    pub fn wheel(self, event: &WheelEvent) {
        if event.ctrl_key() || event.shift_key() {
            return;
        }
        let view = self.world.view;
        let screen = view.screen();
        let unit = match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => 32.0,
            WheelEvent::DOM_DELTA_PAGE => screen.h,
            _ => 1.0,
        };
        let (across, down) = (event.delta_x() * unit, event.delta_y() * unit);
        let now = event.time_stamp();
        let (mine, until) = self.turn.get_value();
        let mine = if now < until {
            mine
        } else {
            self.begins(event, across, down)
        };
        self.turn.set_value((mine, now + SAME_TURN_MS));
        if !mine {
            return;
        }
        event.prevent_default();
        event.stop_propagation();
        let camera = view.camera();
        let seen = camera.eye(screen);
        let step = Step::By(down / camera.zoom);
        let clear = self.clear().h / camera.zoom;
        let top = after(step, seen, self.world.rect(self.thing), clear).unwrap_or(seen.y);
        if top != seen.y {
            view.nudge(|camera| beginning_at(top, seen, camera));
        }
    }

    /// Whether a new turn of the wheel reads. It still moves the world where an answer fits
    /// into the window, however close someone has gone to it, and while a hand moves the world
    /// and the answer only comes by below it.
    fn begins(self, event: &WheelEvent, across: f64, down: f64) -> bool {
        let view = self.world.view;
        let by_itself = view.is_flying() || self.slide.goal().is_some();
        let in_hand = view.moving.get_untracked() && !by_itself;
        let room = view.screen().h - 2.0 * self.clear().h;
        let is_long = self.world.rect(self.thing).h > room / view.goal().zoom.min(1.0);
        let scrolls = element(event).is_some_and(|at| scrolls(&at, across, down));
        is_long && !in_hand && !scrolls && down.abs() > across.abs()
    }

    /// A key has led to something in it. The frame then shows where a thing begins, and from
    /// further away if it doesn't fit. Here the text keeps its size, and the view goes no
    /// further than it has to.
    pub fn focus(self, event: &FocusEvent) {
        let world = self.world;
        if world.trail.is_own() || world.trail.by_hand.get_value() {
            return;
        }
        let Some(at) = element(event).filter(|at| !at.has_attribute("data-first")) else {
            return;
        };
        let was = self.left.get_value().unwrap_or_else(|| self.goal());
        self.left.set_value(Some(was));
        let inside = world.at.get_untracked().thing == Some(self.thing.key);
        // Once the frame has said where it goes.
        request_animation_frame(move || {
            let Some(thing) = world.thing(self.thing.key) else {
                return;
            };
            let _ = self.left.try_set_value(None);
            let (whole, screen) = (world.rect(thing), world.view.screen());
            let margin = self.clear();
            let Some(part) = place_of(&at, whole) else {
                return;
            };
            let from = if inside {
                was
            } else {
                was.showing(whole, screen, margin, was.zoom)
            };
            let to = from.showing(part, screen, margin, was.zoom);
            if inside {
                self.slide.go(to);
            } else if !world.view.is_at(to) {
                world.view.fly(to);
            }
        });
    }
}

fn element(event: &web_sys::Event) -> Option<Element> {
    event.target()?.dyn_into().ok()
}

/// The part of a thing's height that something in it takes, as wide as the thing.
fn place_of(at: &Element, whole: Rect) -> Option<Rect> {
    let thing = at.closest(".w-thing").ok().flatten()?;
    let (around, at) = (
        thing.get_bounding_client_rect(),
        at.get_bounding_client_rect(),
    );
    // The world may be drawn at another size.
    let size = whole.h / around.height();
    let y = whole.y + (at.top() - around.top()) * size;
    size.is_finite()
        .then(|| Rect::new(whole.x, y, whole.w, at.height() * size))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Rect = Rect {
        x: 100.0,
        y: 1000.0,
        w: 900.0,
        h: 2000.0,
    };
    const CLEAR: f64 = 16.0;

    fn top(step: Step, seen: f64) -> Option<f64> {
        after(step, Rect::new(0.0, seen, 1440.0, 700.0), WHOLE, CLEAR)
    }

    #[test]
    fn a_step_ends_where_the_answer_does() {
        let (first, last) = (WHOLE.y - CLEAR, 3000.0 + CLEAR - 700.0);
        assert_eq!(top(Step::By(595.0), first), Some(first + 595.0));
        assert_eq!(top(Step::By(595.0), last - 80.0), Some(last));
        assert_eq!(top(Step::By(-595.0), first + 80.0), Some(first));
        assert_eq!(top(Step::End, first), Some(last));
        assert_eq!(top(Step::Start, last), Some(first));
    }

    #[test]
    fn from_beyond_its_ends_it_comes_back_without_a_leap() {
        assert_eq!(top(Step::By(80.0), 500.0), Some(580.0));
        assert_eq!(top(Step::By(-80.0), 500.0), Some(500.0));
        assert_eq!(top(Step::By(-80.0), 3000.0), Some(2920.0));
    }

    #[test]
    fn what_can_be_seen_at_once_moves_nothing() {
        let small = Rect { h: 600.0, ..WHOLE };
        let seen = Rect::new(0.0, 900.0, 1440.0, 700.0);
        assert_eq!(after(Step::End, seen, small, CLEAR), None);
    }
}
