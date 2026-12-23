use akash_figures::{Agenda, Block, Entry, Frame, Now, Row, Timetable, When, Written};
use akash_proto::Event;

use crate::support::{DAY, HOUR, NOW, chance, day, frames};

const MINUTE: i64 = 60_000;

fn at(from_today: i64, hour: i64, minute: i64) -> i64 {
    day(from_today) + hour * HOUR + minute * MINUTE
}

fn event(start_ms: i64, end_ms: i64) -> Event {
    Event {
        start_ms,
        end_ms,
        place: None,
        people: Vec::new(),
        detail: None,
    }
}

/// The rows of a list in a few words: "day 0, #1 past, free 240, now, #0".
fn list(events: &[Event], now_ms: i64) -> String {
    let now = Now { ms: now_ms, ..NOW };
    let events: Vec<&Event> = events.iter().collect();
    let rows = Agenda::of(&events, now).rows;
    let words = rows.iter().map(|row| match row {
        Row::Day { from_today, .. } => format!("day {from_today}"),
        Row::Free { from_ms, to_ms } => format!("free {}", (to_ms - from_ms) / MINUTE),
        Row::Now => "now".into(),
        Row::Event(entry) => {
            let when = match entry.when {
                When::Past => " past",
                When::Now => " on",
                When::Ahead => "",
            };
            format!("#{}{when}", entry.event)
        }
    });
    words.collect::<Vec<_>>().join(", ")
}

fn table(events: &[Event], days: impl IntoIterator<Item = i64>) -> Timetable {
    let events: Vec<&Event> = events.iter().collect();
    Timetable::of(&events, NOW, days, Frame::new(700.0, 480.0), 20.0)
}

#[test]
fn a_day_is_listed_in_order_with_its_free_time_and_now() {
    let events = [
        event(at(0, 14, 30), at(0, 15, 0)),
        event(at(0, 10, 0), at(0, 10, 30)),
        event(at(0, 17, 0), at(0, 18, 0)),
        event(at(1, 11, 0), at(1, 11, 30)),
    ];
    assert_eq!(
        list(&events, NOW.ms),
        "day 0, #1 past, free 240, #0 past, free 20, now, free 100, #2, day 1, #3"
    );
    let agenda = Agenda::of(&events.iter().collect::<Vec<_>>(), NOW);
    assert_eq!((agenda.next, agenda.days), (Some(2), vec![0, 1]));
}

#[test]
fn now_is_marked_only_where_it_says_something() {
    let today = [
        event(at(0, 10, 0), at(0, 11, 0)),
        event(at(0, 13, 0), at(0, 14, 0)),
    ];
    let at_hour = |hour| list(&today, at(0, hour, 30));
    assert_eq!(at_hour(8), "day 0, now, free 90, #0, free 120, #1");
    assert_eq!(at_hour(10), "day 0, #0 on, free 120, #1");
    assert_eq!(at_hour(15), "day 0, #0 past, free 120, #1 past, now");

    let around = [
        event(at(-1, 10, 0), at(-1, 11, 0)),
        event(at(1, 9, 0), at(1, 10, 0)),
    ];
    assert_eq!(list(&around, NOW.ms), "day -1, #0 past, now, day 1, #1");
    assert_eq!(list(&around[..1], NOW.ms), "day -1, #0 past");
    assert_eq!(list(&around[1..], NOW.ms), "day 1, #0");
}

#[test]
fn free_time_starts_when_everything_before_it_is_over() {
    let events = [
        event(at(1, 9, 0), at(1, 12, 0)),
        event(at(1, 10, 0), at(1, 10, 30)),
        event(at(1, 13, 0), at(1, 14, 0)),
        event(at(1, 14, 0), at(1, 15, 0)),
    ];
    assert_eq!(list(&events, NOW.ms), "day 1, #0, #1, free 60, #2, #3");
    let columns = table(&events, [1]).columns;
    let free = columns[0].free[0];
    assert_eq!((free.from_ms, free.to_ms), (at(1, 12, 0), at(1, 13, 0)));
    assert_eq!((free.y, free.height), (180.0, 60.0));
}

