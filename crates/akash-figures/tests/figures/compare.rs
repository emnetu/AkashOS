use akash_figures::{Compare, Frame, Line};
use akash_proto::{Metric, Rollup, Unit};

use crate::support::{
    DAY, FIRSTS, HOUR, awkward, daily, day, frames, inside, last, monthly, sales, sample,
};

const FRAME: Frame = Frame {
    left: 0.0,
    top: 0.0,
    width: 400.0,
    height: 80.0,
};

fn compare(metrics: &[&Metric], days: u16) -> Compare {
    Compare::of(metrics, last(days), FRAME).unwrap()
}

/// Which spots each stop has, by its day counted from today.
fn stops(compare: &Compare) -> Vec<(i64, Vec<Option<usize>>)> {
    let stops = compare.stops.iter();
    stops
        .map(|s| ((s.at_ms - day(0)) / DAY, s.spots.clone()))
        .collect()
}

#[test]
fn a_day_is_in_the_same_place_in_every_chart() {
    let (preorders, revenue) = (sample("Moth preorders"), sample("Preorder revenue"));
    let both = compare(&[&preorders, &revenue], 30);
    assert_eq!(both.stops.len(), 30);
    for (i, stop) in both.stops.iter().enumerate() {
        assert_eq!(both.nearest(stop.x + 3.0), i);
        for (line, spot) in both.lines.iter().flatten().zip(&stop.spots) {
            let spot = &line.spots[spot.unwrap()];
            assert_eq!((spot.x, spot.at_ms), (stop.x, stop.at_ms));
        }
    }
    // With its own scale, each looks as it does without the other.
    let alone = |metric| Line::of(metric, last(30), FRAME);
    assert_eq!(both.lines, [alone(&preorders), alone(&revenue)]);
}

#[test]
fn a_shorter_history_starts_where_its_days_are() {
    let both = compare(&[&sales([3.0; 40]), &sales([1.0, 2.0, 5.0])], 30);
    assert_eq!(both.stops.len(), 30);
    assert_eq!(both.stops[26].spots, [Some(26), None]);
    assert_eq!(both.stops[27].spots, [Some(27), Some(0)]);
    let short = both.lines[1].as_ref().unwrap();
    assert_eq!(short.spots[0].x, both.stops[27].x);
    assert_eq!(short.days(5), both.days(5));
}

#[test]
fn a_metric_with_nothing_to_show_leaves_its_place_empty() {
    let mut old = sales([1.0]);
    old.points[0].at_ms = day(-300);
    let both = compare(&[&old, &sales([2.0, 3.0])], 30);
    assert!(both.lines[0].is_none() && both.lines[1].is_some());
    assert_eq!(
        stops(&both),
        [(-1, vec![None, Some(0)]), (0, vec![None, Some(1)])]
    );
    assert_eq!(Compare::of(&[&old], last(30), FRAME), None);
    assert_eq!(Compare::of(&[], last(30), FRAME), None);
}

#[test]
fn a_week_is_there_on_each_of_its_days() {
    let mut weekly = daily(Unit::Percent, Rollup::Mean, [1.0, 2.0, 3.0]);
    weekly.step_ms = 7 * DAY;
    for (point, from_today) in weekly.points.iter_mut().zip([-16, -9, -2]) {
        point.at_ms = day(from_today);
    }
    // Nobody counted sales on the day the second week began.
    let mut values = [5.0; 20];
    values[10] = f64::NAN;
    let both = compare(&[&sales(values), &weekly], 14);
    let days = (-13..=0).map(|day: i64| {
        let sold = (day != -9).then(|| (day + 13 - i64::from(day > -9)) as usize);
        let week = match day {
            ..-9 => None,
            -9..-2 => Some(0),
            _ => Some(1),
        };
        (day, vec![sold, week])
    });
    assert_eq!(stops(&both), days.collect::<Vec<_>>());
}

/// Recorded every so many hours, the first time at `from_ms`.
fn every(hours: i64, from_ms: i64, count: usize) -> Metric {
    let mut metric = sales(vec![1.0; count]);
    metric.step_ms = hours * HOUR;
    for (point, i) in metric.points.iter_mut().zip(0..) {
        point.at_ms = from_ms + i * hours * HOUR;
    }
    metric
}

