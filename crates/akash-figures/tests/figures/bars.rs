use akash_figures::{Bars, Frame, Reading};
use akash_proto::{Metric, Rollup, Unit};

use crate::support::{
    DAY, HOUR, awkward, daily, day, frames, inside, last, monthly, sales, sample,
};

const NAN: f64 = f64::NAN;

fn bars(metric: &Metric, days: u16, width: f64) -> Bars {
    Bars::of(metric, last(days), Frame::new(width, 160.0), 2.0).unwrap()
}

fn close(found: impl IntoIterator<Item = f64>, expected: &[f64]) {
    let found: Vec<f64> = found.into_iter().collect();
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for (a, b) in found.iter().zip(expected) {
        assert!((a - b).abs() < 1e-9, "{found:?} {expected:?}");
    }
}

/// The first and last day of each bar, counted from today.
fn spans(chart: &Bars) -> Vec<(i64, i64)> {
    let from_today = |ms: i64| (ms - day(0)) / DAY;
    let bars = chart.bars.iter();
    bars.map(|b| (from_today(b.from_ms), from_today(b.to_ms)))
        .collect()
}

#[test]
fn a_day_has_a_bar_as_high_as_its_value() {
    let chart = bars(&sales([10.0, 0.0, NAN, 40.0, 20.0]), 30, 400.0);
    close(chart.bars.iter().map(|b| b.x), &[0.0, 80.4, 241.2, 321.6]);
    close(
        chart.bars.iter().map(|b| b.height),
        &[40.0, 0.0, 160.0, 80.0],
    );
    assert!(chart.bars.iter().all(|b| b.y + b.height == chart.baseline));
    assert_eq!(chart.bars[3].x + chart.bars[3].width, 400.0);
    assert_eq!(spans(&chart), [(-4, -4), (-3, -3), (-1, -1), (0, 0)]);
    let unfinished = chart.bars.iter().map(|b| b.unfinished);
    assert!(unfinished.eq([false, false, false, true]));
    assert!(chart.bars.iter().all(|b| !b.partial));
}

#[test]
fn where_days_are_too_thin_a_bar_is_a_week_that_ends_on_the_last_day() {
    let metric = sales((1..=40).map(f64::from));
    let chart = bars(&metric, 30, 100.0);
    assert_eq!(chart.each_ms, 7 * DAY);
    assert_eq!(
        spans(&chart),
        [(-29, -28), (-27, -21), (-20, -14), (-13, -7), (-6, 0)]
    );
    let partial = chart.bars.iter().map(|b| b.partial);
    assert!(partial.eq([true, false, false, false, false]));
    assert!(chart.bars[4].unfinished && !chart.bars[3].unfinished);
    let total: f64 = chart.bars.iter().map(|b| b.value).sum();
    assert_eq!(total, Reading::of(&metric, last(30)).unwrap().value);

    let window = last(14).ending(3);
    let earlier = Bars::of(&metric, window, Frame::new(30.0, 160.0), 2.0).unwrap();
    assert_eq!(spans(&earlier), [(-16, -10), (-9, -3)]);
    assert!(earlier.bars.iter().all(|b| !b.unfinished && !b.partial));
}

