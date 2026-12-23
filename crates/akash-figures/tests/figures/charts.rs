use akash_figures::{Bars, Compare, Frame, Line, Reading, TimeTick};
use akash_proto::{Metric, Rollup, Unit};

use crate::support::{
    DAY, FIRSTS, HOUR, awkward, chance, daily, day, frames, inside, last, monthly, sales, sample,
};

const NAN: f64 = f64::NAN;

fn line(metric: &Metric, days: u16) -> Line {
    Line::of(metric, last(days), Frame::new(400.0, 160.0)).unwrap()
}

/// Points along each stroke of a path. A curve gives 20 for each piece.
fn strokes(path: &str) -> Vec<Vec<(f64, f64)>> {
    let mut strokes: Vec<Vec<(f64, f64)>> = Vec::new();
    let starts: Vec<usize> = path
        .char_indices()
        .filter(|(_, c)| "MChVZ".contains(*c))
        .map(|(i, _)| i)
        .collect();
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(path.len());
        let n: Vec<f64> = path[start + 1..end]
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        if path[*start..].starts_with('M') {
            strokes.push(vec![(n[0], n[1])]);
            continue;
        }
        let stroke = strokes.last_mut().unwrap();
        let (x, y) = *stroke.last().unwrap();
        match &path[*start..=*start] {
            "h" => stroke.push((x + n[0], y)),
            "V" => stroke.push((x, n[0])),
            "C" => stroke.extend((1..=20).map(|i| {
                let t = f64::from(i) / 20.0;
                let along = |a: f64, b: f64, c: f64, d: f64| {
                    let u = 1.0 - t;
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                (along(x, n[0], n[2], n[4]), along(y, n[1], n[3], n[5]))
            })),
            _ => {}
        }
    }
    strokes
}

/// How many separate strokes a path has.
fn count(path: &str) -> usize {
    strokes(path).len()
}

#[test]
fn a_curve_meets_every_value_and_stays_between_neighbours() {
    for seed in 0..40 {
        let values = chance(seed).take(30).map(|n| (n * n * 90.0).round());
        let line = line(&daily(Unit::Count, Rollup::Last, values), 30);
        let curve = strokes(&line.path).remove(0);
        assert_eq!(curve.len(), 29 * 20 + 1);
        // Coordinates are written to a hundredth of a pixel.
        let slack = 0.011;
        for (i, piece) in curve.windows(21).step_by(20).enumerate() {
            let (from, to) = (&line.spots[i], &line.spots[i + 1]);
            assert!((piece[0].1 - from.y).abs() < slack && (piece[20].1 - to.y).abs() < slack);
            for step in piece.windows(2) {
                assert!(step[1].0 >= step[0].0, "goes backwards");
                assert!(step[1].1 >= from.y.min(to.y) - slack, "overshoots");
                assert!(step[1].1 <= from.y.max(to.y) + slack, "overshoots");
            }
        }
    }
}

#[test]
fn a_curve_has_no_corners() {
    let line = line(&sample("Visit to preorder"), 30);
    let pieces: Vec<Vec<f64>> = line
        .path
        .split('C')
        .skip(1)
        .map(|piece| piece.split(' ').map(|n| n.parse().unwrap()).collect())
        .collect();
    for pair in pieces.windows(2) {
        let (into, out) = (&pair[0], &pair[1]);
        let arrives = (into[5] - into[3]) / (into[4] - into[2]);
        let leaves = (out[1] - into[5]) / (out[0] - into[4]);
        assert!((arrives - leaves).abs() < 0.01);
    }
}

#[test]
fn missing_days_break_the_line_and_leave_room_for_themselves() {
    let metric = daily(
        Unit::Percent,
        Rollup::Mean,
        [1.0, 2.0, NAN, NAN, 3.0, NAN, 4.0, 5.0],
    );
    let line = line(&metric, 30);
    assert_eq!(line.spots.len(), 5);
    let across: Vec<f64> = line.spots.iter().map(|spot| spot.x * 7.0 / 400.0).collect();
    for (x, day) in across.iter().zip([0.0, 1.0, 4.0, 6.0, 7.0]) {
        assert!((x - day).abs() < 1e-9);
    }
    // Two lines, and a dot for the day on its own between them.
    assert_eq!((count(&line.path), count(&line.gaps)), (3, 2));
    assert_eq!(count(&line.area), 2);
}

