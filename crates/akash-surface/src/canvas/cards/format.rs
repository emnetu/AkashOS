//! Words, times and dates the way a person would set them.

const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;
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
/// Small numbers are words, as in a sentence.
const WORDS: [&str; 13] = [
    "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub now_ms: i64,
    pub offset_min: i32,
}

impl Clock {
    fn local(&self, ms: i64) -> i64 {
        ms + i64::from(self.offset_min) * MINUTE
    }

    /// Days from today. Yesterday is -1.
    pub fn days_away(&self, ms: i64) -> i64 {
        self.local(ms).div_euclid(DAY) - self.local(self.now_ms).div_euclid(DAY)
    }

    /// Days since 1 January 1970, here.
    pub fn today(&self) -> i64 {
        self.local(self.now_ms).div_euclid(DAY)
    }

    /// "Thursday".
    pub fn weekday(&self, ms: i64) -> &'static str {
        DAYS[(self.local(ms).div_euclid(DAY) + 3).rem_euclid(7) as usize]
    }

    /// 12 and "February".
    pub fn date(&self, ms: i64) -> (i64, &'static str) {
        let (month, date) = civil(self.local(ms).div_euclid(DAY));
        (date, MONTHS[month - 1])
    }

    /// "14 to 20 December", or "26 January to 1 February".
    pub fn span(&self, from_ms: i64, to_ms: i64) -> String {
        let ((from, first), (to, last)) = (self.date(from_ms), self.date(to_ms));
        if first == last {
            format!("{from} to {to} {last}")
        } else {
            format!("{from} {first} to {to} {last}")
        }
    }

    pub fn time(&self, ms: i64) -> String {
        let minutes = self.local(ms).rem_euclid(DAY) / MINUTE;
        format!("{}:{:02}", minutes / 60, minutes % 60)
    }

    /// "Today", "Yesterday" or "Friday".
    pub fn named(&self, ms: i64) -> &'static str {
        match self.days_away(ms) {
            0 => "Today",
            -1 => "Yesterday",
            1 => "Tomorrow",
            _ => self.weekday(ms),
        }
    }

    /// The day's name, or "12 Nov" when it is a week away or more.
    pub fn day(&self, ms: i64) -> String {
        match self.days_away(ms) {
            -6..=6 => self.named(ms).into(),
            _ => {
                let (date, month) = self.date(ms);
                format!("{date} {}", &month[..3])
            }
        }
    }

    /// How far off something is: "in 40 minutes", "tomorrow", "in nine days", "two days ago".
    pub fn away(&self, ms: i64) -> String {
        let left = ms - self.now_ms;
        match self.days_away(ms) {
            0 if left > 0 => format!("in {}", length(left)),
            0 => "today".into(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            days if days > 0 => format!("in {} days", count(days)),
            days => format!("{} days ago", count(-days)),
        }
    }

    /// When a task has to be done. The flag says it is too late.
    pub fn due(&self, ms: i64) -> (String, bool) {
        match self.days_away(ms) {
            0 if ms < self.now_ms => (format!("Since {}", self.time(ms)), true),
            -1 => ("A day late".into(), true),
            days if days < 0 => (format!("{} days late", -days), true),
            _ => (self.day(ms), false),
        }
    }

    /// "08:32". Both digits of the hour, so times below each other line up.
    pub fn exact(&self, ms: i64) -> String {
        format!("{:0>5}", self.time(ms))
    }

    /// As `stamp`, with the hour in two digits.
    pub fn listed(&self, ms: i64) -> String {
        if self.days_away(ms) == 0 {
            self.exact(ms)
        } else {
            self.day(ms)
        }
    }

    /// The time if it was today, otherwise the day.
    pub fn stamp(&self, ms: i64) -> String {
        if self.days_away(ms) == 0 {
            self.time(ms)
        } else {
            self.day(ms)
        }
    }
}

/// The way a sentence starts.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + letters.as_str()
    })
}

/// "nine", but "14".
pub fn count(number: i64) -> String {
    let word = usize::try_from(number).ok().and_then(|n| WORDS.get(n));
    word.map_or_else(|| number.to_string(), |word| (*word).into())
}

/// How long something takes, in words and no more exact than anyone needs.
pub fn length(ms: i64) -> String {
    const HOUR: i64 = 60 * MINUTE;
    let unit = |n: i64, one: &str, many: &str| match n {
        1 => one.to_owned(),
        _ => format!("{} {many}", count(n)),
    };
    let minutes = (ms.max(0) + MINUTE - 1) / MINUTE;
    match minutes {
        0..60 => match minutes {
            1 => "a minute".into(),
            n => format!("{n} minutes"),
        },
        60..180 if minutes % 60 == 30 => {
            format!("{} and a half hours", count(minutes / 60))
        }
        60..180 if minutes % 60 != 0 => format!(
            "{} {} minutes",
            unit(minutes / 60, "an hour", "hours"),
            minutes % 60
        ),
        180.. if minutes % 60 != 0 => {
            format!("about {}", unit((ms + HOUR / 2) / HOUR, "an hour", "hours"))
        }
        _ => unit(minutes / 60, "an hour", "hours"),
    }
}

/// Straight quotes are for typewriters, and a length of time stays on one line.
pub fn typeset(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        let opens = before.is_whitespace() || matches!(before, '(' | '[' | '\u{201c}' | '\u{2018}');
        out.push(match (c, opens) {
            ('\'', false) => '\u{2019}',
            ('\'', true) => '\u{2018}',
            ('"', false) => '\u{201d}',
            ('"', true) => '\u{201c}',
            (' ', _) if is_in_length(&text[..at], &text[at + 1..]) => '\u{a0}',
            _ => c,
        });
        before = c;
    }
    out
}

