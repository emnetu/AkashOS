use akash_figures::{Frame, Now, Window};
use akash_proto::{Metric, Point, Rollup, Unit};

pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 24 * HOUR;

/// 15:20 on Friday 14 June 2024, two hours ahead of UTC.
pub const NOW: Now = Now {
    ms: 1_718_371_200_000,
    offset_min: 120,
};

/// Local midnight, so many days from today.
pub fn day(from_today: i64) -> i64 {
    1_718_316_000_000 + from_today * DAY
}

pub fn last(days: u16) -> Window {
    Window::last(days, NOW)
}

/// One number a day, ending today. `NAN` is a day nobody recorded.
pub fn daily(unit: Unit, rollup: Rollup, values: impl IntoIterator<Item = f64>) -> Metric {
    let values: Vec<f64> = values.into_iter().collect();
    let first = 1 - values.len() as i64;
    let points = (first..).zip(values).filter(|(_, value)| !value.is_nan());
    Metric {
        unit,
        points: points
            .map(|(from_today, value)| Point {
                at_ms: day(from_today),
                value,
            })
            .collect(),
        step_ms: DAY,
        goal: None,
        higher_is_better: true,
        rollup,
        story: None,
    }
}

pub fn sales(values: impl IntoIterator<Item = f64>) -> Metric {
    daily(Unit::Count, Rollup::Sum, values)
}

/// The first of each month from January to June, counted from today.
pub const FIRSTS: [i64; 6] = [-165, -134, -105, -74, -44, -13];

/// Recorded on those days, as if a month were a twelfth of a year.
pub fn monthly() -> Metric {
    let mut metric = sales([50.0, 70.0, 60.0, 80.0, 90.0, 40.0]);
    metric.step_ms = 365 * DAY / 12;
    for (point, from_today) in metric.points.iter_mut().zip(FIRSTS) {
        point.at_ms = day(from_today);
    }
    metric
}

/// Numbers that look random and are the same on every run, from 0 up to 1.
pub fn chance(seed: u64) -> impl Iterator<Item = f64> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    })
}

/// A metric from the sample world, as if today were its last day.
pub fn sample(title: &str) -> Metric {
    let world = include_str!("../../../akash-fs/seed/world/metrics.json");
    let items: Vec<serde_json::Value> = serde_json::from_str(world).unwrap();
    let item = items.iter().find(|item| item["title"] == title).unwrap();
    let body = &item["body"];
    let read = |key: &str| body[key].clone();
    let values: Vec<f64> = serde_json::from_value(read("daily")).unwrap();
    Metric {
        goal: body["goal"].as_f64(),
        higher_is_better: body["higher_is_better"].as_bool().unwrap_or(true),
        ..daily(
            serde_json::from_value(read("unit")).unwrap(),
            serde_json::from_value(read("rollup")).unwrap(),
            values,
        )
    }
}

/// Sizes a card can have, also before it has been laid out.
pub fn frames() -> [Frame; 8] {
    [
        Frame::new(400.0, 160.0),
        Frame::new(320.0, 90.0).inset(8.0, 40.0, 20.0, 8.0),
        Frame::new(1.0, 1.0),
        Frame::new(24.0, 200.0),
        Frame::new(0.0, 0.0),
        Frame::new(f64::NAN, -5.0),
        Frame::new(20.0, 20.0).inset(30.0, 30.0, 30.0, 30.0),
        // Written out, with padding taken from nothing.
        Frame {
            left: 8.0,
            top: 8.0,
            width: -16.0,
            height: -16.0,
        },
    ]
}

/// Whether a point is in a frame, give or take a hundredth.
pub fn inside(frame: Frame, (x, y): (f64, f64)) -> bool {
    let slack = 0.01;
    let frame = frame.inset(0.0, 0.0, 0.0, 0.0);
    (frame.left - slack..=frame.right() + slack).contains(&x)
        && (frame.top - slack..=frame.bottom() + slack).contains(&y)
}

/// Series that have broken charts before, each with a name for the failure message.
pub fn awkward() -> Vec<(&'static str, Metric)> {
    let money = || Unit::Currency { code: "USD".into() };
    let mut all = vec![
        ("one point", sales([3.0])),
        ("two points", sales([3.0, 5.0])),
        ("all zeros", sales([0.0; 40])),
        ("all equal", daily(Unit::Percent, Rollup::Mean, [4.2; 40])),
        ("all below zero", daily(money(), Rollup::Sum, [-20.0; 40])),
        (
            "either side of zero",
            daily(
                money(),
                Rollup::Sum,
                chance(1).take(40).map(|n| n * 90.0 - 50.0),
            ),
        ),
        (
            "missing days",
            sales(
                chance(2)
                    .take(60)
                    .map(|n| if n < 0.4 { f64::NAN } else { n * 30.0 }),
            ),
        ),
        (
            "every other day",
            sales((0..60).map(|i| if i % 2 == 0 { f64::NAN } else { 5.0 })),
        ),
        (
            "huge",
            daily(money(), Rollup::Sum, [f64::MAX, -f64::MAX, f64::MAX, 1e300]),
        ),
        (
            "huge average",
            daily(Unit::Count, Rollup::Mean, [f64::MAX; 9]),
        ),
        (
            "tiny",
            daily(
                Unit::Percent,
                Rollup::Mean,
                [1e-300, 3e-300, 2e-300, 5e-324],
            ),
        ),
        ("huge and tiny", sales([1e300, 1e-300, 0.0, 7.0])),
        ("a little after a great loss", sales([-1e6, 1.0, 2.0])),
        (
            "full marks",
            daily(Unit::Rating { out_of: 5 }, Rollup::Mean, [5.0; 9]),
        ),
        (
            "not numbers",
            sales([1.0, f64::INFINITY, 4.0, f64::NEG_INFINITY]),
        ),
    ];
    let mut goal = sales([1.0, 2.0, 3.0]);
    goal.goal = Some(f64::MAX);
    all.push(("a goal out of reach", goal));
    let mut hourly = sales(chance(3).take(400).map(|n| (n * 9.0).floor()));
    hourly.step_ms = HOUR;
    for (i, point) in hourly.points.iter_mut().enumerate() {
        point.at_ms = NOW.ms - (399 - i as i64) * HOUR;
    }
    all.push(("every hour", hourly));
    all
}
