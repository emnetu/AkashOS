//! Where places stand, how a place is laid out, and from where each is best seen.
//!
//! World units are CSS pixels at zoom 1, the distance at which a place is read.

use akash_space::{Camera, Point, Rect, Size, Table, columns};

/// The ground one place has to itself. Larger than the place, so what is opened there finds
/// room beside it.
pub const CELL: Size = Size {
    w: 3000.0,
    h: 1200.0,
};
/// What is seen of a place when you go to it.
pub const FRAME: Size = Size {
    w: 1296.0,
    h: 704.0,
};
/// How far away one stands to see everything. The sheet that shows it is laid out in screen
/// pixels and drawn larger by as much, so its text is sharp from there.
pub const FAR: f64 = 0.25;
/// Below this the sheet takes over from the places themselves.
pub const NEAR: f64 = 0.42;
/// Text drawn smaller than this isn't worth reading, so a thing shows its short form.
pub const READABLE: f64 = 0.68;
pub const GAP: f64 = 24.0;

const MARGIN: Size = Size { w: 24.0, h: 16.0 };
/// How far apart the places stand when all of them are seen, which says how many of them
/// share a row.
const CARD_MOST: f64 = 0.12;
/// No nearer than this for a place, and a little nearer for a single thing.
const PLACE_MOST: f64 = 1.0;
const THING_MOST: f64 = 1.3;
/// A window too small for a whole place shows part of it rather than tiny text.
const PLACE_LEAST: f64 = 0.8;

/// The height of what a place says about itself, at the top, and of what it needs from
/// someone, below the work.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Takes {
    pub head: f64,
    pub needs: f64,
}

impl Takes {
    /// Until it has been measured.
    pub const GUESS: Self = Self {
        head: 72.0,
        needs: 0.0,
    };
}

/// How the things in a place share it. The work gets whatever is left of what is seen at
/// once, and never so little that nobody could work in it.
pub fn table(takes: Takes, things: usize) -> Table {
    const SHEET: f64 = 132.0;
    const LEAST: f64 = 412.0;
    let below = |height: f64| if height > 0.0 { height + GAP } else { 0.0 };
    let head = takes.head.ceil() + GAP;
    let foot = takes.needs.ceil();
    let sheets = if things > 3 { SHEET } else { 0.0 };
    let left = FRAME.h - below(foot) - below(sheets);
    Table {
        width: FRAME.w,
        head,
        front: if things == 0 {
            takes.head.ceil()
        } else {
            left.max(head + LEAST)
        },
        foot,
        sheet: SHEET,
        gap: Size { w: 40.0, h: GAP },
    }
}

/// The top left corner of a place. More things make it grow down, never sideways or up.
pub fn corner(spot: Point) -> Point {
    Point {
        x: spot.x - FRAME.w / 2.0,
        y: spot.y - FRAME.h / 2.0,
    }
}

pub fn frame(spot: Point) -> Rect {
    let Point { x, y } = corner(spot);
    Rect::new(x, y, FRAME.w, FRAME.h)
}

pub fn cell(spot: Point) -> Rect {
    Rect::new(spot.x - CELL.w / 2.0, spot.y - CELL.h / 2.0, CELL.w, CELL.h)
}

/// The first spot of all belongs to the desk, however many projects come and go.
pub fn desk() -> Point {
    Point {
        x: CELL.w / 2.0,
        y: CELL.h / 2.0,
    }
}

/// A spot for every place. Those that have one keep it. The others fill the rows from the
/// top left, in the shape that makes all of them largest in this window.
pub fn settle(spots: &[Option<Point>], sky: Size) -> Vec<Point> {
    let across = columns(spots.len(), CELL, sky, CARD_MOST);
    let mut taken: Vec<Rect> = spots.iter().flatten().map(|spot| cell(*spot)).collect();
    let mut next = 0;
    spots
        .iter()
        .map(|spot| {
            spot.unwrap_or_else(|| {
                loop {
                    let free = Point {
                        x: ((next % across) as f64 + 0.5) * CELL.w,
                        y: ((next / across) as f64 + 0.5) * CELL.h,
                    };
                    next += 1;
                    let ground = cell(free);
                    if !taken.iter().any(|other| other.touches(&ground)) {
                        taken.push(ground);
                        return free;
                    }
                }
            })
        })
        .collect()
}

pub fn place(spot: Point, sky: Size) -> Camera {
    around(frame(spot), sky)
}

/// The same for a place that reaches out of its frame.
pub fn around(rect: Rect, sky: Size) -> Camera {
    let whole = Camera::framing(rect, sky, MARGIN, PLACE_MOST);
    if whole.zoom >= PLACE_LEAST {
        return whole;
    }
    Camera {
        zoom: PLACE_LEAST,
        ..whole
    }
    .showing(rect, sky, MARGIN.h, PLACE_LEAST)
}