#[test]
fn whole_days_come_first_and_fill_no_hours() {
    let ways = [
        (at(1, 0, 0), at(2, 0, 0)),
        (at(1, 0, 0), at(1, 23, 59)),
        // Saved on the other side of a clock change.
        (at(0, 23, 0), at(1, 23, 0)),
        (at(1, 1, 0), at(2, 1, 0)),
    ];
    for (from, to) in ways {
        let events = [event(at(1, 9, 0), at(1, 10, 0)), event(from, to)];
        assert_eq!(list(&events, NOW.ms), "day 1, #1, #0");
        let entry = Entry::of(&events[1], NOW);
        assert_eq!((entry.all_day, entry.days), (true, 1));
        let columns = table(&events, 0..3).columns;
        let whole: Vec<_> = columns.iter().map(|c| c.all_day.as_slice()).collect();
        assert_eq!(whole, [&[] as &[usize], &[1], &[]]);
        assert_eq!(columns[1].blocks.len(), 1);
    }
}

#[test]
fn a_whole_day_hides_neither_now_nor_the_free_time() {
    let events = [
        event(at(0, 0, 0), at(1, 0, 0)),
        event(at(0, 10, 0), at(0, 11, 0)),
        event(at(0, 17, 0), at(0, 18, 0)),
    ];
    assert_eq!(
        list(&events, NOW.ms),
        "day 0, #0 on, #1 past, free 260, now, free 100, #2"
    );
}

#[test]
fn only_events_that_share_time_clash() {
    let events = [
        event(at(1, 0, 0), at(2, 0, 0)),
        event(at(1, 9, 0), at(1, 10, 0)),
        event(at(1, 10, 0), at(1, 11, 0)),
        event(at(1, 10, 30), at(1, 11, 30)),
        event(at(1, 11, 30), at(1, 12, 0)),
    ];
    let rows = Agenda::of(&events.iter().collect::<Vec<_>>(), NOW).rows;
    let listed = rows.iter().filter_map(|row| match row {
        Row::Event(entry) => Some((entry.event, entry.clashes_with?)),
        _ => None,
    });
    assert_eq!(listed.collect::<Vec<_>>(), [(2, 3), (3, 2)]);
    let columns = table(&events, [1]).columns;
    let drawn = columns[0].blocks.iter();
    let drawn = drawn.filter_map(|b| Some((b.event, b.clashes_with?)));
    assert_eq!(drawn.collect::<Vec<_>>(), [(2, 3), (3, 2)]);
}

#[test]
fn an_event_past_midnight_is_listed_once_and_drawn_on_both_days() {
    let events = [
        event(at(1, 22, 0), at(2, 2, 0)),
        event(at(2, 9, 0), at(2, 10, 0)),
    ];
    assert_eq!(list(&events, NOW.ms), "day 1, #0, day 2, free 420, #1");
    assert_eq!(Entry::of(&events[0], NOW).days, 2);

    let columns = table(&events, 1..3).columns;
    let (evening, night) = (columns[0].blocks[0], columns[1].blocks[0]);
    assert_eq!((evening.y, evening.height), (440.0, 40.0));
    assert_eq!((night.y, night.height), (0.0, 40.0));
    assert!(evening.goes_on && !evening.began_before);
    assert!(night.began_before && !night.goes_on);
}

#[test]
fn midnight_belongs_to_the_day_that_begins() {
    let events = [
        event(at(1, 22, 0), at(2, 0, 0)),
        event(at(2, 0, 0), at(2, 1, 0)),
        event(at(2, 0, 0), at(2, 0, 0)),
    ];
    assert_eq!(Entry::of(&events[0], NOW).days, 1);
    let columns = table(&events, 1..4).columns;
    let drawn: Vec<Vec<usize>> = columns
        .iter()
        .map(|c| c.blocks.iter().map(|b| b.event).collect())
        .collect();
    assert_eq!(drawn, [vec![0], vec![1, 2], vec![]]);
    let mut blocks = columns.iter().flat_map(|c| &c.blocks);
    assert!(blocks.all(|b| !b.began_before && !b.goes_on));
}

#[test]
fn a_long_trip_takes_the_whole_of_the_days_between() {
    let trip = [event(at(1, 18, 0), at(4, 9, 0))];
    let events: Vec<&Event> = trip.iter().collect();
    assert_eq!(Agenda::of(&events, NOW).days, [1, 2, 3, 4]);
    let columns = table(&trip, 1..5).columns;
    let shape: Vec<_> = columns
        .iter()
        .map(|c| (c.all_day.len(), c.blocks.len()))
        .collect();
    assert_eq!(shape, [(0, 1), (1, 0), (1, 0), (0, 1)]);
}

