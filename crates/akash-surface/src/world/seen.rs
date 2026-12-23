//! What someone sees, kept so that they find it again: after an interruption, in a window
//! of another size, with larger text, and when they come back tomorrow.

use akash_space::{Camera, Point, Rect, Size};
use leptos::prelude::*;

use super::{
    areas::Body,
    camera::{Corner, Window},
    layout::{self, GAP, NEAR, READABLE},
    state::{At, Place, Thing, World},
};

/// A view, and the window it was seen in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub camera: Camera,
    sky: Size,
    window: Window,
    /// It showed exactly this, which every window shows in its own way.
    level: Option<At>,
}

impl World {
    /// What someone sees now, or will once the view has arrived.
    pub fn seen(&self) -> Seen {
        self.seen_as(self.view.goal(), self.level())
    }

    /// What the view shows exactly, if somebody hasn't chosen a view of their own.
    pub fn level(&self) -> Option<At> {
        if !self.inside.get_untracked() {
            // One card may be chosen, and still everything is in view.
            return Some(At::default());
        }
        // A click into the work goes into it, and the view stays that of the place.
        // Something that was opened isn't part of that.
        let at = self.at.get_untracked();
        let opened = self.in_hand().is_some_and(|thing| thing.loose);
        let place = (!opened).then_some(At { thing: None, ..at });
        let shown = |level: &At| self.view.is_at(self.camera_for(*level));
        [at].into_iter().chain(place).find(shown)
    }

    /// What someone sees who has just gone there.
    pub fn seen_at(&self, at: At) -> Seen {
        self.seen_as(self.camera_for(at), Some(at))
    }

    fn seen_as(&self, camera: Camera, level: Option<At>) -> Seen {
        Seen {
            camera,
            sky: self.view.screen(),
            window: self.view.window(),
            level,
        }
    }

    /// The same, as well as the window that is open now can show it. While only the line at
    /// the bottom has grown, that is the same corner of the world at the same size. In any
    /// other window the middle stays, and what was whole in sight is whole again.
    pub fn again(&self, seen: Seen) -> Camera {
        let sky = self.view.screen();
        if seen.window == self.view.window() {
            return Corner::of(seen.camera, seen.sky).camera(sky);
        }
        if let Some(level) = seen.level {
            return self.camera_for(level);
        }
        let eye = seen.camera.eye(seen.sky);
        let in_hand = self.in_hand().filter(|thing| eye.holds(&self.rect(*thing)));
        let least = match in_hand {
            Some(thing) if thing.body.with_value(Body::keeps_size) => f64::INFINITY,
            _ => READABLE,
        };
        let whole = self.stands_at(seen.camera).into_iter();
        let whole = Rect::around(whole.filter(|rect| eye.holds(rect)));
        // Not everything may fit. Then what someone is in comes first.
        let in_hand = in_hand.map(|thing| self.rect(thing));
        whole
            .into_iter()
            .chain(in_hand)
            .fold(layout::again(seen.camera, seen.sky, sky), |view, rect| {
                layout::whole(view, rect, sky, least)
            })
    }

    /// The window onto the world has another size, so what someone had chosen to see is
    /// shown as well as this one can.
    pub fn fit(&self, sky: Size) {
        let view = self.view;
        let text = self
            .shell
            .settings
            .with_untracked(|settings| settings.text_size);
        let seen = view.chosen().unwrap_or_else(|| self.seen());
        if view.resized(sky, text) {
            view.follow(self.again(seen), seen);
        } else if let Some(level) = seen.level.filter(|_| view.is_flying()) {
            // The line at the bottom closes while the view is on its way.
            view.fly(self.camera_for(level));
        }
    }

    /// Begins where someone left off, in whatever window is open now: in front of the place
    /// they were in, together with what they keep there if they were looking at it.
    pub fn arrive(&self, left: Camera) {
        // An answer nobody kept is gone by now, and the desk without one is an empty screen.
        let place = self
            .place_at(left)
            .filter(|place| left.zoom > NEAR && self.has_heading(*place));
        let at = At {
            place: place.map(|place| place.key),
            thing: None,
        };
        let mut to = self.camera_for(at);
        if let Some(place) = place {
            self.draw_place(place);
            self.at.set(at);
            let (sky, heading) = (self.view.screen(), self.heading(place));
            let was = left.eye(sky);
            let kept = self.loose.get_untracked().into_iter();
            let kept = kept
                .map(|thing| self.rect(thing))
                .filter(|rect| was.holds(&dot(rect.center())));
            if let Some(kept) = Rect::around(kept).filter(|kept| !to.eye(sky).holds(kept)) {
                let both = to.making_room(kept, Some(heading), sky, GAP, READABLE);
                let middle = dot(Point {
                    x: left.x,
                    y: left.y,
                });
                if both.eye(sky).holds(&heading) || kept.holds(&middle) {
                    to = both;
                }
            }
        }
        self.view.jump(to);
    }

    fn in_hand(&self) -> Option<Thing> {
        self.thing(self.at.get_untracked().thing?)
    }

    /// The place a view belongs to: the one on whose ground its middle lies. What was opened
    /// may stand further out, and then it is the nearest.
    fn place_at(&self, view: Camera) -> Option<Place> {
        let middle = Point {
            x: view.x,
            y: view.y,
        };
        let ground = |place: &&Place| layout::cell(place.spot.get_untracked()).holds(&dot(middle));
        self.places
            .with_untracked(|places| places.iter().find(ground).copied())
            .or_else(|| self.nearest_to(middle))
    }

    /// Everything that can be whole in sight there: a heading, a question, and whatever
    /// stands in the place or was opened.
    fn stands_at(&self, view: Camera) -> Vec<Rect> {
        let place = self.place_at(view);
        let own = place.map(|place| place.things.get_untracked());
        let open = self.loose.get_untracked().into_iter();
        let things = own
            .into_iter()
            .flatten()
            .chain(open.filter(|thing| thing.placed.get_untracked()))
            .map(|thing| self.rect(thing));
        let said = place.into_iter().flat_map(|place| {
            let needs = Some(self.needs(place)).filter(|needs| needs.h > 0.0);
            [Some(self.heading(place)), needs]
        });
        things.chain(said.flatten()).collect()
    }
}

fn dot(at: Point) -> Rect {
    Rect::new(at.x, at.y, 0.0, 0.0)
}
