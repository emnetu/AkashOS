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
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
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

    pub fn time(&self, ms: i64) -> String {
        let minutes = self.local(ms).rem_euclid(DAY) / MINUTE;
        format!("{}:{:02}", minutes / 60, minutes % 60)
    }

    /// "Today", "Yesterday", "Friday", then "12 Nov".
    pub fn day(&self, ms: i64) -> String {
        let day = self.local(ms).div_euclid(DAY);
        match self.days_away(ms) {
            0 => "Today".into(),
            -1 => "Yesterday".into(),
            1 => "Tomorrow".into(),
            -6..=6 => DAYS[(day + 3).rem_euclid(7) as usize].into(),
            _ => {
                let (month, date) = civil(day);
                format!("{date} {}", MONTHS[month - 1])
            }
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

/// Straight quotes are for typewriters.
pub fn typeset(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut before = ' ';
    for c in text.chars() {
        let opens = before.is_whitespace() || matches!(before, '(' | '[' | '\u{201c}' | '\u{2018}');
        out.push(match (c, opens) {
            ('\'', false) => '\u{2019}',
            ('\'', true) => '\u{2018}',
            ('"', false) => '\u{201d}',
            ('"', true) => '\u{201c}',
            _ => c,
        });
        before = c;
    }
    out
}

/// What a sentence says once the name is already beside it:
/// "Kenji needs a number" under "Kenji Mori" becomes "Needs a number".
pub fn beside_name(sentence: &str, name: &str) -> String {
    let first = name.split_whitespace().next().unwrap_or_default();
    let rest = sentence
        .strip_prefix(first)
        .and_then(|rest| rest.strip_prefix(' '))
        .map(|rest| {
            let mut letters = rest.chars();
            let head = letters.next().into_iter().flat_map(char::to_uppercase);
            head.chain(letters).collect::<String>()
        });
    typeset(&rest.unwrap_or_else(|| sentence.to_owned()))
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
    fn quotes_curl_the_right_way() {
        assert_eq!(
            typeset("Kenji's \"second room\" can't wait ('soon')"),
            "Kenji’s “second room” can’t wait (‘soon’)"
        );
    }

    #[test]
    fn a_name_is_not_said_twice() {
        assert_eq!(
            beside_name("Kenji needs a number.", "Kenji Mori"),
            "Needs a number."
        );
        assert_eq!(
            beside_name("Kenjiro is late.", "Kenji Mori"),
            "Kenjiro is late."
        );
        assert_eq!(beside_name("Two crates.", "Oak & Ash"), "Two crates.");
    }

    #[test]
    fn leap_days_exist() {
        assert_eq!(civil(19_782), (2, 29));
    }
}
