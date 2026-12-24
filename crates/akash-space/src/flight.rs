use crate::{Camera, Point, Size};

/// How readily a flight rises before it crosses. Van Wijk and Nuij found people liked
/// about 1.4; a little less keeps short hops low.
const RISE: f64 = 1.25;

/// How far a movement has got after this share of its time: at full speed at once, and then
/// ever slower. The styles know the same curve as `cubic-bezier(.2, .82, .23, 1)`.
pub fn settling(time: f64) -> f64 {
    if time <= 0.0 {
        return 0.0;
    }
    if time >= 1.0 {
        return 1.0;
    }
    let along = |at: f64, first: f64, second: f64| {
        let rest = 1.0 - at;
        3.0 * rest * rest * at * first + 3.0 * rest * at * at * second + at * at * at
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = f64::midpoint(low, high);
        if along(middle, 0.2, 0.23) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(low, 0.82, 1.0)
}

/// The way from one view to another that seems to move at an even speed: it rises just
/// enough to keep its bearings, crosses, and comes down. See van Wijk and Nuij, "Smooth
/// and efficient zooming and panning", 2003.
#[derive(Debug, Clone, Copy)]
pub struct Flight {
    from: Camera,
    to: Camera,
    length: f64,
    /// How the path starts to rise. `None` when it only zooms.
    climb: Option<f64>,
    screen_w: f64,
}

impl Flight {
    pub fn new(from: Camera, to: Camera, screen: Size) -> Self {
        let screen_w = screen.w.max(1.0);
        let (w0, w1) = (screen_w / from.zoom, screen_w / to.zoom);
        let far = Point {
            x: from.x,
            y: from.y,
        }
        .distance(Point { x: to.x, y: to.y });
        // Under a pixel of travel, the curve is a division by almost nothing.
        if far * from.zoom.max(to.zoom) < 1.0 {
            return Self {
                from,
                to,
                length: (w1 / w0).ln().abs() / RISE,
                climb: None,
                screen_w,
            };
        }
        let r2 = RISE * RISE;
        let bend = |w: f64, sign: f64| {
            (w1 * w1 - w0 * w0 + sign * r2 * r2 * far * far) / (2.0 * w * r2 * far)
        };
        let (climb, fall) = (-bend(w0, 1.0).asinh(), -bend(w1, -1.0).asinh());
        Self {
            from,
            to,
            length: (fall - climb) / RISE,
            climb: Some(climb),
            screen_w,
        }
    }

    /// How far it feels. Time that grows with this keeps every flight at one pace.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// The view after this share of the way, from 0 to 1. Both ends are exact.
    pub fn at(&self, share: f64) -> Camera {
        if share <= 0.0 {
            return self.from;
        }
        if share >= 1.0 {
            return self.to;
        }
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        let Some(climb) = self.climb else {
            return Camera {
                x: self.from.x + dx * share,
                y: self.from.y + dy * share,
                zoom: self.from.zoom * (self.to.zoom / self.from.zoom).powf(share),
            };
        };
        let w0 = self.screen_w / self.from.zoom;
        let now = RISE * share * self.length + climb;
        let across = w0 * (climb.cosh() * now.tanh() - climb.sinh()) / (RISE * RISE * dx.hypot(dy));
        Camera {
            x: self.from.x + dx * across,
            y: self.from.y + dy * across,
            zoom: self.from.zoom * now.cosh() / climb.cosh(),
        }
    }
}