#[test]
fn events_at_the_same_time_share_the_width() {
    let events = [
        event(at(0, 9, 0), at(0, 12, 0)),
        event(at(0, 9, 0), at(0, 10, 0)),
        event(at(0, 10, 0), at(0, 11, 0)),
        event(at(0, 13, 0), at(0, 14, 0)),
    ];
    let blocks = &table(&events, [0]).columns[0].blocks;
    let across: Vec<_> = blocks.iter().map(|b| (b.x, b.width)).collect();
    assert_eq!(
        across,
        [(0.0, 350.0), (350.0, 350.0), (350.0, 350.0), (0.0, 700.0)]
    );
    let clashes: Vec<_> = blocks.iter().map(|b| b.clashes_with).collect();
    assert_eq!(clashes, [Some(1), Some(0), Some(0), None]);
}

#[test]
fn a_block_uses_the_room_its_neighbours_leave() {
    // Three at once, then one that only meets the longest of them.
    let events = [
        event(at(0, 9, 0), at(0, 14, 0)),
        event(at(0, 9, 0), at(0, 10, 0)),
        event(at(0, 9, 0), at(0, 10, 0)),
        event(at(0, 12, 0), at(0, 13, 0)),
    ];
    let blocks = &table(&events, [0]).columns[0].blocks;
    let last = blocks.last().unwrap();
    assert!((last.x - 700.0 / 3.0).abs() < 1e-9 && (last.width - 1400.0 / 3.0).abs() < 1e-9);
}

#[test]
fn one_after_the_other_is_not_side_by_side() {
    // Half an hour each, and exactly as tall as the least a block can be. Rounding must
    // not make two of them overlap.
    for hours in 8..=15 {
        let half = |i: i64| at(1, 9, 30 * i);
        let events: Vec<Event> = (0..2 * hours)
            .map(|i| event(half(i), half(i + 1)))
            .collect();
        let events: Vec<&Event> = events.iter().collect();
        let frame = Frame::new(300.0, 44.0 * hours as f64);
        let columns = Timetable::of(&events, NOW, [1], frame, 22.0).columns;
        let mut blocks = columns[0].blocks.iter();
        assert!(blocks.all(|b| b.width == 300.0), "{hours} hours");
    }
}

#[test]
fn blocks_never_cover_each_other_however_short_they_are() {
    for seed in 0..60 {
        let mut chance = chance(seed);
        let mut next = |most: f64| (chance.next().unwrap() * most) as i64;
        let events: Vec<Event> = (0..24)
            .map(|_| {
                let start = at(next(3.0), next(24.0), next(12.0) * 5);
                event(start, start + next(40.0) * 5 * MINUTE)
            })
            .collect();
        for column in table(&events, 0..3).columns {
            for (i, a) in column.blocks.iter().enumerate() {
                assert!(a.height >= 20.0 - 1e-6);
                assert!(a.y >= 0.0 && a.y + a.height <= 480.0 + 1e-6);
                assert!(a.x >= column.x && a.x + a.width <= column.x + column.width + 1e-6);
                for b in &column.blocks[i + 1..] {
                    let beside = a.x + a.width <= b.x + 1e-6 || b.x + b.width <= a.x + 1e-6;
                    let apart = a.y + a.height <= b.y + 0.02 || b.y + b.height <= a.y + 0.02;
                    assert!(beside || apart, "{a:?} {b:?}");
                }
            }
            for free in &column.free {
                let bottom = free.y + free.height - 1e-6;
                let clear = |b: &Block| b.y + b.height <= free.y || b.y >= bottom;
                assert!(free.height > 0.0 && free.from_ms < free.to_ms, "{free:?}");
                assert!(column.blocks.iter().all(clear), "{free:?}");
            }
        }
    }
}

#[test]
fn the_hours_drawn_are_a_working_day_and_whatever_goes_beyond_it() {
    let hours = |events: &[Event], most| -> Vec<u8> {
        let ticks = table(events, 0..7).hours(most);
        ticks.iter().map(|tick| tick.hour).collect()
    };
    assert_eq!(hours(&[], 9), [9, 10, 11, 12, 13, 14, 15, 16, 17]);
    assert_eq!(hours(&[], 4), [10, 12, 14, 16]);
    assert_eq!(hours(&[], 3), [9, 12, 15]);
    assert_eq!(hours(&[], 1), [12]);
    let evening = [event(at(2, 18, 30), at(2, 20, 15))];
    assert_eq!(hours(&evening, 7), [10, 12, 14, 16, 18, 20]);
    let night = [event(at(2, 22, 0), at(3, 3, 0))];
    assert_eq!(hours(&night, 7), [0, 4, 8, 12, 16, 20, 24]);
    assert_eq!(hours(&night, 5), [0, 6, 12, 18, 24]);
    assert_eq!(hours(&night, 2), [0, 12]);
}

