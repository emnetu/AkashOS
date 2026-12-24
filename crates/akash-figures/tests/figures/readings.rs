use akash_figures::{Direction, MomentKind, NoChange, Now, Reading, Tally, Window};
use akash_proto::{Metric, Rollup, Unit};

use crate::support::{
    DAY, FIRSTS, HOUR, NOW, awkward, chance, daily, day, last, monthly, sales, sample,
};

const NAN: f64 = f64::NAN;

fn read(metric: &Metric, window: Window) -> Reading {
    Reading::of(metric, window).unwrap()
}

fn change(metric: &Metric, window: Window) -> String {
    match read(metric, window).change {
        Ok(change) => change.to_string(),
        Err(why) => format!("{why:?}"),
    }
}

/// How much was compared, when that is not all of the window.
fn over(metric: &Metric, window: Window) -> Option<String> {
    let change = read(metric, window).change.unwrap();
    change.over.map(|over| over.to_string())
}

fn usd() -> Unit {
    Unit::Currency { code: "USD".into() }
}

#[test]
fn a_window_is_added_up_averaged_or_ended_as_the_metric_says() {
    let one_to_thirty = || (1..=30).map(f64::from);
    let read = |rollup, days| read(&daily(Unit::Count, rollup, one_to_thirty()), last(days)).value;
    assert_eq!(read(Rollup::Sum, 14), 329.0);
    assert_eq!(read(Rollup::Mean, 7), 27.0);
    assert_eq!(read(Rollup::Last, 30), 30.0);
}

#[test]
fn the_sample_world_reads_as_its_story_says() {
    let preorders = read(&sample("Moth preorders"), last(30));
    assert_eq!(preorders.text.to_string(), "621");
    assert_eq!(preorders.change.unwrap().to_string(), "up 93%");
    assert_eq!(preorders.best.unwrap().at_ms, day(-12));
    assert_eq!(preorders.worst.unwrap().at_ms, day(-6));

    let sleep = read(&sample("Sleep"), last(7));
    assert_eq!(sleep.text.to_string(), "6 h 10 min");
    assert_eq!(sleep.change.unwrap().to_string(), "down 1 h 1 min");
    assert_eq!(sleep.goal.unwrap().days_met, 0);

    let readers = read(&sample("Newsletter readers"), last(30));
    assert_eq!(readers.text.to_string(), "3,503");
    assert_eq!(readers.change.unwrap().to_string(), "up 30%");
}

#[test]
fn a_change_says_when_it_covers_less_than_the_total_beside_it() {
    // 211 this week and 205 the week before, but today is not over.
    let preorders = sample("Moth preorders");
    let week = read(&preorders, last(7));
    let fair = week.change.unwrap();
    assert_eq!((week.value, fair.now, fair.before), (211.0, 166.0, 178.0));
    assert_eq!(fair.to_string(), "down 7%");
    assert!(fair.skips_today);
    assert_eq!(fair.over.unwrap().to_string(), "6 days");
    assert_eq!(over(&preorders, last(7).ending(7)), None);
    assert!(read(&sample("Sleep"), last(7)).change.unwrap().skips_today);

    // A level is held against the one a window ago, with nothing left out.
    let readers = sample("Newsletter readers");
    assert_eq!(over(&readers, last(30)), None);
    assert_eq!(read(&readers, last(30)).change.unwrap().days, 30);

    // The month that is going on is left out of these three.
    assert_eq!(over(&monthly(), last(90)).unwrap(), "61 days");
}

