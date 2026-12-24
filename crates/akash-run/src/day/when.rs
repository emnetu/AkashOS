//! The sample day's own count of time, and the moment it is opened at.

use std::str::FromStr;

use serde::Deserialize;

use crate::{Error, Result};

pub const SECOND: i64 = 1_000;
pub const MINUTE: i64 = 60 * SECOND;
pub const DAY: i64 = 24 * 60 * MINUTE;

/// The evening before, when the first agent starts.
const FIRST: Time = Time(-140 * MINUTE);
/// Nothing is written down after this.
const LAST: Time = Time(920 * MINUTE);
const FASTEST: i64 = 60;

const UNCLEAR: Error = Error::Invalid(
    "The sample day goes from 21:40 in the evening to 15:20 the next day. Name a time, such as \
     \"14:45\", and the day stands still there. With \"14:45 x1\" it goes on, with \"14:45 x10\" \
     ten times as fast. 60 times is the most.",
);

/// Milliseconds since the midnight of the sample day. The evening before is negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "Written")]
pub struct Time(pub i64);

/// As the day's files write it: `{"day": -1, "time": "21:40"}`, or "14:45" for the day itself.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    OnDay { day: i64, time: String },
    Today(String),
}

impl TryFrom<Written> for Time {
    type Error = String;

    fn try_from(written: Written) -> std::result::Result<Self, String> {
        let (day, time) = match written {
            Written::OnDay { day, time } => (day, time),
            Written::Today(time) => (0, time),
        };
        let time = since_midnight(&time).ok_or(format!("{time} is not a time"))?;
        Ok(Self(day * DAY + time))
    }
}

impl Time {
    /// Each time of a clock comes once: an evening is the one before the day.
    pub fn of_the_day(since_midnight: i64) -> Self {
        let evening = since_midnight > LAST.0;
        Self(since_midnight - if evening { DAY } else { 0 })
    }
}

/// "13:51", in milliseconds.
pub fn since_midnight(time: &str) -> Option<i64> {
    let (hour, minute) = time.split_once(':')?;
    let number = |text: &str, below: i64| {
        let two = text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit());
        let number: i64 = text.parse().ok()?;
        (two && number < below).then_some(number)
    };
    Some((number(hour, 24)? * 60 + number(minute, 60)?) * MINUTE)
}

/// Where the sample day is opened, and whether it goes on from there: "14:45" or "14:45 x10".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub(super) at: Time,
    /// How many times as fast as a clock. `None` when nothing more of it happens by itself.
    pub(super) speed: Option<i64>,
}

impl FromStr for Moment {
    type Err = Error;

    fn from_str(written: &str) -> Result<Self> {
        let mut words = written.split_whitespace();
        let time = words.next().and_then(since_midnight).ok_or(UNCLEAR)?;
        let speed = match words.next() {
            Some(word) => {
                let times = word.strip_prefix('x').and_then(|times| times.parse().ok());
                let usable = |times: &i64| (1..=FASTEST).contains(times);
                Some(times.filter(usable).ok_or(UNCLEAR)?)
            }
            None => None,
        };
        let at = Time::of_the_day(time);
        if at < FIRST || words.next().is_some() {
            return Err(UNCLEAR);
        }
        Ok(Self { at, speed })
    }
}

impl Moment {
    /// When something from the day's files happens here. `None` when it doesn't.
    pub(super) fn when(&self, written: Time) -> Option<Time> {
        let later = written.0 - self.at.0;
        if later <= 0 {
            return Some(written);
        }
        Some(Time(self.at.0 + later / self.speed?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_a_time_of_the_evening_or_the_day_and_a_pace() {
        let read = |written: &str| {
            let moment: Moment = written.parse().unwrap();
            (moment.at.0 / MINUTE, moment.speed)
        };
        assert_eq!(read("14:45"), (885, None));
        assert_eq!(read(" 14:45  x1 "), (885, Some(1)));
        assert_eq!(read("21:40 x60"), (-140, Some(60)));
        assert_eq!(read("00:00"), (0, None));
        assert_eq!(read("15:20"), (920, None));

        for unclear in [
            "",
            "now",
            "14",
            "4:45",
            "24:00",
            "14:60",
            "+4:45",
            "15:21",
            "21:39",
            "14:45 x0",
            "14:45 x61",
            "14:45 10",
            "14:45 x-1",
            "14:45 x1.5",
            "14:45 x1 x2",
        ] {
            let moment = unclear.parse::<Moment>();
            assert!(matches!(moment, Err(Error::Invalid(_))), "{unclear}");
        }
    }

    #[test]
    fn what_comes_later_comes_sooner_in_a_faster_day_and_never_in_one_that_stands() {
        let at = |minutes: i64| Time(minutes * MINUTE);
        let fast: Moment = "14:45 x10".parse().unwrap();
        assert_eq!(fast.when(at(880)), Some(at(880)));
        assert_eq!(fast.when(at(885)), Some(at(885)));
        assert_eq!(fast.when(at(905)), Some(at(887)));

        let standing: Moment = "14:45".parse().unwrap();
        assert_eq!(standing.when(at(885)), Some(at(885)));
        assert_eq!(standing.when(Time(885 * MINUTE + 1)), None);
    }
}