/// A view that was chosen in one window, for another: the same middle, and as much closer
/// or further away as that window shows a place.
pub fn again(chosen: Camera, was: Size, sky: Size) -> Camera {
    let own = |sky| place(Point::default(), sky).zoom;
    Camera {
        zoom: chosen.zoom * own(sky) / own(was),
        ..chosen
    }
}

/// The nearest view with all of this in sight, as far from the edge as a place is. It steps
/// back for that, but not past `least`.
pub fn whole(view: Camera, rect: Rect, sky: Size, least: f64) -> Camera {
    view.showing(rect, sky, MARGIN.h, least.min(view.zoom))
}

/// One thing, as close as its text is meant to be read.
pub fn thing(rect: Rect, scale: f64, sky: Size) -> Camera {
    Camera::framing(rect, sky, MARGIN, THING_MOST / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKY: Size = Size {
        w: 1440.0,
        h: 780.0,
    };

    #[test]
    fn a_new_place_takes_the_first_free_spot_and_moves_nobody() {
        let before = settle(&[None; 4], SKY);
        let known: Vec<Option<Point>> = before.iter().copied().map(Some).chain([None]).collect();
        let after = settle(&known, SKY);
        assert_eq!(after[..4], before[..]);
        assert!(
            before
                .iter()
                .all(|spot| !cell(*spot).touches(&cell(after[4])))
        );
    }

    #[test]
    fn a_question_never_lies_under_a_thing_however_large_the_text_is() {
        for (head, needs) in [(72.0, 0.0), (72.0, 66.0), (104.4, 97.2), (160.0, 240.0)] {
            for things in 0..=9 {
                let table = table(Takes { head, needs }, things);
                let size = Size { w: 700.0, h: 440.0 };
                let slots = table.arrange(&vec![size; things]);
                let heading = Rect::new(0.0, 0.0, FRAME.w, head);
                let question = Rect::new(0.0, table.front + GAP, FRAME.w, needs);
                assert!(!heading.touches(&question));
                for slot in slots {
                    assert!(!slot.rect.touches(&heading) && !slot.rect.touches(&question));
                }
            }
        }
    }

    #[test]
    fn a_question_in_a_place_with_a_few_things_is_seen_together_with_them() {
        for things in 1..=3 {
            let table = table(
                Takes {
                    head: 72.0,
                    needs: 66.0,
                },
                things,
            );
            assert_eq!(table.front + GAP + 66.0, FRAME.h);
        }
    }

    #[test]
    fn a_view_somebody_chose_shows_the_same_in_every_window() {
        let spot = Point {
            x: 1500.0,
            y: 600.0,
        };
        let (wide, laptop) = (
            Size {
                w: 1440.0,
                h: 736.0,
            },
            Size {
                w: 1280.0,
                h: 589.0,
            },
        );
        let work = frame(spot);
        let beside = Rect::new(work.right() + GAP, work.y, 400.0, 500.0);
        let part = Rect::new(work.x + 500.0, work.y, work.w - 500.0, 300.0);
        let mut chosen = place(spot, wide);
        chosen.x += 420.0;
        for (was, sky) in [(wide, laptop), (laptop, wide), (wide, wide)] {
            let mut to = again(chosen, was, sky);
            assert_eq!((to.x, to.y), (chosen.x, chosen.y));
            for seen in [Rect::around([part, beside]).unwrap(), beside] {
                to = whole(to, seen, sky, READABLE);
                assert!(to.eye(sky).holds(&seen) && to.zoom >= READABLE);
            }
        }
        let there = again(chosen, wide, laptop);
        assert_eq!(there.zoom, place(spot, laptop).zoom);
        assert_eq!(again(there, laptop, wide), chosen);
    }

    #[test]
    fn a_place_is_read_at_full_size_and_never_shrinks_far_below_it() {
        let spot = Point {
            x: 1500.0,
            y: 600.0,
        };
        assert_eq!(place(spot, SKY).zoom, 1.0);
        let laptop = Size {
            w: 1280.0,
            h: 680.0,
        };
        let seen = place(spot, laptop);
        assert!(seen.zoom > 0.9 && seen.eye(laptop).holds(&frame(spot)));
        let small = Size { w: 800.0, h: 480.0 };
        let part = place(spot, small);
        assert_eq!(part.zoom, 0.8);
        assert!(
            part.eye(small)
                .holds(&Rect::new(frame(spot).x, frame(spot).y, 100.0, 100.0))
        );
    }
}