#[test]
fn a_day_that_is_not_over_is_a_tail() {
    let values = [3.0, 4.0, 5.0, 1.0];
    let total = line(&sales(values), 4);
    assert!(total.spots[3].unfinished);
    let end = |path: &str| *strokes(path).last().unwrap().last().unwrap();
    assert!((end(&total.path).0 - total.spots[2].x).abs() < 0.01);
    assert!((end(&total.tail).0 - total.spots[3].x).abs() < 0.01);
    assert!((end(&total.area).0 - total.spots[2].x).abs() < 0.01);

    let level = line(&daily(Unit::Percent, Rollup::Mean, values), 4);
    assert_eq!(level.tail, "");
    assert!((end(&level.path).0 - 400.0).abs() < 0.01);
}

#[test]
fn a_single_day_is_a_dot_in_the_middle() {
    let line = line(&daily(Unit::Hours, Rollup::Last, [7.0]), 30);
    assert_eq!(line.spots[0].x, 200.0);
    assert_eq!(line.path, format!("M200 {}h0", line.spots[0].y));
    assert_eq!((line.gaps.as_str(), line.area.as_str()), ("", ""));
    assert_eq!(line.nearest(3.0), 0);
}

#[test]
fn a_total_starts_from_zero_and_a_level_does_not_have_to() {
    let total = line(&sales([90.0, 95.0, 100.0]), 3);
    assert_eq!((total.scale.low, total.baseline), (0.0, 160.0));

    let level = line(&sample("Newsletter readers"), 30);
    assert!(level.scale.low > 2000.0);
    let lowest = level.spots.iter().map(|spot| spot.y).fold(0.0, f64::max);
    assert!(lowest < 150.0, "the lowest day would look like zero");
    assert_eq!(level.baseline, 160.0);

    let net = Unit::Currency { code: "USD".into() };
    let net = line(&daily(net, Rollup::Sum, [-50.0, 50.0, 25.0]), 3);
    assert_eq!(net.baseline, 80.0);
    assert_eq!(
        net.ticks(3).iter().map(|t| t.value).collect::<Vec<_>>(),
        [-50.0, 0.0, 50.0]
    );
}

#[test]
fn a_steady_series_looks_steady() {
    let line = line(
        &daily(Unit::Percent, Rollup::Mean, [50.0, 50.1, 49.9, 50.0]),
        4,
    );
    let highest = line
        .spots
        .iter()
        .map(|spot| spot.y)
        .fold(f64::MAX, f64::min);
    let lowest = line.spots.iter().map(|spot| spot.y).fold(0.0, f64::max);
    assert!(lowest - highest < 10.0);
}

#[test]
fn a_goal_line_says_what_one_bar_has_to_reach() {
    let mut week = sales([12.0, 9.8, 10.0, 0.0, 11.0, 7.0, 3.0]);
    week.goal = Some(10.0);
    let met = |metric: &Metric| {
        let bars = Bars::of(metric, last(7), Frame::new(600.0, 160.0), 6.0).unwrap();
        assert_eq!(bars.aim.unwrap().to_string(), "10");
        bars.bars.iter().map(|bar| bar.met).collect::<Vec<_>>()
    };
    assert_eq!(met(&week), [true, false, true, false, true, false, false]);

    // Where less is better the low ones count, but today can still go over.
    week.higher_is_better = false;
    assert_eq!(met(&week), [false, true, true, true, false, true, false]);

    let mut year = sales(vec![1.0; 364]);
    year.goal = Some(1.0);
    let bars = Bars::of(&year, last(364), Frame::new(300.0, 160.0), 4.0).unwrap();
    let days = bars.each_ms / DAY;
    assert!(days > 1);
    assert_eq!(bars.aim.unwrap().to_string(), days.to_string());
}
#[test]
fn the_goal_is_always_in_sight() {
    let sleep = line(&sample("Sleep"), 7);
    let goal = sleep.goal.unwrap();
    assert!((0.0..=160.0).contains(&goal));
    assert!(sleep.spots.iter().all(|spot| spot.y > goal));
}

