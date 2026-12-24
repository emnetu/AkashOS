//! Where places stand, how a place is laid out, and from where each is best seen.
//!
//! World units are CSS pixels at zoom 1, the distance at which a place is read. From there
//! a place is as large as the window, so a larger window shows more of it, not larger text.
//! It begins at the same corner of its ground in every window, so nothing that was put
//! somewhere moves.

use akash_space::{Camera, Point, Rect, Size, Table, columns};

/// The ground one place has to itself. Larger than the place, so what is opened there finds
/// room beside it.
pub const CELL: Size = Size {
    w: 6000.0,
    h: 2400.0,
};
/// Where on its ground a place begins.
const CORNER: Point = Point { x: 900.0, y: 300.0 };
/// The service keeps spots for ground half as wide and half as high. That was enough before
/// a place grew with the window.
const KEPT: f64 = 2.0;
/// How far away one stands to see everything. The sheet that shows it is laid out in screen
/// pixels and drawn larger by as much, so its text is sharp from there.
pub const FAR: f64 = 0.25;
/// Below this the sheet takes over from the places themselves.
pub const NEAR: f64 = 0.42;
/// Text drawn smaller than this isn't worth reading, so a thing shows its short form.
pub const READABLE: f64 = 0.68;
pub const GAP: f64 = 24.0;

/// What stays clear above and below a place.
const ABOVE: f64 = 16.0;
/// What stays clear left and right of everything, as a share of the window.
const BESIDE: f64 = 0.036;
/// A place has room for work, however small the window is.
const SMALLEST: Size = Size {
    w: 1040.0,
    h: 480.0,
};
/// A window too small for a whole place shows part of it rather than tiny text.
const PLACE_LEAST: f64 = 0.8;
/// How far apart the places stand when all of them are seen, which says how many of them
/// share a row.
const CARD_MOST: f64 = 0.06;
/// How many letters a line of code may have with its number, and how wide one is for its
/// size.
const LETTERS: f64 = 124.0 * 0.6;
/// Nothing that stands beside the work is narrower.
const NARROWEST: f64 = 460.0;
pub const COLUMN_GAP: f64 = 40.0;
/// A clear column this wide has room for an answer.
pub const READING: f64 = 860.0;
/// What is no wider than this stands beside the work when it is opened, and the work gives
/// way to it. Anything wider takes a clear column, or stands below everything.
pub const ASIDE: f64 = 540.0;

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
        head: 68.0,
        needs: 0.0,
    };
}

/// The window everything is laid out for: what it shows of the world while the line at the
/// bottom is short, and how large code is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub sky: Size,
    pub code_size: f64,
}

impl Room {
    /// What stays clear around a place.
    pub fn margin(&self) -> Size {
        Size {
            w: (self.sky.w * BESIDE).round(),
            h: ABOVE,
        }
    }

    /// What is seen of a place when you go to it.
    pub fn size(&self) -> Size {
        let margin = self.margin();
        // Rounded down, so that it is seen at its full size and its text is sharp.
        let whole = |sky: f64, margin: f64| (sky - 2.0 * margin).floor();
        Size {
            w: whole(self.sky.w, margin.w).clamp(SMALLEST.w, CELL.w - CORNER.x - GAP),
            h: whole(self.sky.h, margin.h).clamp(SMALLEST.h, CELL.h - CORNER.y - GAP),
        }
    }

    pub fn frame(&self, spot: Point) -> Rect {
        let (Point { x, y }, Size { w, h }) = (corner(spot), self.size());
        Rect::new(x, y, w, h)
    }

    /// A place can extend past a small window at its minimum zoom. Keep the answers
    /// at the end of a question inside the same margins as the start of the place.
    pub fn asks_across(&self, table: &Table) -> f64 {
        let visible = (self.sky.w - 2.0 * self.margin().w).max(1.0) / PLACE_LEAST;
        table.most.min(table.width).min(visible.floor())
    }

