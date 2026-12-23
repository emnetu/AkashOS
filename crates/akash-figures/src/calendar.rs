//! Months on the calendar. They differ in length, so adding up equal steps misses where
//! they begin. Days are counted from 1 January 1970.

use crate::{series::steps, window::DAY};

/// The average length of a month.
const MONTH: i64 = 2_629_746_000;

/// The month a day is in, counted from January of the year 0, and its date.
pub(crate) fn month(day: i64) -> (i64, i64) {
    // Howard Hinnant's civil_from_days, with years that start in March.
    let day = day + 719_468;
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    let year = day.div_euclid(146_097) * 400 + year;
    (year * 12 + month + 2, date)
}

/// The day a month begins.
fn first(month: i64) -> i64 {
    let (year, month) = ((month - 2).div_euclid(12), (month - 2).rem_euclid(12));
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    365 * year + leap_days + (153 * month + 2) / 5 - 719_468
}

/// Intervals of one or more whole months that all start on the same date.
#[derive(Clone, Copy)]
pub(crate) struct Months {
    every: i64,
    /// The month interval 0 starts in.
    newest: i64,
    /// Days from the first of the month to the start of an interval.
    after: i64,
}

impl Months {
    /// `None` when the days something was recorded on, oldest first, are not like that.
    pub fn of(step: i64, days: impl DoubleEndedIterator<Item = i64> + Clone) -> Option<Self> {
        let every = steps(step, MONTH);
        if every == 0 || (step - every * MONTH).abs() > 2 * DAY {
            return None;
        }
        let newest = days.clone().next_back()?;
        // The last day of a month is the one before the first of the next.
        [-1, month(newest).1 - 1].into_iter().find_map(|after| {
            let start = |day: i64| month(day - after);
            let months = Self {
                every,
                newest: start(newest).0,
                after,
            };
            let mut starts = days.clone().map(start);
            let regular = starts.all(|(m, date)| date == 1 && (m - months.newest) % every == 0);
            // Not every month has a 29th.
            (regular && after < 28).then_some(months)
        })
    }

    pub fn average(self) -> i64 {
        self.every * MONTH
    }

    /// The day an interval starts.
    pub fn start(self, slot: i64) -> i64 {
        first(self.newest + slot * self.every) + self.after
    }
}