/// Whether the space between two texts is one of those in "7 h 30 min".
fn is_in_length(before: &str, after: &str) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let is_unit = |text: &str, unit: &str| {
        let rest = text.strip_prefix(unit);
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    };
    if before.ends_with(digit) {
        return is_unit(after, "h") || is_unit(after, "min");
    }
    let hours = before.strip_suffix(" h");
    let minutes = after.trim_start_matches(digit).strip_prefix(' ');
    hours.is_some_and(|hours| hours.ends_with(digit))
        && after.starts_with(digit)
        && minutes.is_some_and(|rest| is_unit(rest, "min"))
}

/// The first sentence, and whatever comes after it.
pub fn first(text: &str) -> (&str, Option<&str>) {
    let end = text
        .match_indices(['.', '?', '!'])
        .map(|(at, end)| at + end.len())
        .find(|at| text[*at..].starts_with([' ', '\n']));
    let (first, rest) = text.split_at(end.unwrap_or(text.len()));
    (first, Some(rest.trim()).filter(|rest| !rest.is_empty()))
}

/// Every sentence, one after the other.
pub fn each(text: &str) -> impl Iterator<Item = &str> {
    let mut left = Some(text);
    std::iter::from_fn(move || {
        let (one, rest) = first(left?);
        left = rest;
        Some(one)
    })
}

/// The whole sentences at the start of `text` that take up no more than `room`.
pub fn sentences(text: &str, room: usize) -> &str {
    if text.chars().count() <= room {
        return text;
    }
    let ends = text
        .match_indices(['.', '?', '!'])
        .map(|(at, end)| at + end.len())
        .filter(|at| text[*at..].starts_with([' ', '\n']))
        .take_while(|at| text[..*at].chars().count() <= room);
    &text[..ends.last().unwrap_or(0)]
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

    const HOUR: i64 = 60 * MINUTE;
    const TUESDAY: i64 = 1_770_076_800_000;

    #[test]
    fn days_are_named_by_distance() {
        let clock = Clock {
            now_ms: TUESDAY + 9 * HOUR,
            offset_min: 0,
        };
        for (days, name) in [
            (0, "Today"),
            (-1, "Yesterday"),
            (3, "Friday"),
            (-7, "27 Jan"),
            (26, "1 Mar"),
        ] {
            assert_eq!(clock.day(TUESDAY + days * DAY), name);
        }
    }

    #[test]
    fn days_turn_at_local_midnight() {
        let tokyo = Clock {
            now_ms: TUESDAY + 16 * HOUR,
            offset_min: 540,
        };
        assert_eq!(tokyo.day(TUESDAY + 14 * HOUR), "Yesterday");
        assert_eq!(tokyo.time(TUESDAY + 15 * HOUR), "0:00");
    }

    #[test]
    fn distance_is_given_in_words() {
        let clock = Clock {
            now_ms: TUESDAY + 9 * HOUR,
            offset_min: 0,
        };
        for (at, words) in [
            (9 * HOUR + 40 * MINUTE, "in 40 minutes"),
            (11 * HOUR + 10 * MINUTE, "in two hours 10 minutes"),
            (10 * HOUR + 30 * MINUTE, "in one and a half hours"),
            (14 * HOUR + 20 * MINUTE, "in about five hours"),
            (15 * HOUR, "in six hours"),
            (24 * HOUR, "tomorrow"),
            (9 * DAY, "in nine days"),
            (26 * DAY, "in 26 days"),
            (-2 * DAY, "two days ago"),
        ] {
            assert_eq!(clock.away(TUESDAY + at), words);
        }
        for (at, words, late) in [
            (-3 * DAY, "3 days late", true),
            (-DAY, "A day late", true),
            (8 * HOUR, "Since 8:00", true),
            (18 * HOUR, "Today", false),
            (DAY, "Tomorrow", false),
        ] {
            assert_eq!(clock.due(TUESDAY + at), (words.into(), late));
        }
    }

    #[test]
    fn quotes_curl_the_right_way() {
        assert_eq!(
            typeset("Kenji's \"second room\" can't wait ('soon')"),
            "Kenji’s “second room” can’t wait (‘soon’)"
        );
    }

    #[test]
    fn a_length_of_time_stays_on_one_line() {
        let joined = |text: &str| typeset(text).replace('\u{a0}', "_");
        assert_eq!(
            joined("Up 1 h 20 min on 7 h, in 5 min. See 3 huts, 4 h 2 mines."),
            "Up 1_h_20_min on 7_h, in 5_min. See 3 huts, 4_h 2 mines."
        );
    }

    #[test]
    fn sentences_come_one_by_one() {
        let all: Vec<&str> = each("At 9.30, or later? Fine. Go").collect();
        assert_eq!(all, ["At 9.30, or later?", "Fine.", "Go"]);
    }

    #[test]
    fn a_passage_ends_with_a_sentence() {
        assert_eq!(sentences("One. Two. Three.", 10), "One. Two.");
        assert_eq!(sentences("One. Two. Three.", 16), "One. Two. Three.");
        assert_eq!(sentences("At 9.30 or so.", 8), "");
    }

    #[test]
    fn leap_days_exist() {
        assert_eq!(civil(19_782), (2, 29));
    }
}