    /// How the things in a place share it. The work gets whatever is left of what is seen
    /// at once, and never so little that nobody could work in it.
    pub fn table(&self, takes: Takes, things: usize) -> Table {
        const LEAST: f64 = 272.0;
        let below = |height: f64| if height > 0.0 { height + GAP } else { 0.0 };
        let Size { w: width, h: high } = self.size();
        let head = takes.head.ceil() + GAP;
        let foot = takes.needs.ceil();
        let mut table = Table {
            width,
            most: (LETTERS * self.code_size).round(),
            least: NARROWEST,
            head,
            front: takes.head.ceil(),
            foot,
            sheet: Size { w: 190.0, h: 132.0 },
            gap: Size {
                w: COLUMN_GAP,
                h: GAP,
            },
        };
        if things > 0 {
            table.front = (high - below(foot)).max(head + LEAST);
        }
        table
    }

    /// From where one sees a place, or more than that if it reaches out of its frame.
    pub fn around(&self, rect: Rect) -> Camera {
        let whole = Camera::framing(rect, self.sky, self.margin(), 1.0);
        if whole.zoom >= PLACE_LEAST {
            return whole;
        }
        Camera {
            zoom: PLACE_LEAST,
            ..whole
        }
        .showing(rect, self.sky, self.margin(), PLACE_LEAST)
    }

    /// A small sheet, as close as its text is meant to be read.
    pub fn sheet(&self, rect: Rect, scale: f64) -> Camera {
        Camera::framing(rect, self.sky, self.margin(), 1.0 / scale)
    }

    /// How large a place is seen when you go to it.
    pub fn zoom(&self) -> f64 {
        self.around(self.frame(Point::default())).zoom
    }

    /// A view that was chosen in one window, for another: the same middle, and as much
    /// closer or further away as this one shows a place.
    pub fn again(&self, chosen: Camera, was: Self) -> Camera {
        Camera {
            zoom: chosen.zoom * self.zoom() / was.zoom(),
            ..chosen
        }
    }
}

