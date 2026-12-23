pub(super) const MINUTE: i64 = 60_000;
pub(super) const HOUR: i64 = 60 * MINUTE;
pub(super) const DAY: i64 = 24 * HOUR;

const WEEKDAYS: [&str; 7] = [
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

pub(super) const THURSDAY: i64 = 3;
pub(super) const FRIDAY: i64 = 4;

/// The local day the sample world is placed around. Days are counted from it: 0 is
/// today, -1 yesterday, 9 the launch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Today {
    now_ms: i64,
    midnight_ms: i64,
    since_1970: i64,
}

impl Today {
    pub fn new(now_ms: i64, utc_offset_min: i32) -> Self {
        let offset = i64::from(utc_offset_min) * MINUTE;
        let since_1970 = (now_ms + offset).div_euclid(DAY);
        Self {
            now_ms,
            midnight_ms: since_1970 * DAY - offset,
            since_1970,
        }
    }

    pub(super) fn at(&self, day: i64, hour: i64, minute: i64) -> i64 {
        self.midnight_ms + day * DAY + hour * HOUR + minute * MINUTE
    }

    /// For things that have already happened. Someone starting AkashOS before this
    /// morning's mail is due finds it sent at midnight, not in the future.
    pub(super) fn past(&self, day: i64, hour: i64, minute: i64) -> i64 {
        let at = self.at(day, hour, minute);
        if at > self.now_ms {
            self.midnight_ms
        } else {
            at
        }
    }

    /// 0 is Monday.
    pub(super) fn weekday(&self, day: i64) -> i64 {
        // 1 January 1970 was a Thursday.
        (self.since_1970 + day + 3).rem_euclid(7)
    }

    pub(super) fn weekday_name(&self, day: i64) -> &'static str {
        WEEKDAYS[self.weekday(day) as usize]
    }

    /// The last such weekday on or before `day`.
    pub(super) fn last(&self, weekday: i64, day: i64) -> i64 {
        day - (self.weekday(day) - weekday).rem_euclid(7)
    }

    /// Such as "14 May".
    pub(super) fn date(&self, day: i64) -> String {
        // Howard Hinnant's days-to-civil, with years starting in March.
        let days = self.since_1970 + day + 719_468;
        let of_era = days.rem_euclid(146_097);
        let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let date = of_year - (153 * month + 2) / 5 + 1;
        format!("{date} {}", MONTHS[((month + 2) % 12) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_follows_the_person_not_utc() {
        // 29 February 2024, 23:30 UTC, a Thursday.
        let now = 1_709_249_400_000;
        let utc = Today::new(now, 0);
        assert_eq!(
            (utc.weekday_name(0), utc.date(0)),
            ("Thursday", "29 February".into())
        );
        assert_eq!(
            (utc.weekday_name(1), utc.date(1)),
            ("Friday", "1 March".into())
        );
        assert_eq!(utc.date(-60), "31 December");

        let tokyo = Today::new(now, 540);
        assert_eq!(
            (tokyo.weekday_name(0), tokyo.date(0)),
            ("Friday", "1 March".into())
        );
        assert_eq!(tokyo.at(0, 8, 30), now);
        assert_eq!(tokyo.last(FRIDAY, 0), 0);
        assert_eq!(tokyo.last(THURSDAY, 0), -1);
        assert_eq!(tokyo.past(0, 8, 30), now);
        assert_eq!(tokyo.past(0, 8, 31), tokyo.at(0, 0, 0));
    }
}
