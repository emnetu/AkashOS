use std::collections::HashSet;

use akash_space::{
    Camera, Direction, Distance, Flight, Point, Reach, Rect, Size, Slot, Table, Wanted, clear_spot,
    columns, settling, toward,
};

const SCREEN: Size = Size {
    w: 1440.0,
    h: 900.0,
};
const DAY: Camera = Camera {
    x: 1000.0,
    y: 700.0,
    zoom: 0.4,
};
const DESK: Camera = Camera {
    x: 5200.0,
    y: -300.0,
    zoom: 2.5,
};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// The same unplanned canvas every time: things of all sizes, none of them overlapping.
fn crowd(count: usize) -> Vec<Rect> {
    let mut seed = 0x2545_f491_u64;
    let mut roll = |most: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % most) as f64
    };
    let mut things: Vec<Rect> = Vec::new();
    while things.len() < count {
        let next = Rect::new(roll(6000), roll(4000), 80.0 + roll(600), 60.0 + roll(500));
        if !things.iter().any(|thing| thing.touches(&next.grown(20.0))) {
            things.push(next);
        }
    }
    things
}

#[test]
fn zooming_keeps_what_is_under_the_pointer() {
    let pointer = Point { x: 1210.0, y: 88.0 };
    let limits = 0.2..=4.0;
    for factor in [0.001, 0.8, 1.0, 1.3, 900.0] {
        let zoomed = DAY.zoomed_about(pointer, factor, &limits, SCREEN);
        assert!(limits.contains(&zoomed.zoom));
        let (before, after) = (
            DAY.to_world(pointer, SCREEN),
            zoomed.to_world(pointer, SCREEN),
        );
        assert!(
            close(before.x, after.x) && close(before.y, after.y),
            "{factor}"
        );
    }
}

#[test]
fn zooming_in_stops_before_the_last_thing_leaves_the_screen() {
    let inside = Rect::new(120.0, 40.0, SCREEN.w - 300.0, SCREEN.h - 200.0);
    let things = [
        Rect::new(400.0, 300.0, 300.0, 200.0),
        Rect::new(900.0, 300.0, 300.0, 700.0),
    ];
    let left = |view: Camera| {
        let part = |thing: &Rect| {
            let from = view.to_screen(
                Point {
                    x: thing.x,
                    y: thing.y,
                },
                SCREEN,
            );
            let to = view.to_screen(
                Point {
                    x: thing.right(),
                    y: thing.bottom(),
                },
                SCREEN,
            );
            from.x <= inside.right() + 1e-6
                && to.x >= inside.x - 1e-6
                && from.y <= inside.bottom() + 1e-6
                && to.y >= inside.y - 1e-6
        };
        things.iter().any(part)
    };
    let mut stopped = 0;
    for across in 0..12 {
        for down in 0..12 {
            let pointer = Point {
                x: f64::from(across) * 120.0 + 30.0,
                y: f64::from(down) * 75.0 + 30.0,
            };
            let most = DAY.closest_about(pointer, things, SCREEN, inside);
            assert!(most >= DAY.zoom);
            let limits = 0.2..=most.min(8.0);
            let near = DAY.zoomed_about(pointer, 1e6, &limits, SCREEN);
            assert!(left(near) || most == DAY.zoom, "{pointer:?}");
            let at = DAY.to_world(pointer, SCREEN);
            let on = things
                .iter()
                .any(|thing| thing.holds(&Rect::new(at.x, at.y, 0.0, 0.0)));
            assert!(!on || most.is_infinite(), "{pointer:?}");
            stopped += u32::from(most < 8.0);
        }
    }
    assert!(stopped > 40, "{stopped}");
    assert_eq!(
        DAY.closest_about(Point::default(), [], SCREEN, inside),
        DAY.zoom
    );
}

#[test]
fn stepping_back_leads_the_way_one_came_and_always_home() {
    let home = Camera { zoom: 0.25, ..DAY };
    let pointer = Point { x: 1210.0, y: 88.0 };
    let went_in = |zoom: f64| home.zoomed_about(pointer, zoom / home.zoom, &(0.2..=4.0), SCREEN);
    let mut back = went_in(0.42);
    while back.zoom > home.zoom {
        back = back.stepping_back(home, pointer, 0.85, SCREEN);
        let same = went_in(back.zoom);
        assert!(close(back.x, same.x) && close(back.y, same.y), "{back:?}");
    }
    assert_eq!(back, home);

    // From anywhere else it goes over evenly, and never faster than the hand.
    let elsewhere = Camera {
        x: 4000.0,
        y: -900.0,
        zoom: 0.42,
    };
    let mut view = elsewhere;
    let mut steps = Vec::new();
    while view.zoom > home.zoom {
        let next = view.stepping_back(home, pointer, 0.95, SCREEN);
        steps.push((next.x - view.x).abs());
        view = next;
    }
    assert_eq!(view, home);
    let all: f64 = steps.iter().sum();
    assert!(steps.iter().all(|step| *step < all * 0.25), "{steps:?}");
    assert_eq!(home.stepping_back(home, pointer, 0.5, SCREEN), home);
}