#[test]
fn a_month_is_held_against_the_same_days_of_the_one_before() {
    let one_to_ninety = sales((1..=90).map(f64::from));
    // The nine finished days read 81 to 89, and 51 to 59 thirty days earlier.
    let so_far = read(&one_to_ninety, last(10).against(30)).change.unwrap();
    assert_eq!((so_far.now, so_far.before, so_far.days), (765.0, 495.0, 9));

    // The 31st day has none before it that isn't in the month itself.
    let whole = read(&one_to_ninety, last(31).ending(1).against(30));
    let of_it = whole.change.unwrap();
    assert_eq!((of_it.now, of_it.before), (2_205.0, 1_305.0));
    assert_eq!((of_it.days, whole.recorded), (30, 31));
    assert!(!of_it.skips_today);

    // A shorter one is held against as many days of the longer one before it.
    let shorter = read(&one_to_ninety, last(28).ending(1).against(31));
    assert_eq!(shorter.change.unwrap().days, 28);
    assert_eq!(
        change(&one_to_ninety, last(31).ending(1).against(60)),
        "TooShort"
    );
}

#[test]
fn one_recording_is_a_value_and_nothing_more() {
    let reading = read(&sales([7.0]), last(1));
    assert_eq!(reading.text.to_string(), "7");
    assert_eq!((reading.recorded, reading.asked), (1, 1));
    assert_eq!(reading.change, Err(NoChange::TooEarly));
    assert!(reading.best.is_none() && reading.worst.is_none() && reading.moment.is_none());
}

#[test]
fn days_that_are_all_the_same_have_no_best_worst_or_moment() {
    for metric in [sales([0.0; 60]), sales([12.0; 60])] {
        let reading = read(&metric, last(30));
        assert!(reading.best.is_none() && reading.worst.is_none() && reading.moment.is_none());
        assert_eq!(reading.change.unwrap().direction, Direction::Level);
    }
}

#[test]
fn a_window_is_days_on_the_calendar_not_recordings() {
    // Nothing on the two days before today.
    let metric = sales([9.0, 1.0, 2.0, 3.0, 4.0, NAN, NAN, 5.0]);
    let reading = read(&metric, last(7));
    assert_eq!(reading.value, 15.0);
    assert_eq!((reading.recorded, reading.asked), (5, 7));
    assert_eq!((reading.from_ms, reading.to_ms), (day(-6), day(0)));
}

#[test]
fn old_recordings_do_not_stand_in_for_recent_ones() {
    let mut metric = sales([5.0; 30]);
    for point in &mut metric.points {
        point.at_ms -= 40 * DAY;
    }
    assert_eq!(Reading::of(&metric, last(30)), None);
    assert_eq!(read(&metric, last(30).ending(40)).value, 150.0);
}

#[test]
fn a_missing_day_is_left_out_of_both_sides_of_a_comparison() {
    let mut values = [10.0; 14];
    values[2] = NAN;
    values[9] = 1000.0;
    let metric = daily(Unit::Count, Rollup::Mean, values);
    let fair = read(&metric, last(7)).change.unwrap();
    assert_eq!((fair.now, fair.before, fair.days), (10.0, 10.0, 5));
    assert_eq!(over(&metric, last(7)).unwrap(), "5 days");

    values[3] = NAN;
    let gappy = daily(Unit::Count, Rollup::Mean, values);
    assert_eq!(change(&gappy, last(7)), "Gaps");
}

#[test]
fn a_window_longer_than_the_history_says_how_much_there_was() {
    let reading = read(&sales([2.0; 5]), last(30));
    assert_eq!(reading.value, 10.0);
    assert_eq!((reading.recorded, reading.asked), (5, 30));
    assert_eq!(reading.change, Err(NoChange::TooShort));
}

#[test]
fn today_is_counted_but_not_held_against_a_whole_day() {
    // Ten a day. Today has had two so far.
    let mut values = [10.0; 14];
    values[13] = 2.0;
    let mut metric = sales(values);
    metric.goal = Some(10.0);
    let reading = read(&metric, last(7));
    assert!(reading.unfinished);
    assert_eq!(reading.value, 62.0);
    assert_eq!(reading.change.unwrap().direction, Direction::Level);
    assert!(reading.worst.is_none(), "today is not a bad day yet");
    let goal = reading.goal.unwrap();
    assert_eq!((goal.days_met, goal.days), (6, 6));

    assert_eq!(change(&metric, last(1)), "TooEarly");
    assert_eq!(change(&metric, last(1).ending(1)), "level");
    assert!(!read(&metric, last(1).ending(1)).unfinished);
}