#[test]
fn ticks_are_round_few_and_written_alike() {
    let texts = |metric: &Metric, days, most| -> Vec<String> {
        let ticks = line(metric, days).ticks(most);
        assert!(ticks.iter().all(|tick| (0.0..=160.0).contains(&tick.y)));
        ticks.iter().map(|tick| tick.text.to_string()).collect()
    };
    assert_eq!(texts(&sample("Moth preorders"), 30, 3), ["0", "20", "40"]);
    assert_eq!(
        texts(&sample("Preorder revenue"), 30, 3),
        ["$0", "$5k", "$10k"]
    );
    assert_eq!(
        texts(&sample("Visit to preorder"), 30, 4),
        ["0%", "1%", "2%", "3%"]
    );
    assert_eq!(texts(&sample("Owner rating"), 30, 3), ["4.0", "4.5", "5.0"]);
    assert_eq!(texts(&sample("Sleep"), 7, 3), ["6 h", "7 h"]);
    assert_eq!(texts(&sales([0.0; 9]), 9, 3), ["0"]);
    // Nobody sells half a lamp.
    assert_eq!(texts(&sales([0.0, 1.0, 1.0]), 3, 5), ["0", "1"]);
    assert_eq!(texts(&sample("Site visits"), 30, 1), ["2,000"]);
    assert!(texts(&sample("Site visits"), 30, 0).is_empty());
}

#[test]
fn days_are_named_at_midnight_with_today_among_them() {
    let days = |days, most| -> Vec<i64> {
        let line = line(&sales([1.0; 90]), days);
        let named = line.days(most);
        assert!(named.len() <= most);
        for tick in &named {
            let spot = line.spots.iter().find(|spot| spot.at_ms == tick.at_ms);
            assert_eq!(spot.unwrap().x, tick.x);
        }
        named.iter().map(|t| (t.at_ms - day(0)) / DAY).collect()
    };
    assert_eq!(days(7, 7), [-6, -5, -4, -3, -2, -1, 0]);
    assert_eq!(days(7, 4), [-6, -4, -2, 0]);
    // Four Mondays. Then the first of each month, as there are too many Mondays.
    assert_eq!(days(30, 5), [-25, -18, -11, -4]);
    assert_eq!(days(90, 4), [-74, -44, -13]);
    assert_eq!(days(30, 1), [0]);
}

#[test]
fn a_month_is_named_by_the_day_it_was_recorded_on() {
    let (metric, frame) = (monthly(), Frame::new(400.0, 160.0));
    let line = line(&metric, 180);
    let bars = Bars::of(&metric, last(180), frame, 2.0).unwrap();
    let both = Compare::of(&[&metric, &metric], last(180), frame).unwrap();
    let days = |ticks: Vec<TimeTick>| -> Vec<i64> {
        ticks.iter().map(|t| (t.at_ms - day(0)) / DAY).collect()
    };
    for ticks in [line.days(6), bars.days(6), both.days(6)] {
        assert_eq!(days(ticks), FIRSTS);
    }
    assert_eq!(days(line.days(3)), [FIRSTS[1], FIRSTS[3], FIRSTS[5]]);
    let stops = both.stops.iter().map(|stop| (stop.x, stop.at_ms));
    assert!(stops.eq(line.spots.iter().map(|spot| (spot.x, spot.at_ms))));
}

#[test]
fn a_recording_that_came_early_or_late_is_where_its_day_is() {
    let mut weekly = sales([4.0, 6.0, 5.0]);
    weekly.step_ms = 7 * DAY;
    for (point, from_today) in weekly.points.iter_mut().zip([-16, -4, 0]) {
        point.at_ms = day(from_today);
    }
    let line = line(&weekly, 28);
    let places: Vec<f64> = line.spots.iter().map(|spot| spot.x).collect();
    assert_eq!(places, [0.0, 300.0, 400.0]);
    assert_eq!(line.gaps, "");
}