#[test]
fn now_is_drawn_on_today_alone_and_only_among_the_hours_shown() {
    let now = |ms| {
        let now = Now { ms, ..NOW };
        let columns = Timetable::of(&[], now, -1..2, Frame::new(300.0, 80.0), 0.0).columns;
        columns.iter().map(|c| c.now).collect::<Vec<_>>()
    };
    assert_eq!(now(at(0, 13, 0)), [None, Some(40.0), None]);
    assert_eq!(now(at(0, 20, 0)), [None, None, None]);
}

#[test]
fn a_frame_without_room_still_gives_numbers() {
    let events = [
        event(at(0, 9, 0), at(0, 10, 0)),
        event(at(0, 23, 0), at(0, 23, 30)),
    ];
    let events: Vec<&Event> = events.iter().collect();
    for frame in frames() {
        for least in [0.0, 20.0, -20.0, f64::NAN, f64::INFINITY] {
            for column in Timetable::of(&events, NOW, 0..2, frame, least).columns {
                for block in column.blocks {
                    let numbers = [block.x, block.y, block.width, block.height];
                    assert!(numbers.iter().all(|n| n.is_finite()), "{block:?}");
                    assert!(block.width >= 0.0 && block.height >= 0.0, "{block:?}");
                }
            }
        }
    }
    let height = |least| {
        let table = Timetable::of(&events, NOW, [0], Frame::new(70.0, 150.0), least);
        table.columns[0].blocks[1].height
    };
    assert_eq!(
        (height(f64::NAN), height(4.0), height(20.0)),
        (5.0, 5.0, 20.0)
    );
}

#[test]
fn a_single_event_knows_how_far_along_it_is() {
    let talk = event(at(0, 15, 0), at(0, 17, 0));
    let entry = |hour| {
        Entry::of(
            &talk,
            Now {
                ms: at(0, hour, 0),
                ..NOW
            },
        )
    };
    assert_eq!((entry(14).when, entry(14).passed), (When::Ahead, 0.0));
    assert_eq!((entry(15).when, entry(15).passed), (When::Now, 0.0));
    assert_eq!((entry(16).when, entry(16).passed), (When::Now, 0.5));
    assert_eq!((entry(17).when, entry(17).passed), (When::Past, 1.0));
    // One that starts this minute is on, not next.
    assert_eq!(
        Agenda::of(
            &[&talk],
            Now {
                ms: at(0, 15, 0),
                ..NOW
            }
        )
        .next,
        None
    );
}

#[test]
fn lengths_are_written_as_a_person_says_them() {
    let length = |ms| Written::length(ms).to_string();
    assert_eq!(length(45 * MINUTE), "45 min");
    assert_eq!(length(150 * MINUTE), "2 h 30 min");
    assert_eq!(length(DAY), "1 day");
    assert_eq!(length(26 * HOUR), "26 h");
    assert_eq!(length(3 * DAY + HOUR), "3 days");
    // A minute before the next event, free time is still counted in minutes.
    assert_eq!(length(40_000), "1 min");
    assert_eq!(length(20_000), "0 min");
}

#[test]
fn times_that_cannot_be_right_still_give_a_list() {
    assert_eq!(list(&[], NOW.ms), "");
    assert_eq!(table(&[], []).columns, []);
    assert_eq!(table(&[], [i64::MIN, i64::MAX]).columns.len(), 2);
    // It ends before it starts, or has no length.
    let odd = [
        event(at(1, 9, 0), at(0, 9, 0)),
        event(at(1, 9, 0), at(1, 9, 0)),
    ];
    assert_eq!(list(&odd, NOW.ms), "day 1, #0, #1");
    assert_eq!(table(&odd, [1]).columns[0].blocks.len(), 2);

    let endless = [event(i64::MIN, i64::MAX), event(i64::MAX, i64::MIN)];
    let events: Vec<&Event> = endless.iter().collect();
    assert!(Agenda::of(&events, NOW).days.len() <= 2 * 366);
    assert_eq!(table(&endless, [0]).columns[0].all_day, [0]);
}