#[test]
fn a_movement_sets_off_at_once_and_settles() {
    assert_eq!((settling(0.0), settling(1.0)), (0.0, 1.0));
    let at: Vec<f64> = (0..=20)
        .map(|step| settling(f64::from(step) / 20.0))
        .collect();
    assert!(at.is_sorted(), "{at:?}");
    assert!(at[2] > 0.3 && at[5] > 0.65, "{at:?}");
}

#[test]
fn a_hand_that_moves_away_from_everything_keeps_one_thing_whole() {
    let small = Rect::new(400.0, 300.0, 300.0, 200.0);
    let things = [small, Rect::new(9000.0, 300.0, 300.0, 700.0)];
    let on = Camera {
        x: small.x + small.w / 2.0,
        y: small.y + small.h / 2.0,
        zoom: 1.0,
    };
    let go = |from: Camera, dx: f64, dy: f64| from.as_far_as(from.dragged(dx, dy), things, SCREEN);
    assert_eq!(go(on, 40.0, -30.0), on.dragged(40.0, -30.0));
    for (dx, dy) in [
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, 1.0),
        (0.0, -1.0),
        (0.6, -0.8),
    ] {
        let view = go(on, dx * 4000.0, dy * 4000.0);
        assert!(view.eye(SCREEN).grown(1e-6).holds(&small), "{view:?}");
        assert!((view.x - on.x) * dx <= 0.0 && (view.y - on.y) * dy <= 0.0);
        assert_ne!(view, on, "It goes as far as it can");
        assert_eq!(go(view, dx * 9.0, dy * 9.0), view, "And no further");
        assert_eq!(
            go(view, -dx * 9.0, -dy * 9.0),
            view.dragged(-dx * 9.0, -dy * 9.0)
        );
    }
    // Where nothing is whole, it doesn't jump to something that is.
    let cut = on.dragged(-SCREEN.w / 2.0, 0.0);
    assert_eq!(go(cut, -9.0, 0.0), cut);
    assert_eq!(go(cut, 9.0, 0.0), cut.dragged(9.0, 0.0));
    assert_eq!(go(cut, 0.0, 9.0), cut.dragged(0.0, 9.0));
    let nothing = on.as_far_as(cut, [], SCREEN);
    assert_eq!(nothing, cut);
}

#[test]
fn a_hand_gets_from_one_large_thing_to_the_next() {
    let things = [
        Rect::new(0.0, 0.0, 1116.0, 704.0),
        Rect::new(1156.0, 0.0, 540.0, 704.0),
        Rect::new(0.0, 744.0, 1696.0, 132.0),
    ];
    let start = Camera {
        x: 300.0,
        y: 200.0,
        zoom: 2.0,
    };
    let through = |by: [f64; 2], times: u32| {
        (0..times).fold(start, |view, _| {
            let to = view.dragged(by[0], by[1]);
            let next = view.as_far_as(to, things, SCREEN);
            let seen = |thing: &Rect| view.eye(SCREEN).shared(thing);
            assert!(things.iter().any(|thing| seen(thing).is_some()));
            next
        })
    };
    assert!(through([-60.0, 0.0], 60).eye(SCREEN).right() > things[1].right());
    assert!(through([0.0, -60.0], 40).eye(SCREEN).bottom() > things[2].bottom());
}

#[test]
fn framing_shows_all_of_a_thing_even_in_a_window_without_a_size() {
    let film = Rect::new(-300.0, 40.0, 1600.0, 500.0);
    let margin = Size { w: 60.0, h: 80.0 };
    let eye = Camera::framing(film, SCREEN, margin, 9.0).eye(SCREEN);
    assert!(eye.x <= film.x && eye.right() >= film.right());
    assert!(eye.y <= film.y && eye.bottom() >= film.bottom());

    let hidden = Camera::framing(film, Size::default(), margin, 9.0);
    assert!(hidden.zoom > 0.0);
    let shown = Flight::new(hidden, DESK, Size::default()).at(0.5);
    assert!(shown.x.is_finite() && shown.y.is_finite() && shown.zoom > 0.0);
}

