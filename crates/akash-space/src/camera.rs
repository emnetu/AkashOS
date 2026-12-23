use std::ops::RangeInclusive;

use crate::{Point, Rect, Size};

/// A minimized window has no size. Zoom stays above this so nothing divides by zero.
const LEAST_ZOOM: f64 = 1e-4;

/// Where someone looks: the world point in the middle of the screen, and how many
/// screen pixels one world unit takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Camera {
    /// Shows all of `rect`, centered, with at least `margin` pixels around it.
    pub fn framing(rect: Rect, screen: Size, margin: Size, most: f64) -> Self {
        let Point { x, y } = rect.center();
        let wide = (screen.w - 2.0 * margin.w) / rect.w.max(1.0);
        let tall = (screen.h - 2.0 * margin.h) / rect.h.max(1.0);
        Self {
            x,
            y,
            zoom: wide.min(tall).min(most).max(LEAST_ZOOM),
        }
    }

    pub fn to_screen(self, point: Point, screen: Size) -> Point {
        Point {
            x: (point.x - self.x) * self.zoom + screen.w / 2.0,
            y: (point.y - self.y) * self.zoom + screen.h / 2.0,
        }
    }

    pub fn to_world(self, point: Point, screen: Size) -> Point {
        Point {
            x: (point.x - screen.w / 2.0) / self.zoom + self.x,
            y: (point.y - screen.h / 2.0) / self.zoom + self.y,
        }
    }

    /// The part of the world that is on the screen.
    pub fn eye(self, screen: Size) -> Rect {
        let (w, h) = (screen.w / self.zoom, screen.h / self.zoom);
        Rect::new(self.x - w / 2.0, self.y - h / 2.0, w, h)
    }

    /// Moves with the hand, which has gone this many pixels.
    pub fn dragged(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x - dx / self.zoom,
            y: self.y - dy / self.zoom,
            ..self
        }
    }

    /// Zooms while whatever is under the pointer stays under it.
    pub fn zoomed_about(
        self,
        pointer: Point,
        factor: f64,
        limits: &RangeInclusive<f64>,
        screen: Size,
    ) -> Self {
        let held = self.to_world(pointer, screen);
        let zoom = (self.zoom * factor)
            .min(*limits.end())
            .max(*limits.start())
            .max(LEAST_ZOOM);
        Self {
            x: held.x - (pointer.x - screen.w / 2.0) / zoom,
            y: held.y - (pointer.y - screen.h / 2.0) / zoom,
            zoom,
        }
    }

    /// The nearest view with all of `rect` on the screen, at least `margin` pixels inside.
    /// It moves no further than it must, and steps back only when `rect` doesn't fit, but
    /// not past `least`. If it still doesn't fit, its top left corner is in sight, because
    /// that is where reading starts.
    pub fn showing(self, rect: Rect, screen: Size, margin: Size, least: f64) -> Self {
        let room = Size {
            w: (screen.w - 2.0 * margin.w).max(1.0),
            h: (screen.h - 2.0 * margin.h).max(1.0),
        };
        let fits = (room.w / rect.w.max(1.0)).min(room.h / rect.h.max(1.0));
        let zoom = self.zoom.min(fits.max(least)).max(LEAST_ZOOM);
        let along = |at: f64, start: f64, length: f64, room: f64| {
            let half = room / 2.0 / zoom;
            let (first, last) = (start + length - half, start + half);
            if first > last {
                last
            } else {
                at.clamp(first, last)
            }
        };
        Self {
            x: along(self.x, rect.x, rect.w, room.w),
            y: along(self.y, rect.y, rect.h, room.h),
            zoom,
        }
    }

    /// The nearest view of something new together with what it is about. When both don't
    /// fit, the new thing is whole and as much of the other as possible stays in sight.
    pub fn making_room(
        self,
        new: Rect,
        about: Option<Rect>,
        screen: Size,
        margin: Size,
        least: f64,
    ) -> Self {
        let both = Rect::around(about.into_iter().chain([new])).unwrap_or(new);
        let view = self.showing(both, screen, margin, least);
        if view.eye(screen).holds(&both) {
            view
        } else {
            self.showing(new, screen, margin, least)
        }
    }

    /// The same view, nudged by less than a pixel so the world starts on a whole device
    /// pixel. Text is only sharp there. Use it once the camera rests.
    pub fn settled(self, screen: Size, density: f64) -> Self {
        let origin = self.to_screen(Point::default(), screen);
        let whole = |at: f64| (at * density).round() / density;
        self.dragged(whole(origin.x) - origin.x, whole(origin.y) - origin.y)
    }

    /// Where to stand on the edge of the screen to point at something beyond it.
    /// `None` when it is in sight.
    pub fn edge_towards(self, target: Point, screen: Size, inset: f64) -> Option<Point> {
        let at = self.to_screen(target, screen);
        let (dx, dy) = (at.x - screen.w / 2.0, at.y - screen.h / 2.0);
        if dx.abs() <= screen.w / 2.0 && dy.abs() <= screen.h / 2.0 {
            return None;
        }
        let reach = |half: f64, away: f64| (half - inset).max(0.0) / away.abs().max(f64::EPSILON);
        let share = reach(screen.w / 2.0, dx).min(reach(screen.h / 2.0, dy));
        Some(Point {
            x: screen.w / 2.0 + dx * share,
            y: screen.h / 2.0 + dy * share,
        })
    }
}

/// How close someone is, which decides what a thing shows and whether keys go into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Distance {
    /// Everything at once: names and states.
    Far,
    /// One place: contents at a glance.
    Mid,
    /// One thing: the tool itself.
    Near,
}

/// The zooms at which a thing changes what it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub mid: f64,
    pub near: f64,
}

impl Reach {
    /// Resting exactly on a border must not flicker, so leaving a distance takes a
    /// little more than entering it did.
    const SLACK: f64 = 1.03;

    pub fn distance(self, zoom: f64, was: Distance) -> Distance {
        let past = |border: f64, already: bool| {
            zoom > if already {
                border / Self::SLACK
            } else {
                border * Self::SLACK
            }
        };
        if past(self.near, was == Distance::Near) {
            Distance::Near
        } else if past(self.mid, was >= Distance::Mid) {
            Distance::Mid
        } else {
            Distance::Far
        }
    }
}