/// The top left corner of a place. More things make it grow down, and a larger window to
/// the right and down, never to the left or up.
pub fn corner(spot: Point) -> Point {
    let ground = cell(spot);
    Point {
        x: ground.x + CORNER.x,
        y: ground.y + CORNER.y,
    }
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

/// Where something is that the service kept.
pub fn found(Point { x, y }: Point) -> Point {
    Point {
        x: x * KEPT,
        y: y * KEPT,
    }
}

/// How the service keeps where something is.
pub fn kept(Point { x, y }: Point) -> Point {
    Point {
        x: x / KEPT,
        y: y / KEPT,
    }
}

/// A clear spot inside a place, in the highest row with room for it: first to the right of
/// what it is about, then from the left.
pub fn spot_in(ground: Rect, taken: &[Rect], size: Size, about: Option<Rect>) -> Option<Rect> {
    let after = about.map_or(ground.x, |about| about.right());
    let reach = ground.grown(GAP);
    let taken: Vec<&Rect> = taken.iter().filter(|rect| rect.touches(&reach)).collect();
    let across = taken.iter().map(|rect| rect.right() + COLUMN_GAP);
    let across: Vec<f64> = across.chain([ground.x]).collect();
    let down = taken.iter().map(|rect| rect.y + rect.h + GAP);
    down.chain([ground.y])
        .flat_map(|y| across.iter().map(move |x| Rect::new(*x, y, size.w, size.h)))
        .filter(|spot| ground.holds(spot))
        .filter(|spot| {
            let near = spot.grown(GAP - 0.1);
            !taken.iter().any(|other| other.touches(&near))
        })
        .min_by(|a, b| {
            let before = |spot: &Rect| spot.x < after;
            let higher = a.y.total_cmp(&b.y);
            higher
                .then(before(a).cmp(&before(b)))
                .then(a.x.total_cmp(&b.x))
        })
}

/// Where an answer stands now that was kept when a place was the same size in every window,
/// and in the middle of ground half as wide and high.
pub fn from_before(Point { x, y }: Point) -> Point {
    const GROUND: Size = Size {
        w: 3000.0,
        h: 1200.0,
    };
    const BEGAN: Point = Point { x: 852.0, y: 248.0 };
    Point {
        x: x + (x / GROUND.w).floor() * (CELL.w - GROUND.w) + CORNER.x - BEGAN.x,
        y: y + (y / GROUND.h).floor() * (CELL.h - GROUND.h) + CORNER.y - BEGAN.y,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A laptop, a larger one, a desk and a very wide one.
    const SKIES: [(f64, f64); 4] = [
        (1280.0, 589.0),
        (1440.0, 736.0),
        (1920.0, 916.0),
        (3440.0, 1276.0),
    ];
    const SPOT: Point = Point {
        x: 9000.0,
        y: 6000.0,
    };

    fn rooms() -> [Room; 4] {
        SKIES.map(|(w, h)| Room {
            sky: Size { w, h },
            code_size: 15.0,
        })
    }

    #[test]
    fn a_new_place_takes_the_first_free_spot_and_moves_nobody() {
        for Room { sky, .. } in rooms() {
            let before = settle(&[None; 4], sky);
            let known: Vec<Option<Point>> =
                before.iter().copied().map(Some).chain([None]).collect();
            let after = settle(&known, sky);
            assert_eq!(after[..4], before[..]);
            assert!(
                before
                    .iter()
                    .all(|spot| !cell(*spot).touches(&cell(after[4])))
            );
        }
    }

    #[test]
    fn a_larger_window_shows_more_of_a_place_and_moves_nothing_in_it() {
        let mut before = Size::default();
        for room in rooms() {
            let frame = room.frame(SPOT);
            assert_eq!(
                Point {
                    x: frame.x,
                    y: frame.y
                },
                corner(SPOT)
            );
            assert!(frame.w > before.w && frame.h > before.h);
            assert!(cell(SPOT).holds(&frame));
            let view = room.around(frame);
            assert_eq!(view.zoom, 1.0);
            assert!(view.eye(room.sky).holds(&frame));
            before = room.size();
        }
    }

    #[test]
    fn a_window_too_small_for_a_place_shows_where_it_begins_and_no_tiny_text() {
        let room = Room {
            sky: Size { w: 800.0, h: 480.0 },
            code_size: 15.0,
        };
        let frame = room.frame(SPOT);
        let part = room.around(frame);
        assert_eq!(part.zoom, PLACE_LEAST);
        assert!(
            part.eye(room.sky)
                .holds(&Rect::new(frame.x, frame.y, 100.0, 100.0))
        );
    }

    #[test]
    fn questions_keep_their_width_until_the_answers_would_leave_the_window() {
        for width in [720.0, 840.0, 1024.0, 1280.0, 1920.0] {
            let room = Room {
                sky: Size { w: width, h: 560.0 },
                code_size: 15.0,
            };
            let table = room.table(Takes::GUESS, 1);
            let across = room.asks_across(&table);
            let available = width - 2.0 * room.margin().w;
            assert!(across * room.zoom() <= available + 0.001);
            if width >= 1024.0 {
                assert_eq!(across, table.width.min(table.most));
            } else {
                assert!((across + 1.0) * room.zoom() > available);
            }
        }
    }

    #[test]
    fn what_is_opened_stands_beside_the_work_where_a_place_has_room_for_it() {
        let heading = Rect::new(0.0, 0.0, 1782.0, 104.0);
        let ground = Rect::new(0.0, 128.0, 1782.0, 756.0);
        let work = Rect::new(0.0, 128.0, 1116.0, 756.0);
        let size = Size { w: 440.0, h: 360.0 };
        let first = spot_in(ground, &[heading, work], size, Some(work)).unwrap();
        assert_eq!((first.x, first.y), (1156.0, 128.0));
        let taken = [heading, work, first];
        let second = spot_in(ground, &taken, size, Some(work)).unwrap();
        assert_eq!((second.x, second.y), (1156.0, 512.0));
        assert_eq!(
            spot_in(ground, &[heading, work, first, second], size, None),
            None
        );
        // Without any work, at the edge where that would begin.
        let alone = spot_in(ground, &[heading], size, None).unwrap();
        assert_eq!((alone.x, alone.y), (0.0, 128.0));
    }

    #[test]
    fn what_is_opened_beside_the_work_leaves_it_in_sight_in_every_window() {
        for room in rooms() {
            let table = room.table(Takes::GUESS, 1);
            let high = table.front - table.head;
            let ground = Rect::new(0.0, table.head, table.width, CELL.h);
            for (w, h) in [(440.0, 415.0), (440.0, 560.0), (ASIDE, 394.0)] {
                let h = high.min(h);
                let size = Size { w, h };
                for things in 1..=4 {
                    let sizes = vec![Size { w: 700.0, h: 440.0 }; things];
                    let slots = table.arrange_with(&sizes, things, Some(size));
                    let taken: Vec<Rect> = slots.iter().map(|slot| slot.rect).collect();
                    let spot = spot_in(ground, &taken, size, taken.first().copied());
                    let spot = spot.expect("there is room beside the work");
                    assert_eq!(spot.y, table.head);
                    assert!(spot.right() <= table.width);
                    let work = taken[0];
                    assert_eq!((work.x, work.y, work.h), (0.0, table.head, high));
                    assert!(work.w >= 600.0, "{} at {}", work.w, table.width);
                }
            }
        }
    }

    #[test]
    fn an_answer_kept_before_places_grew_stands_beside_the_same_place() {
        for (across, down) in [(0.0, 0.0), (2.0, 1.0)] {
            let began = Point {
                x: across * 3000.0 + 852.0,
                y: down * 1200.0 + 248.0,
            };
            let spot = found(Point {
                x: (across + 0.5) * 3000.0,
                y: (down + 0.5) * 1200.0,
            });
            assert_eq!(from_before(began), corner(spot));
        }
    }

    #[test]
    fn a_question_never_lies_under_a_thing_however_large_the_text_is() {
        for room in rooms() {
            for (head, needs) in [(72.0, 0.0), (72.0, 66.0), (104.4, 97.2), (160.0, 240.0)] {
                for things in 0..=9 {
                    let table = room.table(Takes { head, needs }, things);
                    let size = Size { w: 700.0, h: 440.0 };
                    let slots = table.arrange(&vec![size; things]);
                    let heading = Rect::new(0.0, 0.0, table.width, head);
                    let question = Rect::new(0.0, table.front + GAP, table.width, needs);
                    assert!(!heading.touches(&question));
                    for slot in slots {
                        assert!(!slot.rect.touches(&heading) && !slot.rect.touches(&question));
                    }
                }
            }
        }
    }

    #[test]
    fn work_with_a_question_below_it_fills_the_window_and_no_more() {
        for room in rooms() {
            for things in 1..=3 {
                let takes = Takes {
                    head: 72.0,
                    needs: 66.0,
                };
                let table = room.table(takes, things);
                assert_eq!(table.front + GAP + takes.needs, room.size().h);
            }
        }
    }

    #[test]
    fn a_view_somebody_chose_shows_the_same_in_every_window() {
        for was in rooms() {
            let work = was.frame(SPOT);
            let part = Rect::new(work.x + 700.0, work.y, 480.0, 300.0);
            let mut chosen = was.around(work);
            chosen.x += 120.0;
            for now in rooms() {
                let to = now.again(chosen, was);
                assert_eq!((to.x, to.y, to.zoom), (chosen.x, chosen.y, 1.0));
                let to = to.showing(part, now.sky, now.margin(), READABLE);
                assert!(to.eye(now.sky).holds(&part) && to.zoom == 1.0);
                assert_eq!(was.again(now.again(chosen, was), now), chosen);
            }
        }
    }
}
