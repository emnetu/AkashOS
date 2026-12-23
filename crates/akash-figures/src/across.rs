use crate::{
    frame::Frame,
    window::{DAY, Now},
};

const MINUTE: i64 = 60_000;

/// Up to this many days are named one by one, or every so many. Of more, only days that
/// mean something are named.
const FEW: usize = 14;

/// Time from left to right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Across {
    pub from_ms: i64,
    pub to_ms: i64,
    /// From one recording to the next.
    pub step_ms: i64,
    pub now: Now,
    pub frame: Frame,
}

/// A time worth naming under a chart: the start of a day, or an hour when there is only
/// a day or so to show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeTick {
    pub x: f64,
    pub at_ms: i64,
}

impl Across {
    pub fn x(&self, ms: i64) -> f64 {
        let share = if self.to_ms > self.from_ms {
            (ms - self.from_ms) as f64 / (self.to_ms - self.from_ms) as f64
        } else {
            0.5
        };
        self.frame.left + share * self.frame.width
    }

    /// Up to `most` times with their places, earliest first. `recorded` has those of the
    /// recordings. When they are weeks or months apart and few, they are what is named.
    pub fn named(&self, most: usize, recorded: &[TimeTick]) -> Vec<TimeTick> {
        if self.step_ms > DAY && recorded.len() <= FEW {
            return some(recorded, most);
        }
        let ticks = self.ticks(most).into_iter();
        ticks
            .map(|at_ms| TimeTick {
                x: self.x(at_ms),
                at_ms,
            })
            .collect()
    }

    /// Over two weeks or less, days counted back from the newest. Over longer, Mondays,
    /// then the 1st and 15th, then the first of the month, quarter or year.
    fn ticks(&self, most: usize) -> Vec<i64> {
        if most == 0 {
            return Vec::new();
        }
        let (now, from, to) = (self.now, self.from_ms, self.to_ms);
        let fits = |ticks: &Vec<i64>| (2..=most).contains(&ticks.len());
        let ends = || {
            if most == 1 || from == to {
                vec![to]
            } else {
                vec![from, to]
            }
        };
        if self.step_ms < DAY && to - from < 2 * DAY {
            let offset = i64::from(now.offset_min) * MINUTE;
            return [5, 10, 15, 30, 60, 120, 180, 360, 720]
                .iter()
                .map(|minutes| {
                    let every = minutes * MINUTE;
                    let first = -(-from - offset).div_euclid(every);
                    let last = (to + offset).div_euclid(every);
                    (first..=last).map(|n| n * every - offset).collect()
                })
                .find(fits)
                .unwrap_or_else(ends);
        }
        let first = now.day(from) + i64::from(now.time(from) > 0);
        let last = now.day(to);
        // No midnight in sight, or more years than there is room for. One stray date can
        // make it billions of days.
        if last < first || (last - first) as u64 / 366 > most as u64 {
            return ends();
        }
        let count = (last - first + 1) as usize;
        if count <= FEW {
            let mut days: Vec<_> = (first..=last)
                .rev()
                .step_by(count.div_ceil(most))
                .map(|day| now.midnight(day))
                .collect();
            days.reverse();
            return days;
        }
        let rules: [fn(i64) -> bool; 5] = [
            |day| (day + 3).rem_euclid(7) == 0,
            |day| matches!(calendar(day).1, 1 | 15),
            |day| calendar(day).1 == 1,
            |day| matches!(calendar(day), (1 | 4 | 7 | 10, 1)),
            |day| calendar(day) == (1, 1),
        ];
        rules
            .iter()
            .map(|rule| {
                let days = (first..=last).filter(|day| rule(*day));
                days.map(|day| now.midnight(day)).collect()
            })
            .find(fits)
            .unwrap_or_else(ends)
    }
}

/// Up to `most` of some times, evenly spread, with the newest among them. There has to be
/// at least one.
pub(crate) fn some(times: &[TimeTick], most: usize) -> Vec<TimeTick> {
    let every = times.len().div_ceil(most.max(1));
    let newest_first = times.iter().rev().step_by(every);
    let mut some: Vec<_> = newest_first.take(most).copied().collect();
    some.reverse();
    some
}

/// Month and day of the month, from days since 1 January 1970.
fn calendar(day: i64) -> (i64, i64) {
    // Howard Hinnant's civil_from_days, with years that start in March.
    let of_era = (day + 719_468).rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    ((month + 2) % 12 + 1, date)
}
