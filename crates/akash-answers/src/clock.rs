//! Days and times the way someone says them.

use std::ops::Range;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Who works past midnight is still in the same day.
const DAWN: i64 = 4 * HOUR;
/// When a night begins that agents work through, and when it is over.
const LATE: i64 = 22 * HOUR;
const MORNING: i64 = 8 * HOUR;
/// From noon on, last night is over and what agents do now isn't part of it.
const NOON: i64 = 12 * HOUR;

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Which day a question is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    Yesterday,
    LastNight,
    Today,
    /// Whenever there was something last, because nobody said which day.
    Last,
}

impl Day {
    /// "I know of no edit yesterday."
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Yesterday => "yesterday",
            Self::LastNight => "last night",
            Self::Today => "today",
            Self::Last => "so far",
        }
    }
}

/// Now, and how far the person's time is from UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub now_ms: i64,
    pub utc_offset_min: i32,
}

impl Clock {
    fn local(self, ms: i64) -> i64 {
        ms + i64::from(self.utc_offset_min) * MINUTE
    }

    /// Midnight today.
    fn midnight(self) -> i64 {
        self.now_ms - self.local(self.now_ms).rem_euclid(DAY)
    }

    /// Days from today. Yesterday is -1.
    pub fn days_away(self, ms: i64) -> i64 {
        self.local(ms).div_euclid(DAY) - self.local(self.now_ms).div_euclid(DAY)
    }

    /// Yesterday as someone lived it, up to the end of the evening.
    pub fn yesterday(self) -> Range<i64> {
        let midnight = self.midnight();
        let still_up = self.now_ms < midnight + DAWN;
        let end = if still_up { midnight } else { midnight + DAWN };
        midnight - DAY + DAWN..end
    }

    pub fn today(self) -> Range<i64> {
        let midnight = self.midnight();
        let still_up = self.now_ms < midnight + DAWN;
        let start = if still_up { midnight } else { midnight + DAWN };
        start..self.now_ms + 1
    }

    /// The night before today, up to now while it is still morning.
    pub fn last_night(self) -> Range<i64> {
        let midnight = self.midnight();
        let is_morning = self.now_ms < midnight + NOON;
        let end = if is_morning {
            self.now_ms + 1
        } else {
            midnight + MORNING
        };
        midnight - DAY + LATE..end
    }

    /// Whether something takes whole days, so that its hours mean nothing. As everywhere in the
    /// window: some calendars end a day at 23:59, and after the clocks have changed a midnight
    /// is an hour off.
    pub(crate) fn takes_whole_days(self, from: i64, to: i64) -> bool {
        let at_midnight = |ms: i64| {
            let past = self.local(ms).rem_euclid(DAY);
            past <= HOUR || past >= DAY - HOUR
        };
        to - from >= 23 * HOUR && at_midnight(from) && at_midnight(to)
    }

    pub fn span(self, day: Day) -> Range<i64> {
        match day {
            Day::Yesterday => self.yesterday(),
            Day::LastNight => self.last_night(),
            Day::Today => self.today(),
            Day::Last => i64::MIN..self.now_ms + 1,
        }
    }

    /// The day someone lived this time in.
    pub(crate) fn around(self, ms: i64) -> Range<i64> {
        let start = ms - (self.local(ms) - DAWN).rem_euclid(DAY);
        start..start + DAY
    }

    /// "09:04", as everywhere in the window.
    pub fn time(self, ms: i64) -> String {
        let minutes = self.local(ms).rem_euclid(DAY) / MINUTE;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }

    /// "today", "yesterday", "on Friday", and from a week on "on 20 December".
    pub fn day(self, ms: i64) -> String {
        let day = self.local(ms).div_euclid(DAY);
        match self.days_away(ms) {
            0 => "today".into(),
            -1 => "yesterday".into(),
            -6..=6 => format!("on {}", DAYS[(day + 3).rem_euclid(7) as usize]),
            _ => {
                let (month, date) = civil(day);
                format!("on {date} {}", MONTHS[month - 1])
            }
        }
    }

    /// "yesterday at 18:52".
    pub fn when(self, ms: i64) -> String {
        format!("{} at {}", self.day(ms), self.time(ms))
    }
}

/// Month and date from days since 1 January 1970, counting in 400-year eras from March.
fn civil(days: i64) -> (usize, i64) {
    let day = (days + 719_468).rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (month as usize, of_year - (153 * shifted + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tuesday, 3 February 2026.
    const TUESDAY: i64 = 1_770_076_800_000;

    fn at(ms: i64) -> Clock {
        Clock {
            now_ms: ms,
            utc_offset_min: 0,
        }
    }

    #[test]
    fn an_evening_that_goes_past_midnight_is_still_yesterday() {
        let morning = at(TUESDAY + 9 * HOUR);
        assert!(morning.yesterday().contains(&(TUESDAY + HOUR)));
        assert!(!morning.today().contains(&(TUESDAY + HOUR)));
        assert!(!morning.yesterday().contains(&(TUESDAY - DAY + HOUR)));

        assert_eq!(morning.around(TUESDAY + HOUR), morning.yesterday());
        assert_eq!(
            morning.around(TUESDAY - DAY + 4 * HOUR),
            morning.yesterday()
        );

        let still_up = at(TUESDAY + HOUR);
        assert!(still_up.yesterday().contains(&(TUESDAY - MINUTE)));
        assert!(!still_up.yesterday().contains(&(TUESDAY + 30 * MINUTE)));
        assert!(still_up.today().contains(&(TUESDAY + 30 * MINUTE)));
    }

    #[test]
    fn last_night_goes_on_until_now_as_long_as_it_is_morning() {
        let now = TUESDAY + 9 * HOUR;
        assert_eq!(at(now).last_night(), TUESDAY - 2 * HOUR..now + 1);
        let evening = at(TUESDAY + 19 * HOUR).last_night();
        assert_eq!(evening, TUESDAY - 2 * HOUR..TUESDAY + 8 * HOUR);
    }

    #[test]
    fn days_and_times_are_the_ones_of_the_person() {
        let clock = Clock {
            now_ms: TUESDAY + 9 * HOUR,
            utc_offset_min: 120,
        };
        for (ms, said) in [
            (TUESDAY + 7 * HOUR + 4 * MINUTE, "today at 09:04"),
            (TUESDAY - HOUR, "today at 01:00"),
            (TUESDAY - 3 * HOUR, "yesterday at 23:00"),
            (TUESDAY - 4 * DAY, "on Friday at 02:00"),
            (TUESDAY - 34 * DAY, "on 31 December at 02:00"),
        ] {
            assert_eq!(clock.when(ms), said);
        }
    }
}