#[test]
fn bars_get_longer_until_they_are_wide_enough() {
    let year = sales([1.0; 366]);
    for (width, days) in [
        (2200.0, 1),
        (400.0, 7),
        (180.0, 14),
        (100.0, 28),
        (30.0, 91),
    ] {
        let chart = bars(&year, 366, width);
        assert_eq!(chart.each_ms, days * DAY, "{width}");
        assert!(chart.bars.iter().all(|b| b.width >= 4.0));
    }
    let mut every_three_days = sales([1.0; 100]);
    every_three_days.step_ms = 3 * DAY;
    assert_eq!(bars(&every_three_days, 366, 100.0).each_ms, 6 * DAY);
    assert_eq!(bars(&monthly(), 180, 20.0).bars.len(), 2);
    let no_room = Bars::of(&year, last(366), Frame::new(400.0, 160.0), 900.0).unwrap();
    assert!(no_room.bars.len() > 1 && no_room.bars.iter().all(|b| b.width > 0.0));

    let (_, hourly) = awkward().pop().unwrap();
    for (days, width, hours) in [(1, 400.0, 1), (2, 150.0, 2), (2, 60.0, 6), (7, 60.0, 24)] {
        let chart = bars(&hourly, days, width);
        assert_eq!(chart.each_ms, hours * HOUR, "{days} days, {width}");
        // These are recorded at 20 past, and a bar starts with the clock.
        let starts = chart.bars[1..].iter().map(|b| b.from_ms - day(0));
        assert!(
            starts
                .into_iter()
                .all(|ms| ms.rem_euclid(hours * HOUR) == HOUR / 3)
        );
    }
}

#[test]
fn a_bar_for_each_day_points_at_the_days_the_words_name() {
    for (name, metric) in awkward() {
        for days in [1, 7, 30] {
            let Some(reading) = Reading::of(&metric, last(days)) else {
                continue;
            };
            let chart = bars(&metric, days, 5000.0);
            assert_eq!(chart.each_ms, metric.step_ms);
            let at = |bar: Option<usize>| bar.map(|i| chart.bars[i].from_ms);
            let named = |mark: Option<akash_figures::Mark>| mark.map(|m| m.at_ms);
            assert_eq!(at(chart.best), named(reading.best), "{name}");
            assert_eq!(at(chart.worst), named(reading.worst), "{name}");
            assert_eq!(at(chart.moment), reading.moment.map(|m| m.at_ms), "{name}");
        }
    }
}

#[test]
fn a_longer_bar_is_marked_for_what_it_shows() {
    let preorders = sample("Moth preorders");
    let chart = bars(&preorders, 90, 300.0);
    let values: Vec<f64> = chart.bars.iter().map(|b| b.value).collect();
    assert_eq!(chart.best, Some(values.len() - 1));
    // The oldest is lower, but it has only six days.
    assert!(chart.bars[0].partial && values[0] < values[1]);
    assert_eq!(chart.worst, Some(1));

    // Of losses, the two days of the oldest bar are the least, and this week is not over.
    let losses = sales((1..=30).map(|lost| -f64::from(lost)));
    let chart_of_losses = bars(&losses, 30, 100.0);
    assert_eq!(chart_of_losses.bars.len(), 5);
    assert_eq!(
        (chart_of_losses.best, chart_of_losses.worst),
        (Some(1), Some(3))
    );

    // Two bad days drown in a good week. The busiest day lifts its week.
    assert!(Reading::of(&preorders, last(90)).unwrap().moment.is_some());
    assert_eq!(chart.moment, None);
    let visits = bars(&sample("Site visits"), 90, 300.0);
    let (from, to) = spans(&visits)[visits.moment.unwrap()];
    assert!((from..=to).contains(&-12));
}

#[test]
fn a_goal_is_for_as_many_days_as_a_bar_has() {
    let level = |rollup, width| {
        let mut metric = daily(Unit::Count, rollup, [10.0; 28]);
        metric.goal = Some(10.0);
        let chart = bars(&metric, 28, width);
        let last = chart.bars.last().unwrap();
        (chart.each_ms / DAY, (chart.goal.unwrap() - last.y).abs())
    };
    for rollup in [Rollup::Sum, Rollup::Mean] {
        assert_eq!(level(rollup, 400.0), (1, 0.0));
        assert_eq!(level(rollup, 100.0), (7, 0.0));
    }
}

#[test]
fn a_bar_that_just_meets_the_goal_ends_on_its_line() {
    let mut metric = sales([7.0, -4.0]);
    metric.goal = Some(7.0);
    for tenths in 400..2000 {
        let frame = Frame::new(400.0, f64::from(tenths) / 10.0).inset(3.3, 0.0, 3.3, 0.0);
        let chart = Bars::of(&metric, last(2), frame, 2.0).unwrap();
        assert_eq!(chart.goal, Some(chart.bars[0].y), "{frame:?}");
    }
}