#[test]
fn today_can_already_be_the_best_day() {
    let reading = read(&sales([3.0, 4.0, 9.0]), last(3));
    assert_eq!(reading.best.unwrap().at_ms, day(0));
    assert_eq!(reading.worst.unwrap().at_ms, day(-2));
}

#[test]
fn a_day_that_can_still_fall_is_not_the_best_one_yet() {
    // Refunds can still take today's profit away.
    let mut metric = daily(usd(), Rollup::Sum, [-20.0, 30.0, 10.0, 90.0]);
    metric.goal = Some(25.0);
    let reading = read(&metric, last(4));
    assert_eq!(reading.best.unwrap().at_ms, day(-2));
    let goal = reading.goal.unwrap();
    assert_eq!((goal.days_met, goal.days), (1, 3));
}

#[test]
fn an_earlier_window_is_compared_with_the_one_before_it() {
    let metric = sales((1..=28).map(f64::from));
    let week_before = read(&metric, last(7).ending(7));
    assert_eq!(week_before.value, (15..=21).sum::<i32>() as f64);
    assert_eq!(
        (week_before.from_ms, week_before.to_ms),
        (day(-13), day(-7))
    );
    let change = week_before.change.unwrap();
    assert_eq!(change.before, (8..=14).sum::<i32>() as f64);
    assert!(!week_before.unfinished);
}

#[test]
fn a_change_is_said_in_the_way_that_means_something() {
    let two_days = |unit, before, now| change(&daily(unit, Rollup::Last, [before, now]), last(1));
    assert_eq!(two_days(Unit::Count, 200.0, 250.0), "up 25%");
    assert_eq!(two_days(Unit::Count, 3.0, 5.0), "up 2");
    assert_eq!(two_days(Unit::Count, 20.0, 5000.0), "up 4,980");
    assert_eq!(two_days(Unit::Count, 1000.0, 1001.0), "level");
    assert_eq!(two_days(Unit::Percent, 2.0, 3.0), "up 1.0 points");
    assert_eq!(two_days(Unit::Rating { out_of: 5 }, 4.8, 4.5), "down 0.3");
    assert_eq!(two_days(Unit::Hours, 7.5, 7.0), "down 30 min");
    assert_eq!(two_days(usd(), -100.0, 50.0), "up $150");
    assert_eq!(two_days(usd(), 0.0, 50.0), "up $50");
    // It is as precise as the finer of the two numbers is written.
    assert_eq!(two_days(usd(), 9.8, 10.0), "up 2%");
    assert_eq!(two_days(Unit::Percent, 99.8, 100.0), "up 0.2 points");
    assert_eq!(two_days(Unit::Minutes, 7.0, 10.4), "up 3 min");
}

#[test]
fn a_level_needs_only_the_day_it_is_compared_with() {
    let metric = daily(Unit::Count, Rollup::Last, (100..=130).map(f64::from));
    let change = read(&metric, last(30)).change.unwrap();
    assert_eq!((change.now, change.before), (130.0, 100.0));
}

#[test]
fn less_can_be_better() {
    let mut metric = daily(Unit::Minutes, Rollup::Mean, [30.0, 30.0, 20.0, 10.0, 99.0]);
    metric.higher_is_better = false;
    metric.goal = Some(20.0);
    let reading = read(&metric, last(2).ending(1));
    assert_eq!(reading.best.unwrap().value, 10.0);
    assert_eq!(reading.worst.unwrap().value, 20.0);
    assert_eq!(reading.change.unwrap().better, Some(true));
    let goal = reading.goal.unwrap();
    assert!(goal.met);
    assert_eq!((goal.days_met, goal.days), (2, 2));
}

