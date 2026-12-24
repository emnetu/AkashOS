//! What someone sees, kept so that they find it again: after an interruption, in a window
//! of another size, with larger text, and when they come back tomorrow.

use akash_space::{Camera, Point, Rect, Size};
use leptos::prelude::*;

use super::{
    areas::Body,
    camera::Corner,
    layout::{self, NEAR, READABLE, Room},
    state::{At, Key, Place, Thing, World},
};

/// A view, and the window it was seen in.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub camera: Camera,
    sky: Size,
    room: Room,
    /// It showed exactly this, which every window shows in its own way.
    level: Option<At>,
    /// Where the thing began that someone was in.
    in_hand: Option<(Key, Point)>,
    whole: Vec<Part>,
}

/// Something that can be whole in sight.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Heading(Key),
    Needs(Key),
    Thing(Key),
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
        let sky = self.view.screen();
        let eye = camera.eye(sky);
        let in_hand = self.in_hand().map(|thing| (thing.key, self.rect(thing)));
        let mut whole = self.stands_at(camera);
        whole.retain(|part| self.stands(*part).is_some_and(|rect| eye.holds(&rect)));
        Seen {
            camera,
            sky,
            room: self.room.get_untracked(),
            level,
            in_hand: in_hand.map(|(key, Rect { x, y, .. })| (key, Point { x, y })),
            whole,
        }
    }

    /// The same, as well as the window that is open now can show it. While only the line at
    /// the bottom has grown, that is the same corner of the world at the same size. In any
    /// other window the middle stays, and what was whole in sight is whole again.
    pub fn again(&self, seen: &Seen) -> Camera {
        let room = self.room.get_untracked();
        if seen.room == room {
            return Corner::of(seen.camera, seen.sky).camera(self.view.screen());
        }
        if let Some(level) = seen.level {
            return self.camera_for(level);
        }
        let mut view = Corner::of(seen.camera, seen.sky).camera(seen.room.sky);
        let in_hand = seen.in_hand.and_then(|(key, was)| {
            let thing = self.thing(key)?;
            let now = self.rect(thing);
            view.x += now.x - was.x;
            view.y += now.y - was.y;
            Some(thing)
        });
        let whole = Rect::around(seen.whole.iter().filter_map(|part| self.stands(*part)));
        // A larger window may show all of it from where one sees the place.
        let own = self.place_at(view).map(|place| self.own_view(place));
        if (view.zoom - seen.room.zoom()).abs() < 0.001
            && let Some(own) = own
            && whole.is_some_and(|whole| own.eye(room.sky).holds(&whole))
        {
            return self.as_now(own);
        }
        let least = match in_hand {
            Some(thing) if thing.body.with_value(Body::keeps_size) => f64::INFINITY,
            _ => READABLE,
        };
        // Not everything may fit. Then what someone is in comes first.
        let in_hand = in_hand.filter(|thing| seen.whole.contains(&Part::Thing(thing.key)));
        let shown = whole
            .into_iter()
            .chain(in_hand.map(|thing| self.rect(thing)))
            .fold(room.again(view, seen.room), |view, rect| {
                view.showing(rect, room.sky, room.margin(), least.min(view.zoom))
            });
        self.as_now(shown)
    }

    /// The window onto the world has another size, so what someone had chosen to see is
    /// shown as well as this one can.
    pub fn fit(&self, sky: Size) {
        let view = self.view;
        if sky.w < 1.0 || sky.h < 1.0 {
            return;
        }
        let (text, code) = self
            .shell
            .settings
            .with_untracked(|settings| (settings.text_size, settings.code_size));
        let seen = view.chosen().unwrap_or_else(|| self.seen());
        let was = self.room.get_untracked();
        // The sample day's receipt takes a row of its own. Keep the whole
        // decision between the rails when that row appears or goes away.
        let height = if view.resized(sky, text) || self.sample_day.get_untracked().is_some() {
            sky.h
        } else {
            sky.h.max(was.sky.h)
        };
        let room = Room {
            sky: Size { h: height, ..sky },
            code_size: f64::from(code),
        };
        if room != was {
            self.far.align();
            self.lay_out(room);
            view.follow(self.again(&seen), seen);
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
            let loose = self.loose.get_untracked();
            let kept = loose
                .iter()
                .filter(|thing| thing.place == Some(place.key) && thing.kept.get_untracked())
                .map(|thing| self.rect(*thing));
            // A whole heading was readable even if the middle of the window
            // fell beside the answer or in the gutter between two columns.
            if left.zoom >= READABLE
                && !was.touches(&heading)
                && kept.clone().any(|rect| {
                    let start = Rect {
                        h: layout::Takes::GUESS.head,
                        ..rect
                    };
                    was.holds(&start)
                })
            {
                return self.view.jump(left);
            }
            let kept = kept.filter(|rect| was.holds(&dot(rect.center())));
            // The gap between two answers is not part of either one.
            let middle = dot(was.center());
            let centered = kept.clone().any(|rect| rect.holds(&middle));
            if let Some(kept) = Rect::around(kept).filter(|kept| !to.eye(sky).holds(kept)) {
                let margin = self.room.get_untracked().margin();
                let both = to.making_room(kept, Some(heading), sky, margin, READABLE);
                if both.eye(sky).holds(&heading) || centered {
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

    /// Everything that can be whole in sight there.
    fn stands_at(&self, view: Camera) -> Vec<Part> {
        let place = self.place_at(view);
        let own = place.map(|place| place.things.get_untracked());
        let open = self.loose.get_untracked().into_iter();
        let things = own
            .into_iter()
            .flatten()
            .chain(open.filter(|thing| thing.placed.get_untracked()))
            .map(|thing| Part::Thing(thing.key));
        let said = place.into_iter().flat_map(|place| {
            let asks = self.needs(place).h > 0.0;
            [
                Some(Part::Heading(place.key)),
                asks.then_some(Part::Needs(place.key)),
            ]
        });
        things.chain(said.flatten()).collect()
    }

    fn stands(&self, part: Part) -> Option<Rect> {
        Some(match part {
            Part::Heading(place) => self.heading(self.place(place)?),
            Part::Needs(place) => self.needs(self.place(place)?),
            Part::Thing(thing) => self.rect(self.thing(thing)?),
        })
    }
}

fn dot(at: Point) -> Rect {
    Rect::new(at.x, at.y, 0.0, 0.0)
}