#[test]
fn a_resting_camera_starts_the_world_on_a_whole_device_pixel() {
    let settled = Camera { x: 1000.37, ..DAY }.settled(SCREEN, 1.5);
    let origin = settled.to_screen(Point::default(), SCREEN);
    for at in [origin.x, origin.y] {
        assert!(close(at * 1.5, (at * 1.5).round()));
    }
    assert!((settled.x - 1000.37).abs() * settled.zoom < 1.0);
}

#[test]
fn a_flight_rises_to_cross_and_arrives_exactly() {
    let near_there = Camera { x: 5200.0, ..DESK };
    let near_here = Camera {
        x: 1000.0,
        y: 700.0,
        zoom: 2.5,
    };
    let flight = Flight::new(near_here, near_there, SCREEN);
    assert_eq!((flight.at(0.0), flight.at(1.0)), (near_here, near_there));
    assert!(flight.at(0.5).zoom < 1.0, "it should see where it is going");

    let steps: Vec<Camera> = (0..=200)
        .map(|step| flight.at(f64::from(step) / 200.0))
        .collect();
    for pair in steps.windows(2) {
        assert!(pair[1].x >= pair[0].x, "it never turns back");
        // In screens per step: no jump at either end or on the way.
        let moved = (pair[1].x - pair[0].x) * pair[0].zoom / SCREEN.w;
        assert!(moved < 0.05, "{moved}");
    }
}

#[test]
fn a_flight_that_barely_moves_only_zooms() {
    let closer = Camera {
        x: DAY.x + 0.1,
        zoom: 1.6,
        ..DAY
    };
    let half = Flight::new(DAY, closer, SCREEN).at(0.5);
    assert!(close(half.zoom, 0.8));

    let nowhere = Flight::new(DAY, DAY, SCREEN);
    assert_eq!((nowhere.length(), nowhere.at(0.5)), (0.0, DAY));
}

#[test]
fn longer_flights_feel_longer() {
    let to = |x: f64| {
        Flight::new(
            DESK,
            Camera {
                x: DESK.x + x,
                ..DESK
            },
            SCREEN,
        )
        .length()
    };
    assert!(to(200.0) < to(2_000.0) && to(2_000.0) < to(20_000.0));
    assert!(
        to(20_000.0) < 10.0 * to(2_000.0),
        "distance is cheap once it is up"
    );
}

#[test]
fn resting_on_a_border_does_not_flicker() {
    let reach = Reach {
        mid: 0.6,
        near: 1.4,
    };
    for was in [Distance::Mid, Distance::Near] {
        assert_eq!(reach.distance(1.4, was), was);
    }
    for (zoom, now) in [
        (0.2, Distance::Far),
        (1.0, Distance::Mid),
        (3.0, Distance::Near),
    ] {
        for was in [Distance::Far, Distance::Mid, Distance::Near] {
            assert_eq!(reach.distance(zoom, was), now);
        }
    }
}

#[test]
fn something_out_of_sight_is_pointed_at_from_the_edge() {
    let eye = DAY.eye(SCREEN);
    assert_eq!(DAY.edge_towards(eye.center(), SCREEN, 20.0), None);
    let right = Point {
        x: eye.right() + 900.0,
        y: eye.center().y,
    };
    let at = DAY.edge_towards(right, SCREEN, 20.0).unwrap();
    assert!(close(at.x, SCREEN.w - 20.0) && close(at.y, SCREEN.h / 2.0));
}

#[test]
fn arrows_go_straight_ahead_and_can_reach_everything() {
    let ahead = Rect::new(700.0, 0.0, 100.0, 100.0);
    let nearly_below = Rect::new(10.0, 300.0, 100.0, 100.0);
    let here = Point { x: 50.0, y: 50.0 };
    assert_eq!(
        toward(here, Direction::Right, &[nearly_below, ahead]),
        Some(1)
    );
    assert_eq!(toward(here, Direction::Left, &[nearly_below, ahead]), None);

    let things = crowd(48);
    let (mut seen, mut next) = (HashSet::from([0]), vec![0]);
    while let Some(at) = next.pop() {
        for way in [
            Direction::Left,
            Direction::Right,
            Direction::Up,
            Direction::Down,
        ] {
            if let Some(to) = toward(things[at].center(), way, &things)
                && seen.insert(to)
            {
                next.push(to);
            }
        }
    }
    assert_eq!(seen.len(), things.len());
}