#[test]
fn losses_keep_their_sign() {
    let reading = read(
        &daily(usd(), Rollup::Sum, [-10.0, 30.0, -50.0, 0.0]),
        last(4),
    );
    assert_eq!(reading.text.to_string(), "\u{2212}$30");
    assert_eq!(reading.best.unwrap().text.to_string(), "$30");
    assert_eq!(reading.worst.unwrap().text.to_string(), "\u{2212}$50");
    // As floating-point numbers these leave 0.00000000000000006.
    let even = daily(usd(), Rollup::Sum, [0.1, 0.2, -0.3]);
    assert_eq!(read(&even, last(3)).text.to_string(), "$0");
}

#[test]
fn a_goal_for_each_day_is_held_against_the_same_days_as_a_total() {
    let mut metric = sales([5.0; 10]);
    metric.goal = Some(4.0);
    let goal = read(&metric, last(5)).goal.unwrap();
    assert_eq!(goal.target, 20.0);
    assert_eq!(goal.apart.as_ref().unwrap().to_string(), "5");
    // Past the goal the track is full and the target sits inside it.
    let track = goal.track(100.0);
    assert_eq!((track.value, track.target), (100.0, 80.0));

    metric.rollup = Rollup::Mean;
    let goal = read(&metric, last(5)).goal.unwrap();
    assert_eq!(goal.target, 4.0);
}

#[test]
fn review_a_month_is_current_on_its_first_recorded_day() {
    let metric = monthly();
    for point in &metric.points {
        let ago = ((day(0) - point.at_ms) / DAY) as u16;
        let on_that_day = read(&metric, last(1).ending(ago));
        assert_eq!(on_that_day.value, point.value, "{ago} days ago");
    }
}

#[test]
fn review_a_missing_day_counts_toward_neither_total_nor_goal() {
    let mut metric = sales([10.0, NAN, 10.0, 10.0]);
    metric.goal = Some(10.0);
    let goal = read(&metric, last(3).ending(1)).goal.unwrap();
    assert_eq!((goal.target, goal.met), (20.0, true));
}

#[test]
fn review_a_whole_dollar_goal_still_counts_cents() {
    let mut metric = daily(usd(), Rollup::Last, [9.80]);
    metric.goal = Some(10.0);
    let goal = read(&metric, last(1)).goal.unwrap();
    assert_eq!((goal.met, goal.days_met), (false, 0));
}

#[test]
fn a_total_is_held_against_the_days_that_were_recorded() {
    let goal = |values: [f64; 3], higher_is_better| {
        let mut metric = sales(values);
        metric.goal = Some(10.0);
        metric.higher_is_better = higher_is_better;
        let goal = read(&metric, last(3)).goal.unwrap();
        (goal.target, goal.met)
    };
    // Nothing yet today.
    assert_eq!(goal([10.0, 10.0, NAN], true), (20.0, true));
    // As a limit, a day nobody recorded leaves no more room for the others.
    assert_eq!(goal([12.0, NAN, 12.0], false), (20.0, false));
}

#[test]
fn a_goal_is_judged_on_the_exact_numbers() {
    let short_of = |unit, value, goal| {
        let mut metric = daily(unit, Rollup::Mean, [value]);
        metric.goal = Some(goal);
        let goal = read(&metric, last(1)).goal.unwrap();
        assert_eq!((goal.met, goal.days_met), (false, 0), "{value}");
        goal.apart.unwrap().to_string()
    };
    assert_eq!(short_of(usd(), 9.8, 10.0), "$0.20");
    // These are written in the same way as the goal.
    assert_eq!(short_of(usd(), 9.996, 10.0), "$0.004");
    assert_eq!(short_of(Unit::Hours, 7.495, 7.5), "0.3 min");
    assert_eq!(short_of(Unit::Percent, 99.96, 100.0), "0.04 points");

    // Adding up tenths ends a hair below 1 here, and a hair above 0.3 and 0.
    for (values, goal, higher_is_better) in [
        ([0.1; 10].to_vec(), 0.1, true),
        (vec![0.1, 0.2], 0.15, false),
        (vec![0.1, 0.2, -0.3], 0.0, false),
    ] {
        let mut metric = sales(values);
        metric.goal = Some(goal);
        metric.higher_is_better = higher_is_better;
        let goal = read(&metric, last(10)).goal.unwrap();
        assert_eq!((goal.met, goal.apart), (true, None));
    }
}