#[test]
fn a_recording_that_starts_at_noon_is_named_too() {
    let mut metric = sales([1.0, 2.0]);
    metric.step_ms = 36 * HOUR;
    metric.points[0].at_ms = day(-2) + 12 * HOUR;
    let line = Line::of(&metric, last(1).ending(1), Frame::new(400.0, 160.0)).unwrap();
    assert_eq!(line.days(5).len(), 1);
}

#[test]
fn a_stray_date_does_not_make_work_of_billions_of_days() {
    let mut stray = sales([1.0, 2.0]);
    stray.points[1].at_ms = i64::MAX / 10;
    let metrics = [&sales([1.0, 2.0]), &stray];
    let both = Compare::of(&metrics, last(30), Frame::new(400.0, 160.0)).unwrap();
    assert_eq!(both.days(5).len(), 2);
}

#[test]
fn a_pointer_finds_the_closest_day() {
    let line = line(&sales([1.0; 5]), 5);
    let found = [-50.0, 0.0, 49.0, 51.0, 399.0, 900.0, NAN].map(|x| line.nearest(x));
    assert_eq!(found, [0, 0, 0, 1, 4, 4, 0]);
}

#[test]
fn a_narrow_line_keeps_its_shape_and_every_marked_day() {
    let mut values: Vec<f64> = chance(9).take(366).map(|n| 40.0 + n * 9.0).collect();
    values[100] = 90.0;
    values[200] = 5.0;
    let metric = daily(Unit::Count, Rollup::Mean, values);
    let narrow = Line::of(&metric, last(366), Frame::new(80.0, 30.0)).unwrap();
    assert_eq!(narrow.spots.len(), 366);
    assert!(narrow.path.matches('C').count() <= 42);
    let curve = strokes(&narrow.path).remove(0);
    for (index, day) in [(narrow.best, 100), (narrow.worst, 200)] {
        assert_eq!(index, Some(day));
        let spot = &narrow.spots[day];
        let met = |(x, y): &(f64, f64)| (x - spot.x).abs() < 0.01 && (y - spot.y).abs() < 0.01;
        assert!(curve.iter().any(met));
    }
    let wide = Line::of(&metric, last(366), Frame::new(900.0, 30.0)).unwrap();
    assert_eq!(wide.path.matches('C').count(), 365);
}

#[test]
fn the_picture_points_at_the_days_the_words_name() {
    for (name, metric) in awkward() {
        for days in [1, 7, 30, 90] {
            let Some(reading) = Reading::of(&metric, last(days)) else {
                continue;
            };
            let line = line(&metric, days);
            let at = |spot: Option<usize>| spot.map(|i| line.spots[i].at_ms);
            assert_eq!(at(line.best), reading.best.map(|mark| mark.at_ms), "{name}");
            assert_eq!(
                at(line.worst),
                reading.worst.map(|mark| mark.at_ms),
                "{name}"
            );
            assert_eq!(at(line.moment), reading.moment.map(|m| m.at_ms), "{name}");
            assert_eq!(line.spots.len(), reading.recorded, "{name}");
        }
    }
}

#[test]
fn nothing_awkward_reaches_the_drawing() {
    for (name, metric) in awkward() {
        for frame in frames() {
            for days in [1, 7, 366] {
                let Some(line) = Line::of(&metric, last(days), frame) else {
                    continue;
                };
                let inside = |point| inside(frame, point);
                assert!(
                    line.spots.iter().all(|s| inside((s.x, s.y))),
                    "{name} {frame:?}"
                );
                for path in [&line.path, &line.gaps, &line.tail, &line.area] {
                    let points = strokes(path).concat();
                    assert!(points.into_iter().all(inside), "{name} {frame:?} {path}");
                }
                let named = line.ticks(4).into_iter().map(|t| (frame.left, t.y));
                let days = line.days(4).into_iter().map(|t| (t.x, frame.top));
                let goal = line.goal.map(|y| (frame.left, y));
                assert!(
                    named.chain(days).chain(goal).all(inside),
                    "{name} {frame:?}"
                );
            }
        }
    }
}