#[test]
fn a_bar_on_its_own_is_no_block_and_is_rounded_away_from_zero() {
    let outline = |value| bars(&sales([value]), 1, 400.0).bars[0].path(4.0);
    assert_eq!(
        outline(5.0),
        "M160 160V4A4 4 0 0 1 164 0H236A4 4 0 0 1 240 4V160Z"
    );
    assert_eq!(
        outline(-5.0),
        "M160 0V156A4 4 0 0 0 164 160H236A4 4 0 0 0 240 156V0Z"
    );
    // Not more than there is room for.
    let low = bars(&sales([1.0, 80.0]), 2, 400.0).bars[0].path(4.0);
    assert!(low.contains("A2 2 0 0 1"), "{low}");
}

#[test]
fn something_small_is_not_drawn_as_nothing() {
    let chart = bars(&sales([10_000.0, 1.0, 0.0]), 3, 400.0);
    close(chart.bars.iter().map(|b| b.height), &[160.0, 1.0, 0.0]);
}

#[test]
fn days_are_named_under_the_middle_of_their_bar() {
    let metric = sales([1.0; 40]);
    let named = |days, width, most| -> Vec<i64> {
        let chart = bars(&metric, days, width);
        let ticks = chart.days(most);
        assert!(ticks.len() <= most);
        for tick in &ticks {
            let bar = chart.bars.iter().find(|b| b.from_ms == tick.at_ms).unwrap();
            close([tick.x], &[bar.x + bar.width / 2.0]);
        }
        ticks.iter().map(|t| (t.at_ms - day(0)) / DAY).collect()
    };
    assert_eq!(named(7, 400.0, 4), [-6, -4, -2, 0]);
    assert_eq!(named(30, 400.0, 5), [-25, -18, -11, -4]);
    assert_eq!(named(30, 100.0, 5), [-29, -27, -20, -13, -6]);
    assert_eq!(named(30, 100.0, 3), [-29, -20, -6]);
    assert!(named(30, 100.0, 0).is_empty());
}

#[test]
fn a_pointer_finds_the_bar_it_is_over() {
    let chart = bars(&sales([3.0, NAN, 0.0, 5.0, 4.0]), 5, 400.0);
    for (i, bar) in chart.bars.iter().enumerate() {
        assert_eq!(chart.nearest(bar.x), i);
        assert_eq!(chart.nearest(bar.x + bar.width), i);
    }
    assert_eq!((chart.nearest(-9.0), chart.nearest(999.0)), (0, 3));
}

#[test]
fn nothing_awkward_reaches_the_bars() {
    for (name, metric) in awkward() {
        for frame in frames() {
            for gap in [0.0, 3.0, 500.0, -3.0, NAN, f64::INFINITY] {
                for days in [1, 30, 366] {
                    let Some(chart) = Bars::of(&metric, last(days), frame, gap) else {
                        assert_eq!(Reading::of(&metric, last(days)), None, "{name}");
                        continue;
                    };
                    for bar in &chart.bars {
                        assert!(bar.width >= 0.0 && bar.height >= 0.0);
                        let corner = (bar.x + bar.width, bar.y + bar.height);
                        assert!(inside(frame, (bar.x, bar.y)), "{name} {frame:?} {gap}");
                        assert!(inside(frame, corner), "{name} {frame:?} {gap}");
                    }
                    for pair in chart.bars.windows(2) {
                        assert!(pair[0].x + pair[0].width <= pair[1].x + 0.01);
                    }
                    let days = chart.days(4).into_iter().map(|t| (t.x, frame.top));
                    let goal = chart.goal.map(|y| (frame.left, y));
                    assert!(days.chain(goal).all(|at| inside(frame, at)), "{name}");
                }
            }
        }
    }
}