fn tally(tally: Option<Tally>) -> Option<(usize, usize)> {
    tally.map(|tally| (tally.days, tally.out_of))
}

#[test]
fn a_day_counts_against_a_line_once_it_is_known_on_which_side_it_ends() {
    // Today has 5 so far.
    let mut metric = sales([9.0, 7.0, 6.0, 3.0, 5.0]);
    let sides = |metric: &Metric, window, line| {
        let above = tally(Tally::above(metric, window, line));
        (above, tally(Tally::below(metric, window, line)))
    };
    // It may still get past 6.
    assert_eq!(sides(&metric, last(5), 6.0), (Some((2, 4)), Some((1, 4))));
    // It is past 4 for good.
    assert_eq!(sides(&metric, last(5), 4.0), (Some((4, 5)), Some((1, 5))));
    let before = last(4).ending(1);
    assert_eq!(sides(&metric, before, 6.0), (Some((2, 4)), Some((1, 4))));
    assert_eq!(sides(&metric, last(1), 6.0), (None, None));
    assert_eq!(sides(&metric, last(5), f64::NAN), (None, None));
    // Money can also be paid back.
    metric.points[3].value = -3.0;
    assert_eq!(sides(&metric, last(5), 4.0), (Some((3, 4)), Some((1, 4))));

    // 7.004 h is written as 7 h as well.
    let sleep = daily(Unit::Hours, Rollup::Mean, [7.0, 7.004, 8.0, 6.0]);
    assert_eq!(sides(&sleep, last(4), 7.0), (Some((2, 4)), Some((1, 4))));
    let line = Tally::above(&sleep, last(4), 7.5).unwrap().line;
    assert_eq!(line.to_string(), "7 h 30 min");
}

#[test]
fn days_counted_against_the_goal_are_the_days_on_the_goal_card() {
    for (name, mut metric) in awkward() {
        let values = metric.points.iter().map(|p| p.value);
        let mut goals: Vec<f64> = values.filter(|value| value.is_finite()).collect();
        goals.sort_by(f64::total_cmp);
        goals.dedup();
        for goal in goals {
            metric.goal = Some(goal);
            for more in [true, false] {
                metric.higher_is_better = more;
                let wrong_side = if more { Tally::below } else { Tally::above };
                for window in [1, 2, 7, 30].map(last) {
                    let on_card = Reading::of(&metric, window).and_then(|r| r.goal);
                    let on_card = on_card.map_or((0, 0), |goal| (goal.days_met, goal.days));
                    let missed = tally(wrong_side(&metric, window, goal)).unwrap_or_default();
                    assert_eq!((missed.1 - missed.0, missed.1), on_card, "{name}, {goal}");
                }
            }
        }
    }
}

