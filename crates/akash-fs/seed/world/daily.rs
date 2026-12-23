//! The numbers behind `metrics.json`: 90 days ending today, the same on every run.
//!
//! After a change here, write them into the file with
//! `cargo test -p akash-fs --test world -- --ignored write_daily_numbers`.

/// The day *Slow Objects* linked to the lamp.
const LINK: i32 = -12;
/// From the link to today. The dip is the two days checkout was broken. The week that
/// ends today still beats the one before it, although that one had the spike.
const ORDERS: [f64; 13] = [
    55.0, 31.0, 26.0, 23.0, 26.0, 27.0, 7.0, 9.0, 35.0, 37.0, 36.0, 42.0, 45.0,
];
const VISITS: [f64; 13] = [
    2790.0, 1412.0, 1130.0, 1004.0, 1018.0, 1007.0, 1036.0, 1058.0, 1172.0, 1143.0, 1106.0, 1287.0,
    1438.0,
];
/// The last ten nights.
const SLEEP: [f64; 10] = [7.2, 7.0, 7.1, 6.4, 6.2, 6.6, 6.3, 6.0, 6.1, 5.6];

/// Ordinary unevenness from a fixed seed. The seeds for orders and visits were picked so
/// that the thousandth order falls on day -3, which people in the sample mail mention.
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

/// One value a day, with `lately` in place of the last ones.
fn series(seed: u32, lately: &[f64], mut usual: impl FnMut(i32, f64) -> f64) -> Vec<f64> {
    let mut dice = Dice(seed);
    let quiet = 90 - lately.len() as i32;
    let mut days: Vec<f64> = (-89..quiet - 89)
        .map(|day| usual(day, dice.wobble()))
        .collect();
    days.extend(lately);
    days
}

/// Position in a repeating seven days. Today is always 0, whatever day it really is.
fn weekday(day: i32) -> usize {
    day.rem_euclid(7) as usize
}

/// How far through the quiet months before the link: 0 on day -89, 1 on day -13.
fn progress(day: i32) -> f64 {
    f64::from(day + 89) / 76.0
}

fn round(value: f64, steps: f64) -> f64 {
    (value * steps).round() / steps
}

pub fn daily() -> Vec<(&'static str, Vec<f64>)> {
    const VISITS_WEEK: [f64; 7] = [0.02, 0.05, 0.06, 0.03, -0.05, -0.16, -0.06];
    const SLEEP_WEEK: [f64; 7] = [-0.1, 0.0, -0.1, 0.0, 0.1, 0.5, 0.3];
    // One thin day, three good ones, then it tails off.
    const FOCUS_WEEK: [f64; 7] = [1.4, 4.6, 5.4, 4.9, 3.3, 2.6, 2.2];

    let visits = series(114, &VISITS, |day, wobble| {
        let level = match day {
            -89 => 610.0,
            -88 => 420.0,
            -87 => 320.0,
            _ => 235.0 + 290.0 * progress(day),
        };
        (level * (1.0 + VISITS_WEEK[weekday(day)] + 0.10 * wobble)).round()
    });
    let preorders = series(357, &ORDERS, |day, wobble| {
        let rate = (0.0185 + 0.0100 * progress(day)) * (1.0 + 0.55 * wobble);
        (visits[(day + 89) as usize] * rate.max(0.0165)).round()
    });
    let revenue = preorders.iter().map(|orders| orders * 240.0).collect();
    let conversion = preorders
        .iter()
        .zip(&visits)
        .map(|(orders, visits)| round(100.0 * orders / visits, 100.0))
        .collect();

    let mut readers = 1_904.0;
    let subscribers = series(3, &[], |day, wobble| {
        let gain = match day - LINK {
            0 => 96.0,
            1 => 58.0,
            2 => 39.0,
            3.. => 27.0,
            _ => 11.0 + 6.0 * progress(day),
        };
        readers += (gain * (1.0 + 0.6 * wobble)).round();
        readers
    });
    let sleep = series(11, &SLEEP, |day, wobble| {
        round(7.45 + SLEEP_WEEK[weekday(day)] + 0.45 * wobble, 10.0)
    });
    let focus = series(5, &[], |day, wobble| {
        round(FOCUS_WEEK[weekday(day)] * (1.0 + 0.13 * wobble), 10.0)
    });
    let rating = series(17, &[], |_, wobble| round(4.8 + 0.07 * wobble, 100.0));

    vec![
        ("metric-preorders", preorders),
        ("metric-revenue", revenue),
        ("metric-visits", visits),
        ("metric-conversion", conversion),
        ("metric-subscribers", subscribers),
        ("metric-sleep", sleep),
        ("metric-focus", focus),
        ("metric-rating", rating),
    ]
}
