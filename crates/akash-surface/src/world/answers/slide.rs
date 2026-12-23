//! Moves the view along something, as a page scrolls. A flight steps back on its way, and
//! what somebody is reading would get smaller and larger with it.

use akash_space::Camera;
use leptos::prelude::*;

use crate::world::state::World;

/// In this time it goes two thirds of the way that is left.
const SOFT_MS: f64 = 55.0;

#[derive(Clone, Copy)]
struct Way {
    to: Camera,
    /// Where it has got to.
    at: Camera,
    since_ms: f64,
}

#[derive(Clone, Copy)]
pub struct Slide {
    world: World,
    /// While there is one, exactly one frame has been asked for.
    way: StoredValue<Option<Way>>,
}

impl Slide {
    pub fn new(world: World) -> Self {
        Self {
            world,
            way: StoredValue::new(None),
        }
    }

    /// Where it ends, while it is under way.
    pub fn goal(self) -> Option<Camera> {
        let way = self.way.try_get_value().flatten()?;
        self.goes_on(way).then_some(way.to)
    }

    /// Goes there from where the view is. If it is under way already, only its end changes.
    pub fn go(self, to: Camera) {
        let view = self.world.view;
        if self.goal().is_none() && view.is_at(to) {
            return;
        }
        if self.world.shell.motion.calm.get_untracked() {
            return view.jump(to);
        }
        // Takes over from a flight.
        view.nudge(|camera| camera);
        let way = Way {
            to,
            at: view.camera(),
            since_ms: now(),
        };
        let before = self.way.try_update_value(|own| own.replace(way));
        if before.flatten().is_none() {
            request_animation_frame(move || self.step());
        }
    }

    /// If the view is somewhere else, somebody has taken over. When a frame comes late, the
    /// view rests in between, and that moves it by less than a pixel.
    fn goes_on(self, way: Way) -> bool {
        let view = self.world.view;
        !view.is_flying() && pixels(view.camera(), way.at) < 1.0
    }

    fn step(self) {
        let Some(way) = self.way.try_get_value().flatten() else {
            return;
        };
        if !self.goes_on(way) || way.at == way.to {
            return self.way.set_value(None);
        }
        let since_ms = now();
        let at = closer(way.at, way.to, since_ms - way.since_ms);
        self.world.view.nudge(|_| at);
        self.way.set_value(Some(Way {
            at,
            since_ms,
            ..way
        }));
        request_animation_frame(move || self.step());
    }
}

/// There, once nobody could see the difference any more.
fn closer(at: Camera, to: Camera, passed_ms: f64) -> Camera {
    let left = (-passed_ms.max(0.0) / SOFT_MS).exp();
    let next = |at: f64, to: f64| to + (at - to) * left;
    let next = Camera {
        x: next(at.x, to.x),
        y: next(at.y, to.y),
        zoom: next(at.zoom, to.zoom),
    };
    if pixels(next, to) < 0.5 { to } else { next }
}

/// How far apart two views show the same thing.
fn pixels(one: Camera, other: Camera) -> f64 {
    let moved = (one.x - other.x).abs().max((one.y - other.y).abs()) * other.zoom;
    let grown = (one.zoom / other.zoom - 1.0).abs() * 1000.0;
    moved.max(grown)
}

fn now() -> f64 {
    let performance = window().performance();
    performance.map_or(0.0, |performance| performance.now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_only_gets_closer_and_takes_as_long_whatever_the_frames_are() {
        let at = |y| Camera {
            x: 40.0,
            y,
            zoom: 1.0,
        };
        let (from, to) = (at(0.0), at(600.0));
        for frame in [8.0, 16.7, 50.0] {
            let (mut now, mut passed) = (from, 0.0);
            while now != to {
                let next = closer(now, to, frame);
                assert!(next.y > now.y && next.y <= to.y);
                assert_eq!((next.x, next.zoom), (to.x, to.zoom));
                (now, passed) = (next, passed + frame);
            }
            assert!((340.0..450.0).contains(&passed), "{passed}");
        }
        assert_eq!(closer(from, to, -5.0), from);
    }
}