#[test]
fn everything_on_record_goes_back_to_the_first_recording() {
    let every = |step_ms: i64, count: i64| {
        let mut metric = sales((0..count).map(|_| 1.0));
        metric.step_ms = step_ms;
        for (point, back) in metric.points.iter_mut().zip((0..count).rev()) {
            point.at_ms = NOW.ms - back * step_ms;
        }
        metric
    };
    let all = |metric: &Metric| {
        let reading = read(metric, Window::all(metric, NOW));
        assert_eq!(reading.recorded, metric.points.len());
        reading.asked
    };
    for step_ms in [DAY, 36 * HOUR, 7 * DAY, 365 * DAY / 12, 365 * DAY] {
        for count in [1, 2, 3, 13, 90] {
            assert_eq!(all(&every(step_ms, count)), count as usize, "{step_ms}");
        }
    }
    // Since 20:20 yesterday, which is less than a day ago.
    all(&every(HOUR, 20));
    // The number for 23:20 yesterday came in at five past midnight.
    let mut late = every(2 * HOUR, 9);
    late.points[0].at_ms += 45 * 60_000;
    all(&late);
    all(&monthly());

    let mut gaps = every(DAY, 90);
    gaps.points
        .retain(|point| (NOW.ms - point.at_ms) / DAY % 2 == 1);
    assert_eq!(all(&gaps), 90);
    // It stopped a while ago.
    gaps.points.truncate(20);
    assert_eq!(all(&gaps), 90);

    let nothing = sales([]);
    assert_eq!(Window::all(&nothing, NOW).days, 1);
}

#[test]
fn a_value_says_how_much_time_it_covers_when_days_are_missing() {
    let covers = |metric: &Metric, days| {
        let over = read(metric, last(days)).over;
        over.map(|over| over.to_string())
    };
    let mut metric = sales([4.0, f64::NAN, 2.0, f64::NAN, 3.0, 1.0]);
    assert_eq!(covers(&metric, 2), None);
    assert_eq!(covers(&metric, 6).as_deref(), Some("4 days"));
    assert_eq!(covers(&metric, 30).as_deref(), Some("4 days"));
    // The newest number is still that, whatever is missing before it.
    metric.rollup = Rollup::Last;
    assert_eq!(covers(&metric, 6), None);

    let mut months = monthly();
    assert_eq!(covers(&months, 90), None);
    months.step_ms = 30 * DAY;
    months.points.remove(4);
    assert_eq!(covers(&months, 90).as_deref(), Some("60 days"));

    // February and April, without March.
    let mut months = monthly();
    months.points.remove(2);
    let spring = read(&months, last(90).ending(50));
    assert_eq!(spring.over.unwrap().to_string(), "59 days");
}

#[test]
fn midnight_is_still_the_right_day_after_the_clocks_change() {
    // Stamped at midnight in winter time, one hour behind today's offset.
    let mut metric = sales((1..=14).map(f64::from));
    for point in &mut metric.points[..7] {
        point.at_ms += HOUR;
    }
    assert_eq!(read(&metric, last(7).ending(7)).value, 28.0);
    for point in &mut metric.points[..7] {
        point.at_ms -= 2 * HOUR;
    }
    let reading = read(&metric, last(7).ending(7));
    assert_eq!(reading.value, 28.0);
    assert_eq!(reading.from_ms, day(-13));
}

#[test]
fn a_number_written_just_before_midnight_is_for_the_day_that_ends() {
    let mut metric = sales([3.0, 4.0, NAN]);
    for point in &mut metric.points {
        point.at_ms += DAY - 60_000;
    }
    assert_eq!(read(&metric, last(1).ending(1)).value, 4.0);
    assert_eq!(Reading::of(&metric, last(1)), None);
}

