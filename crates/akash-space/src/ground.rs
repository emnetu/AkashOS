use crate::{Rect, Size};

/// A spot that is cut off makes the camera move, so a whole one farther away is better.
const OUT_OF_SIGHT: f64 = 3.0;
/// Lining up with a neighbor is worth a small detour.
const ALIGNED: f64 = 40.0;

/// Something new that needs a place to stand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    pub size: Size,
    /// What it is about. It lands next to this.
    pub beside: Option<Rect>,
    /// What is on the screen. Staying inside it saves moving the camera.
    pub eye: Rect,
    /// The least room to every neighbor.
    pub gap: f64,
}

/// The best clear spot. Nothing that already stands somewhere ever moves for it, and
/// there is always one, because the canvas has no end.
pub fn clear_spot(wanted: Wanted, taken: &[Rect]) -> Rect {
    let Wanted {
        size: Size { w, h },
        beside,
        eye,
        gap,
    } = wanted;
    let near = beside.unwrap_or(eye).center();
    let taken: Vec<Rect> = taken.iter().copied().chain(beside).collect();
    let alone = beside.is_none();
    let across = tries(
        taken.iter().map(|thing| (thing.x, thing.right())),
        (near.x, w, gap),
        (eye.x, eye.right()),
        alone,
    );
    let down = tries(
        taken.iter().map(|thing| (thing.y, thing.bottom())),
        (near.y, h, gap),
        (eye.y, eye.bottom()),
        alone,
    );

    let mut best = (
        f64::INFINITY,
        Rect::new(near.x - w / 2.0, near.y - h / 2.0, w, h),
    );
    let mut column: Vec<(f64, f64)> = Vec::new();
    for x in &across {
        // Both lists start with their cheapest, so the first that can't win ends the search.
        if x.away + x.extra - ALIGNED >= best.0 {
            break;
        }
        // A hair less than the gap, so a spot exactly one gap away counts as clear.
        let room = gap - 1e-6;
        column.clear();
        column.extend(
            taken
                .iter()
                .filter(|thing| x.start - room < thing.right() && x.start + w + room > thing.x)
                .map(|thing| (thing.y - room - h, thing.bottom() + room)),
        );
        for y in &down {
            if y.away + y.extra + x.extra >= best.0 {
                break;
            }
            let cost = x.away.hypot(y.away) + x.extra + y.extra;
            let blocked = |&(from, to): &(f64, f64)| y.start > from && y.start < to;
            if cost < best.0 && !column.iter().any(blocked) {
                best = (cost, Rect::new(x.start, y.start, w, h));
            }
        }
    }
    best.1
}

/// One place to start along one axis, and what it costs.
struct Try {
    start: f64,
    /// From the middle of the new thing to the middle of what it belongs to.
    away: f64,
    /// Everything that adds up with the other axis.
    extra: f64,
}

/// The best spot always touches the edge of something, so only edges are worth trying. What
/// belongs to nothing can stand in the middle too.
fn tries(
    edges: impl Iterator<Item = (f64, f64)>,
    (near, length, gap): (f64, f64, f64),
    (from, to): (f64, f64),
    alone: bool,
) -> Vec<Try> {
    let price = |start: f64, aligned: bool| {
        let hidden = (from - start).max(0.0) + (start + length - to).max(0.0);
        Try {
            start,
            away: (start + length / 2.0 - near).abs(),
            extra: OUT_OF_SIGHT * hidden - if aligned { ALIGNED } else { 0.0 },
        }
    };
    let middle = alone.then(|| price(near - length / 2.0, false));
    let mut tries = Vec::from_iter(middle);
    for (start, end) in edges {
        tries.extend([
            price(start, true),
            price(end - length, true),
            price(end + gap, false),
            price(start - gap - length, false),
        ]);
    }
    tries.sort_by(|a, b| (a.away + a.extra).total_cmp(&(b.away + b.extra)));
    tries
}
