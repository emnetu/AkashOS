//! The numbers behind `metrics.json`: 90 days ending today, the same on every run.
//!
//! After a change here, write them into the file with
//! `cargo test -p akash-fs --test world -- --ignored write_daily_numbers`.

/// Ordinary unevenness from a fixed seed. The seeds were picked so that the thousandth
/// preorder falls on day -3, which people in the sample mail mention.
struct Dice(u32);

impl Dice {
    /// From -1 to 1, mostly near 0.
    fn wobble(&mut self) -> f64 {
        let mut roll = || {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(self.0 >> 16) / 65_535.0
        };
        roll() + roll() - 1.0
    }
}

fn days() -> impl Iterator<Item = i32> {
    -89..=0
}

/// Position in a repeating seven days. Today is always 0, whatever day it really is.
fn weekday(day: i32) -> usize {
    day.rem_euclid(7) as usize
}

fn round(value: f64, steps: f64) -> f64 {
    (value * steps).round() / steps
}

/// How far through the quiet months before the link: 0 on day -89, 1 on day -13.
fn progress(day: i32) -> f64 {
    f64::from(day + 89) / 76.0
}

fn visits() -> Vec<f64> {
    const WEEK: [f64; 7] = [0.02, 0.05, 0.06, 0.03, -0.05, -0.16, -0.06];
    let mut dice = Dice(47);
    days()
        .map(|day| {
            let (level, week) = match day {
                -89 => (610.0, WEEK[weekday(day)]),
                -88 => (420.0, WEEK[weekday(day)]),
                -87 => (320.0, WEEK[weekday(day)]),
                -12 => (4_350.0, 0.0),
                -11 => (2_310.0, 0.0),
                -10 => (1_540.0, 0.0),
                -9 => (1_230.0, 0.0),
                -8 => (1_090.0, 0.0),
                -7.. => (1_000.0 + 6.0 * f64::from(day + 7), WEEK[weekday(day)]),
                _ => (235.0 + 290.0 * progress(day), WEEK[weekday(day)]),
            };
            (level * (1.0 + week + 0.10 * dice.wobble())).round()
        })
        .collect()
}

fn preorders(visits: &[f64]) -> Vec<f64> {
    let mut dice = Dice(999);
    days()
        .zip(visits)
        .map(|(day, visits)| {
            let wobble = dice.wobble();
            let rate = match day {
                -12 => 0.0215,
                -6 => 0.0070,
                -5 => 0.0089,
                -11.. => 0.0290 * (1.0 + 0.22 * wobble),
                _ => ((0.0148 + 0.0112 * progress(day)) * (1.0 + 0.55 * wobble)).max(0.0125),
            };
            (visits * rate).round()
        })
        .collect()
}

fn subscribers() -> Vec<f64> {
    let mut dice = Dice(3);
    let mut total = 1_904.0;
    days()
        .map(|day| {
            let gain = match day {
                -12 => 96.0,
                -11 => 58.0,
                -10 => 39.0,
                -9.. => 27.0,
                _ => 11.0 + 6.0 * progress(day),
            };
            total += (gain * (1.0 + 0.6 * dice.wobble())).round();
            total
        })
        .collect()
}

fn sleep() -> Vec<f64> {
    const LATELY: [f64; 10] = [7.2, 7.0, 7.1, 6.4, 6.2, 6.6, 6.3, 6.0, 6.1, 5.6];
    const WEEK: [f64; 7] = [-0.1, 0.0, -0.1, 0.0, 0.1, 0.5, 0.3];
    let mut dice = Dice(11);
    days()
        .map(|day| {
            let usual = 7.45 + WEEK[weekday(day)] + 0.45 * dice.wobble();
            let night = LATELY.get((day + 9) as usize).copied().unwrap_or(usual);
            round(night, 10.0)
        })
        .collect()
}

fn focus() -> Vec<f64> {
    // One thin day, three good ones, then it tails off.
    const WEEK: [f64; 7] = [1.4, 4.6, 5.4, 4.9, 3.3, 2.6, 2.2];
    let mut dice = Dice(5);
    days()
        .map(|day| round(WEEK[weekday(day)] * (1.0 + 0.13 * dice.wobble()), 10.0))
        .collect()
}

fn rating() -> Vec<f64> {
    let mut dice = Dice(17);
    days()
        .map(|_| round(4.8 + 0.07 * dice.wobble(), 100.0))
        .collect()
}

pub fn daily() -> Vec<(&'static str, Vec<f64>)> {
    let visits = visits();
    let preorders = preorders(&visits);
    let revenue = preorders.iter().map(|orders| orders * 240.0).collect();
    let conversion = preorders
        .iter()
        .zip(&visits)
        .map(|(orders, visits)| round(100.0 * orders / visits, 100.0))
        .collect();
    vec![
        ("metric-preorders", preorders),
        ("metric-revenue", revenue),
        ("metric-visits", visits),
        ("metric-conversion", conversion),
        ("metric-subscribers", subscribers()),
        ("metric-sleep", sleep()),
        ("metric-focus", focus()),
        ("metric-rating", rating()),
    ]
}