#[test]
fn a_new_answer_lands_beside_its_subject_without_moving_anything() {
    let things = crowd(48);
    for subject in &things {
        let wanted = Wanted {
            size: Size { w: 420.0, h: 300.0 },
            beside: Some(*subject),
            eye: Camera {
                x: subject.center().x,
                y: subject.center().y,
                zoom: 0.8,
            }
            .eye(SCREEN),
            gap: 24.0,
        };
        let spot = clear_spot(wanted, &things);
        assert!(things.iter().all(|thing| !thing.touches(&spot.grown(23.9))));
        assert!(spot.center().distance(subject.center()) < 2_400.0);
    }
}

#[test]
fn a_new_answer_prefers_the_clear_patch_being_looked_at() {
    let code = Rect::new(0.0, 0.0, 500.0, 400.0);
    let eye = Rect::new(-40.0, -40.0, 1100.0, 700.0);
    let wanted = Wanted {
        size: Size { w: 400.0, h: 300.0 },
        beside: Some(code),
        eye,
        gap: 24.0,
    };
    let spot = clear_spot(wanted, &[code]);
    assert_eq!((spot.x, spot.w, spot.h), (524.0, 400.0, 300.0));
    assert!(spot.y == 0.0 || spot.bottom() == code.bottom());

    let empty = clear_spot(
        Wanted {
            beside: None,
            ..wanted
        },
        &[],
    );
    assert_eq!(empty.center(), eye.center());
}

const MARGIN: Size = Size { w: 24.0, h: 24.0 };

#[test]
fn a_view_moves_no_further_than_showing_something_takes() {
    let here = Camera {
        x: 700.0,
        y: 450.0,
        zoom: 1.0,
    };
    let in_sight = Rect::new(100.0, 100.0, 600.0, 400.0);
    assert_eq!(here.showing(in_sight, SCREEN, MARGIN, 0.4), here);

    let half_out = Rect::new(1200.0, 100.0, 500.0, 300.0);
    let moved = here.showing(half_out, SCREEN, MARGIN, 0.4);
    assert_eq!((moved.y, moved.zoom), (here.y, here.zoom));
    assert!(close(moved.eye(SCREEN).right(), half_out.right() + 24.0));

    let wide = Rect::new(0.0, 0.0, 2600.0, 300.0);
    let stepped_back = here.showing(wide, SCREEN, MARGIN, 0.4);
    assert!(stepped_back.eye(SCREEN).holds(&wide) && stepped_back.zoom < 1.0);

    let endless = Rect::new(300.0, 200.0, 500.0, 90_000.0);
    let top = here.showing(endless, SCREEN, MARGIN, 1.0);
    assert_eq!(top.zoom, 1.0);
    assert!(close(top.eye(SCREEN).y, endless.y - 24.0));
}

#[test]
fn something_new_is_seen_whole_with_what_it_is_about() {
    let work = Rect::new(0.0, 0.0, 700.0, 600.0);
    let here = Camera {
        x: 350.0,
        y: 300.0,
        zoom: 1.0,
    };
    let answer = Rect::new(724.0, 0.0, 500.0, 600.0);
    let both = here.making_room(answer, Some(work), SCREEN, MARGIN, 0.9);
    assert_eq!(both.zoom, 1.0);
    assert!(both.eye(SCREEN).holds(&work) && both.eye(SCREEN).holds(&answer));

    let too_wide = Rect::new(724.0, 0.0, 1300.0, 600.0);
    let new_first = here.making_room(too_wide, Some(work), SCREEN, MARGIN, 0.9);
    assert!(new_first.eye(SCREEN).holds(&too_wide));
    assert!(new_first.eye(SCREEN).touches(&work));
}

/// A place as wide as this, for text of the usual size.
fn table(width: f64) -> Table {
    Table {
        width,
        most: 1116.0,
        least: 460.0,
        head: 112.0,
        front: 560.0,
        foot: 72.0,
        sheet: Size { w: 190.0, h: 132.0 },
        gap: Size { w: 40.0, h: 24.0 },
    }
}