#[test]
fn an_hour_belongs_to_the_day_it_is_in() {
    // Ten minutes before each hour, for two days. The first day begins without one.
    let hourly = every(1, day(-2) + HOUR * 5 / 6, 48);
    let both = compare(&[&sales([7.0, 8.0, 9.0]), &hourly], 3);
    assert_eq!(both.stops.len(), 49);
    for (stop, hours) in both.stops.iter().zip(0usize..) {
        let days_in = (stop.at_ms - day(-2)) / DAY;
        assert_eq!(stop.spots, [Some(days_in as usize), hours.checked_sub(1)]);
    }
}

#[test]
fn the_newest_recording_is_at_the_edge_whichever_metric_has_it() {
    // At 14:50 and at 15:00.
    let hourly = every(1, day(0) + HOUR * 5 / 6, 15);
    let rarer = every(3, day(0), 6);
    let both = compare(&[&hourly, &rarer], 1);
    let end = both.stops.last().unwrap();
    assert_eq!((end.x, end.at_ms), (400.0, day(0) + 15 * HOUR));
    assert_eq!(end.spots, [Some(14), Some(5)]);
}

#[test]
fn a_month_begins_on_its_first_day() {
    let days = sales([5.0; 170]);
    let mut no_march = monthly();
    no_march.points.remove(2);
    for (from_today, spots) in stops(&compare(&[&days, &no_march], 366)) {
        let month = FIRSTS.iter().rposition(|first| *first <= from_today);
        let month = month.filter(|i| *i != 2).map(|i| i - usize::from(i > 2));
        assert_eq!(spots[1], month, "{from_today}, without March");
    }

    let both = compare(&[&days, &monthly()], 366);
    assert_eq!(both.stops.len(), 170);
    for (from_today, spots) in stops(&both) {
        let month = FIRSTS.iter().rposition(|first| *first <= from_today);
        assert_eq!(spots[1], month, "{from_today}");
    }
    let months = &both.lines[1].as_ref().unwrap().spots;
    for (month, first) in months.iter().zip(FIRSTS) {
        assert_eq!(month.x, both.stops[(first + 169) as usize].x);
    }
}

#[test]
fn weeks_that_begin_on_different_days_each_have_their_own() {
    let mondays = every(7 * 24, day(-18), 3);
    let thursdays = every(7 * 24, day(-15), 3);
    let both = compare(&[&mondays, &thursdays], 30);
    assert_eq!(
        stops(&both),
        [
            (-18, vec![Some(0), None]),
            (-15, vec![Some(0), Some(0)]),
            (-11, vec![Some(1), Some(0)]),
            (-8, vec![Some(1), Some(1)]),
            (-4, vec![Some(2), Some(1)]),
            (-1, vec![Some(2), Some(2)]),
        ]
    );
}

#[test]
fn an_hour_is_one_stop_even_if_the_clocks_disagree() {
    let sharp = every(1, day(0), 12);
    let mut late = every(1, day(0), 12);
    for (point, seconds) in late.points.iter_mut().zip([2, 0, 9, 1].into_iter().cycle()) {
        point.at_ms += seconds * 1000;
    }
    for metrics in [[&sharp, &late], [&late, &sharp]] {
        let both = compare(&metrics, 1);
        let same = (0..12).map(|hour| vec![Some(hour); 2]);
        assert!(both.stops.iter().map(|s| s.spots.clone()).eq(same));
    }
}

#[test]
fn nothing_awkward_reaches_the_charts() {
    let all = awkward();
    for (i, (name, one)) in all.iter().enumerate() {
        // One recorded every hour, and one that is odd in another way.
        for (other_name, other) in [&all[all.len() - 1], &all[(i + 1) % all.len()]] {
            for frame in frames() {
                for days in [1, 30, 366] {
                    let Some(both) = Compare::of(&[one, other], last(days), frame) else {
                        continue;
                    };
                    let name = format!("{name}, {other_name}, {frame:?}, {days} days");
                    let mut stops = both.stops.windows(2);
                    assert!(stops.all(|s| s[0].at_ms < s[1].at_ms), "{name}");
                    let mut stops = both.stops.iter();
                    assert!(stops.all(|s| inside(frame, (s.x, frame.top))), "{name}");
                    for (i, line) in both.lines.iter().enumerate() {
                        let mut found: Vec<usize> =
                            both.stops.iter().filter_map(|s| s.spots[i]).collect();
                        found.dedup();
                        let spots = line.as_ref().map_or(&[][..], |line| &line.spots);
                        assert!(found.into_iter().eq(0..spots.len()), "{name}");
                        assert!(spots.iter().all(|s| inside(frame, (s.x, s.y))), "{name}");
                    }
                }
            }
        }
    }
}