#[test]
fn hours_weeks_and_months_are_counted_as_what_they_are() {
    let mut hourly = sales([1.0; 48]);
    hourly.step_ms = HOUR;
    for (i, point) in hourly.points.iter_mut().enumerate() {
        point.at_ms = day(-1) + i as i64 * HOUR;
    }
    // Yesterday in full, and today up to 15:20.
    hourly.points.retain(|point| point.at_ms <= NOW.ms);
    assert_eq!(read(&hourly, last(1)).value, 16.0);
    let yesterday = read(&hourly, last(1).ending(1));
    assert_eq!((yesterday.value, yesterday.recorded), (24.0, 24));

    // Every two hours up to now. The first was due at 23:20 and came five past midnight.
    let mut late = sales([1.0; 9]);
    late.step_ms = 2 * HOUR;
    for (point, back) in late.points.iter_mut().zip((0..9).rev()) {
        point.at_ms = NOW.ms - back * 2 * HOUR;
    }
    late.points[0].at_ms += 45 * 60_000;
    assert_eq!(read(&late, last(1)).value, 9.0);
    assert_eq!(Reading::of(&late, last(1).ending(1)), None);

    let mut weekly = sales([1.0, 2.0, 3.0, 4.0]);
    weekly.step_ms = 7 * DAY;
    for (i, point) in weekly.points.iter_mut().enumerate() {
        point.at_ms = day(-3 - 7 * (3 - i as i64));
    }
    let two_weeks = read(&weekly, last(14));
    assert_eq!((two_weeks.value, two_weeks.asked), (7.0, 2));

    // Three months are a day longer than this.
    let quarter = read(&monthly(), last(90));
    assert_eq!((quarter.value, quarter.asked), (210.0, 3));
}

#[test]
fn every_day_is_in_the_month_or_year_the_calendar_says() {
    let mut firsts = vec![-1626]; // 1 January 2020
    for month in 0usize..54 {
        let days = match month % 12 {
            1 if (month / 12).is_multiple_of(4) => 29,
            1 => 28,
            3 | 5 | 8 | 10 => 30,
            _ => 31,
        };
        firsts.push(firsts[month] + days);
    }
    assert_eq!(firsts[48..54], FIRSTS);

    let steps = [
        (1, 30 * DAY),
        (1, 31 * DAY),
        (1, 365 * DAY / 12),
        (3, 91 * DAY),
        (12, 365 * DAY),
    ];
    for (every, step_ms, date) in steps
        .into_iter()
        .flat_map(|(every, step_ms)| [1, 5, 30, 31].map(|date| (every, step_ms, date)))
    {
        // A month that is too short for the date has it on its last day.
        let starts = firsts.windows(2).step_by(every);
        let starts = starts.map(|month| (month[0] + date - 1).min(month[1] - 1));
        let starts: Vec<i64> = starts.filter(|start| *start <= 0).collect();
        let mut metric = sales((0..).map(f64::from).take(starts.len()));
        metric.step_ms = step_ms;
        for (point, start) in metric.points.iter_mut().zip(&starts) {
            point.at_ms = day(*start);
        }
        metric.points.remove(1);
        for from_today in starts[0]..=0 {
            let i = starts.iter().rposition(|start| *start <= from_today);
            let value = i.filter(|i| *i != 1).map(|i| i as f64);
            let window = last(1).ending(-from_today as u16);
            let read = Reading::of(&metric, window).map(|reading| reading.value);
            assert_eq!(read, value, "{from_today}, {every} of {step_ms}, {date}");
        }
        let three_years = read(&metric, last(3 * 365 + 1));
        assert_eq!(three_years.recorded, 36 / every);
        assert_eq!(three_years.asked, 36 / every);
    }
}

#[test]
fn the_dates_of_the_recordings_say_when_the_next_one_is_due() {
    let next = |days: i64, recorded: [i64; 2]| {
        let mut metric = sales([1.0, 2.0]);
        metric.step_ms = days * DAY;
        for (point, from_today) in metric.points.iter_mut().zip(recorded) {
            point.at_ms = day(from_today);
        }
        (recorded[1]..0).find(|from_today| {
            let ms = day(*from_today);
            let window = Window::last(days as u16, Now { ms, ..NOW });
            Reading::of(&metric, window).is_none()
        })
    };
    // The last days of June and September 2023, then of December.
    assert_eq!(next(91, [-350, -258]), Some(-166));
    // Every four weeks, though from 1 February to 1 March 2023 is also a month.
    assert_eq!(next(28, [-499, -471]), Some(-443));
    // 20 March and 3 May have no date in common, so it is 30 days.
    assert_eq!(next(30, [-86, -42]), Some(-12));
}