#[test]
fn width_goes_to_more_columns_and_not_to_longer_lines() {
    let widths = |width: f64, things: usize| -> Vec<f64> {
        let size = Size { w: 700.0, h: 440.0 };
        let slots = table(width).arrange(&vec![size; things]);
        let top = slots.iter().filter(|slot| slot.rect.y == 112.0);
        top.map(|slot| slot.rect.w).collect()
    };
    assert_eq!(widths(1188.0, 1), [1116.0]);
    assert_eq!(widths(3192.0, 1), [1116.0]);
    assert_eq!(widths(1188.0, 2), [688.0, 460.0]);
    assert_eq!(widths(1336.0, 2), [836.0, 460.0]);
    assert_eq!(widths(1782.0, 2), [1116.0, 626.0]);
    assert_eq!(widths(1782.0, 3), [1116.0, 626.0]);
    assert_eq!(widths(3192.0, 2), [1116.0, 1116.0]);
    assert_eq!(widths(3192.0, 3), [1116.0, 1116.0, 880.0]);
    assert_eq!(widths(3192.0, 9).len(), 4);
    assert!(table(3192.0).has_room(2) && !table(1782.0).has_room(2));
    assert!(table(1782.0).has_room(1) && !table(1336.0).has_room(1));

    let page = Size { w: 9000.0, h: 1.0 };
    let code = Size { w: 700.0, h: 440.0 };
    let slots = table(3192.0).arrange(&[code, page]);
    assert_eq!(slots[1].rect.right(), 3192.0);
}

#[test]
fn whatever_else_a_place_holds_the_work_keeps_its_height() {
    let sizes = [Size { w: 516.0, h: 394.0 }; 4];
    let read_as_it_is = |front: f64, things: usize| {
        let table = Table {
            front,
            ..table(1336.0)
        };
        let slots = table.arrange(&sizes[..things]);
        assert_eq!(slots[0].rect.bottom(), front);
        assert!(slots[..2].iter().all(|slot| slot.rect.h >= 160.0));
        assert!(things == 2 || slots[2].rect.bottom() == front);
        assert!(things == 2 || slots[2].rect.x == slots[1].rect.x);
        slots.iter().filter(|slot| slot.scale == 1.0).count()
    };
    let counts = [2, 3, 4];
    assert_eq!(counts.map(|things| read_as_it_is(560.0, things)), [2, 3, 2]);
    // Too low for two that are used one above the other.
    assert_eq!(counts.map(|things| read_as_it_is(460.0, things)), [2, 2, 2]);
}

#[test]
fn the_work_gives_what_is_opened_beside_it_only_as_much_as_that_needs() {
    let size = Size { w: 700.0, h: 440.0 };
    let page = Size { w: 440.0, h: 280.0 };
    let place = |width: f64, front: f64, things: usize, open| {
        let table = Table {
            front,
            ..table(width)
        };
        table.arrange_with(&vec![size; things], things, open)
    };
    let rects = |slots: Vec<Slot>| -> Vec<(f64, f64, f64, f64)> {
        let told = |Slot { rect, .. }: Slot| (rect.x, rect.y, rect.w, rect.h);
        slots.into_iter().map(told).collect()
    };
    // The work is alone, and where there is room for both nothing changes.
    let alone = rects(place(1336.0, 612.0, 1, Some(page)));
    assert_eq!(alone, [(0.0, 112.0, 856.0, 500.0)]);
    for (width, things) in [(1782.0, 1), (3192.0, 1), (3192.0, 2)] {
        assert_eq!(
            place(width, 612.0, things, Some(page)),
            place(width, 612.0, things, None)
        );
    }
    // What stands beside it moves down, and the work keeps its size.
    let both = rects(place(1336.0, 612.0, 2, Some(page)));
    assert_eq!(
        both,
        [(0.0, 112.0, 836.0, 500.0), (876.0, 416.0, 460.0, 196.0)]
    );
    let wider = Size { w: 516.0, ..page };
    let both = rects(place(1336.0, 612.0, 2, Some(wider)));
    assert_eq!(
        both,
        [(0.0, 112.0, 780.0, 500.0), (820.0, 416.0, 516.0, 196.0)]
    );
    // In too little height nobody could use it, so it waits below everything.
    let waits = rects(place(1336.0, 560.0, 2, Some(page)));
    assert_eq!(waits[0], (0.0, 112.0, 836.0, 448.0));
    assert!(waits[1].1 > 560.0);
}