#[test]
fn a_month_is_over_when_the_next_one_begins() {
    let two_months = |from_today| {
        let ms = day(from_today);
        read(&monthly(), Window::last(60, Now { ms, ..NOW }))
    };
    let june = two_months(16);
    assert_eq!((june.value, june.unfinished), (130.0, true));
    // Nothing is recorded for July yet.
    let july = two_months(17);
    assert_eq!((july.value, july.unfinished), (40.0, false));
    assert_eq!((july.recorded, july.asked), (1, 2));
}

#[test]
fn a_day_ends_at_the_persons_own_midnight() {
    let metric = sales([4.0]);
    let at = |ms| Reading::of(&metric, Window::last(1, Now { ms, ..NOW }));
    // Two hours before it does in UTC.
    assert!(at(day(1) - 1).is_some());
    assert!(at(day(1)).is_none());
}

#[test]
fn a_spike_and_a_dip_are_found_where_they_happened() {
    let spike = read(&sample("Site visits"), last(30)).moment.unwrap();
    assert_eq!((spike.kind, spike.at_ms), (MomentKind::Spike, day(-12)));

    for title in ["Visit to preorder", "Moth preorders", "Preorder revenue"] {
        let dip = read(&sample(title), last(30)).moment.unwrap();
        assert_eq!(dip.kind, MomentKind::Dip, "{title}");
        assert_eq!((dip.from_ms, dip.to_ms), (day(-6), day(-5)), "{title}");
    }
    let spike = read(&sample("Moth preorders"), last(7).ending(7))
        .moment
        .unwrap();
    assert_eq!((spike.kind, spike.at_ms), (MomentKind::Spike, day(-12)));
}

#[test]
fn ordinary_life_is_not_a_moment() {
    for title in ["Newsletter readers", "Sleep", "Focus time", "Owner rating"] {
        assert_eq!(read(&sample(title), last(30)).moment, None, "{title}");
    }
    let cases = [
        (
            "a new level",
            (0..60)
                .map(|i| if i < 40 { 20.0 } else { 60.0 })
                .collect::<Vec<_>>(),
        ),
        (
            "a steady climb",
            (0..60).map(|i| f64::from(i * i)).collect(),
        ),
        (
            "a day each week",
            (0..60)
                .map(|i| if i % 7 == 3 { 90.0 } else { 20.0 })
                .collect(),
        ),
        (
            "a day each month",
            (0..90)
                .map(|i| if i % 30 == 9 { 900.0 } else { 20.0 })
                .collect(),
        ),
        (
            "today so far",
            (0..60).map(|i| if i == 59 { 0.0 } else { 50.0 }).collect(),
        ),
        ("yesterday, with nothing after it", {
            (0..60).map(|i| if i == 58 { 0.0 } else { 50.0 }).collect()
        }),
        ("too little around it", vec![20.0, 20.0, 90.0, 20.0, 20.0]),
    ];
    for (what, values) in cases {
        assert_eq!(read(&sales(values), last(30)).moment, None, "{what}");
    }
}

#[test]
fn chance_alone_rarely_looks_like_a_moment() {
    let found = (0..500)
        .filter(|seed| {
            let values = chance(*seed).take(90).map(|n| 20.0 + n * 20.0);
            let metric = daily(Unit::Percent, Rollup::Mean, values);
            read(&metric, last(30)).moment.is_some()
        })
        .count();
    assert!(found <= 5, "{found} of 500");
}

#[test]
fn nothing_awkward_reaches_the_words() {
    for (name, metric) in awkward() {
        for window in [
            last(1),
            last(1).ending(1),
            last(7),
            last(30),
            last(366).ending(3),
        ] {
            let Some(reading) = Reading::of(&metric, window) else {
                continue;
            };
            assert!(reading.value.is_finite(), "{name}");
            let words = format!("{reading:?}");
            assert!(
                !words.contains("NaN") && !words.contains("inf"),
                "{name}: {words}"
            );
        }
    }
}