#[test]
fn something_new_waits_until_nobody_has_to_move_for_it() {
    let size = Size { w: 700.0, h: 440.0 };
    for (width, room) in [(1188.0, 0), (1336.0, 0), (1782.0, 2), (3192.0, 3)] {
        let table = table(width);
        for things in 1..5 {
            assert_eq!(table.has_room(things), things < room, "{things} at {width}");
        }
        let alone = table.arrange_with(&[size; 3], 1, None);
        assert_eq!(alone[0], table.arrange(&[size])[0]);
        assert!(alone[1..].iter().all(|slot| slot.rect.y > table.front));
    }
}

#[test]
fn what_is_done_stands_small_at_the_foot_and_takes_no_column() {
    let size = Size { w: 516.0, h: 394.0 };
    let place = |width: f64, sharing: usize, rest: usize, open: Option<Size>| {
        let table = Table {
            front: 996.0,
            ..table(width)
        };
        let slots = table.arrange_all(&vec![size; sharing + rest], sharing, rest, open);
        let columns = table.arrange(&vec![size; sharing]);
        for (at, column) in columns.iter().enumerate().take(slots.len() - rest) {
            assert_eq!(slots[at].rect.x, column.rect.x);
            assert!(open.is_some() || slots[at].rect.w == column.rect.w);
        }
        for (at, slot) in slots.iter().enumerate() {
            let covers = |other: &Slot| slot.rect.touches(&other.rect);
            assert!(!slots[at + 1..].iter().any(covers), "{width}: {slots:?}");
        }
        slots
    };
    // Below the last column, which gives up that much height. The work keeps all of its own.
    for (width, sharing) in [(1336.0, 2), (1782.0, 2), (1782.0, 3), (3192.0, 3)] {
        let slots = place(width, sharing, 2, None);
        assert_eq!(slots[0].rect.bottom(), 996.0);
        let last = slots[..sharing].last().unwrap().rect;
        for small in &slots[sharing..] {
            assert_eq!((small.rect.h, small.rect.bottom()), (132.0, 996.0));
            assert!(small.scale < 0.5 && small.rect.x >= last.x);
            assert_eq!(small.rect.y, last.bottom() + 24.0);
        }
    }
    // Beside work that stands alone, at the far end, where nothing else would like to be.
    for width in [1782.0, 3192.0] {
        let slots = place(width, 1, 2, None);
        assert_eq!(slots[2].rect.right(), width);
        assert_eq!(slots[2].rect.bottom(), 996.0);
    }
    // Something that was opened there comes first.
    let page = Size { w: 516.0, h: 640.0 };
    assert_eq!(place(1782.0, 1, 2, Some(page))[2].rect.bottom(), 996.0);
    let page = Size { w: 516.0, h: 884.0 };
    assert!(place(1782.0, 1, 2, Some(page))[2].rect.y > 996.0);
    // Too narrow for that: they wait below everything.
    assert!(place(1188.0, 1, 2, None)[1].rect.y > 996.0);
}

#[test]
fn things_in_a_place_share_it_without_covering_each_other() {
    for (width, count) in [1040.0, 1336.0, 1782.0, 2376.0, 3192.0, 4752.0]
        .into_iter()
        .flat_map(|width| (0..=14).map(move |count| (width, count)))
    {
        let table = table(width);
        let foot = Rect::new(0.0, table.front + table.gap.h, table.width, table.foot);
        let sizes: Vec<Size> = (0..count)
            .map(|index| Size {
                w: 500.0 + f64::from(index % 4) * 200.0,
                h: 640.0,
            })
            .collect();
        let rest = sizes.len() / 3;
        let slots = table.arrange_all(&sizes, sizes.len() - rest, rest, None);
        assert_eq!(slots.len(), sizes.len());
        let all = table.extent(&slots);
        let whole = Rect::new(0.0, 0.0, all.w, all.h);
        for (index, slot) in slots.iter().enumerate() {
            assert!(whole.holds(&slot.rect), "{count}: {slot:?} in {all:?}");
            assert!(slot.rect.y >= table.head && !slot.rect.touches(&foot));
            for other in &slots[index + 1..] {
                assert!(!slot.rect.touches(&other.rect), "{slot:?} {other:?}");
            }
        }
    }
}

#[test]
fn everything_is_as_large_as_it_can_be_at_once() {
    let cell = Size {
        w: 3000.0,
        h: 1800.0,
    };
    let sky = Size {
        w: 1440.0,
        h: 760.0,
    };
    let laid = [1, 2, 4, 9, 50].map(|count| columns(count, cell, sky, 1.0));
    assert_eq!(laid, [1, 2, 2, 3, 8]);
}
