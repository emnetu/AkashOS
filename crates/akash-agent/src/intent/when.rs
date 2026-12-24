//! Days, and the many ways people name them.

use std::ops::Range;

use akash_cards::MAX_WINDOW_DAYS;
use akash_figures::{Now, Window};

use super::words::Word;

/// The person's now and their time zone. Days are counted from today, which is 0.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Day {
    pub now: i64,
    pub offset: i32,
}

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

impl Day {
    fn minutes(self, ms: i64) -> i64 {
        ms.div_euclid(60_000) + i64::from(self.offset)
    }

    fn today(self) -> i64 {
        self.minutes(self.now).div_euclid(1440)
    }

    pub fn distance(self, ms: i64) -> i64 {
        self.minutes(ms).div_euclid(1440) - self.today()
    }

    /// Minutes since local midnight.
    pub fn minute(self, ms: i64) -> i64 {
        self.minutes(ms).rem_euclid(1440)
    }

    pub fn time(self, ms: i64) -> String {
        let t = self.minute(ms);
        format!("{:02}:{:02}", t / 60, t % 60)
    }

    /// 0 is Monday.
    fn weekday(self, day: i64) -> i64 {
        (self.today() + day + 3).rem_euclid(7)
    }

    /// "Thursday"
    pub fn weekday_name(self, day: i64) -> &'static str {
        WEEKDAYS[self.weekday(day) as usize]
    }

    /// "December"
    pub fn month_name(self, day: i64) -> &'static str {
        let (_, month, _) = civil(self.today() + day);
        MONTHS[month as usize - 1]
    }

    pub fn year(self, day: i64) -> i64 {
        civil(self.today() + day).0
    }

    /// The week, month, quarter or year that is `step` after the one of today.
    fn calendar(self, stretch: Stretch, step: i64) -> Calendar {
        let (year, month, _) = civil(self.today());
        let start = |step: i64| {
            let after = |month: i64| {
                let first = days(year + month.div_euclid(12), month.rem_euclid(12) + 1, 1);
                first - self.today()
            };
            match stretch {
                Stretch::Week => step * 7 - self.weekday(0),
                Stretch::Month => after(month - 1 + step),
                Stretch::Quarter => after((month - 1) / 3 * 3 + step * 3),
                Stretch::Year => after(step * 12),
            }
        };
        Calendar {
            stretch,
            from: start(step),
            to: start(step + 1) - 1,
            before: start(step) - start(step - 1),
        }
    }

    /// "31 December"
    pub fn date(self, day: i64) -> String {
        let (_, month, date) = civil(self.today() + day);
        format!("{date} {}", MONTHS[month as usize - 1])
    }

    /// "14 to 20 December", "28 November to 4 December"
    pub fn dates(self, from: i64, to: i64) -> String {
        let (_, a, first) = civil(self.today() + from);
        let (_, b, _) = civil(self.today() + to);
        if from == to {
            self.date(to)
        } else if a == b {
            format!("{first} to {}", self.date(to))
        } else {
            format!("{} to {}", self.date(from), self.date(to))
        }
    }

    /// "today", "tomorrow", "on Thursday", "on 31 December".
    pub fn name(self, day: i64) -> String {
        match day {
            0 => "today".into(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            -6..=6 => format!("on {}", self.weekday_name(day)),
            _ => format!("on {}", self.date(day)),
        }
    }
}

// Howard Hinnant's calendar arithmetic, on days since 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}

fn days(year: i64, month: i64, date: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + date - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

type Span = (i64, i64);
const EVER: i64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stretch {
    /// From Monday.
    Week,
    Month,
    Quarter,
    Year,
}

impl Stretch {
    fn named(text: &str) -> Option<Self> {
        Some(match unit(text)? {
            7 => Self::Week,
            30 => Self::Month,
            90 => Self::Quarter,
            365 => Self::Year,
            _ => return None,
        })
    }
}

/// A week, month, quarter or year of the calendar: "this month", "last week", "in November".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Calendar {
    pub stretch: Stretch,
    /// Its first and its last day, which can be still to come.
    pub from: i64,
    pub to: i64,
    /// How many days the one before it has. That many days earlier lies the same day of it.
    pub before: i64,
}

impl Calendar {
    /// Whether it is the one that today belongs to.
    pub fn goes_on(self) -> bool {
        self.from <= 0 && self.to >= 0
    }
}

/// A stretch of days. "On Friday" is the last one for a message and the next one for a
/// meeting, so both readings are kept.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct When {
    pub back: Span,
    pub ahead: Span,
    /// Minutes of the day, for "tomorrow afternoon".
    pub hours: Option<Span>,
    /// For numbers over time: how many days, and how long ago they ended.
    pub window: Option<(u16, u16)>,
    /// How to say it back: "tomorrow", "in the last 7 days", "on Thursday".
    pub said: String,
    /// The same for whatever looks back, where that is another day: "on 14 December" for "the
    /// 14th", which is "on 14 January" for plans.
    pub was: Option<String>,
    /// "My day" is today only until someone says which day.
    pub vague: bool,
    /// Measured from one of the person's own events.
    pub beside: bool,
    /// "The week before", "the day after": counted from whatever was just asked about.
    pub shift: i8,
    /// "The last 30 days" rather than "this month": a stretch to look along.
    pub rolling: bool,
    pub calendar: Option<Calendar>,
    /// Whether it is after an event rather than before it, and when that ends or starts:
    /// "after my call" is the rest of the day too.
    pub edge: Option<(bool, i64)>,
}

impl When {
    fn new(back: Span, ahead: Span, said: impl Into<String>) -> Self {
        let (from, to) = (back.0.max(-i64::from(MAX_WINDOW_DAYS)), back.1.min(0));
        Self {
            back,
            ahead,
            hours: None,
            window: (from <= to).then(|| {
                (
                    (to - from + 1).min(MAX_WINDOW_DAYS.into()) as u16,
                    -to as u16,
                )
            }),
            said: said.into(),
            was: None,
            vague: false,
            beside: false,
            shift: 0,
            rolling: false,
            calendar: None,
            edge: None,
        }
    }

    /// The days a number is read over, and which ones a change is measured against.
    pub fn over(&self, now: Now) -> Option<Window> {
        let (days, ago) = self.window?;
        let window = Window::last(days, now).ending(ago);
        Some(match self.calendar {
            Some(calendar) => window.against(calendar.before.min(MAX_WINDOW_DAYS.into()) as u16),
            None => window,
        })
    }

    /// How many days say more than "this month" does on the first day of it.
    pub fn has_just_begun(&self) -> Option<i64> {
        let calendar = self.calendar.filter(|it| it.from == 0)?;
        Some(match calendar.stretch {
            Stretch::Week => 7,
            Stretch::Month => 30,
            Stretch::Quarter => 90,
            Stretch::Year => 365,
        })
    }

    /// From when these days end: "from Friday" for "until Friday".
    pub fn onwards(&mut self) {
        self.ahead = (self.ahead.1, EVER);
        self.back = (0, 0);
        self.said = self.said.replacen("until", "from", 1);
    }

    /// Looking back, "the 14th" is the last one there was.
    pub fn look_back(&mut self) {
        if let Some(was) = self.was.take() {
            self.said = was;
        }
    }

    /// As many days as `next` has, right after these.
    pub fn followed_by(&self, next: &Self, day: Day) -> Self {
        let from = self.ahead.1 + 1;
        let to = from + (next.ahead.1 - next.ahead.0);
        let said = if from == to {
            day.name(from)
        } else {
            format!("from {}", day.dates(from, to))
        };
        Self::new((from, to), (from, to), said)
    }

    /// The same number of days just before some others: "and the week before?" Before a month of
    /// the calendar comes a whole month.
    pub fn before(&self, day: Day) -> Option<Self> {
        let (days, ago) = self.window?;
        let to = -i64::from(ago) - i64::from(days);
        let calendar = self.calendar.and_then(|it| {
            let mut earlier = (1..=60).map(|n| day.calendar(it.stretch, -n));
            earlier.find(|one| one.to < it.from)
        });
        let span = match calendar {
            Some(calendar) => (calendar.from, calendar.to),
            None => (to + 1 - i64::from(days), to),
        };
        let said = if days == 1 {
            day.name(to)
        } else {
            format!("from {}", day.dates(span.0, span.1))
        };
        Some(Self {
            calendar,
            ..Self::new(span, span, said)
        })
    }

    /// "Before the launch", for something `n` days away.
    pub fn beside(word: &str, n: i64, name: &str) -> Self {
        let said = format!("{word} “{name}”");
        let (back, ahead) = match word {
            "before" => ((-EVER, n - 1), (0.min(n - 1), n - 1)),
            // Something written after a visit may well be from the same evening.
            "after" => ((n, 0), (n + i64::from(n >= 0), EVER)),
            "since" => ((n, 0), (n, 0)),
            _ => ((0, 0), (0, n)),
        };
        Self {
            beside: true,
            ..Self::new(back, ahead, said)
        }
    }

    /// "The day before the launch", "two weeks after the trip", for something `n` days away.
    pub fn counted(n: i64, days: i64, after: bool, said: String) -> Self {
        let span = match (after, days % 7) {
            // A week is all of its days.
            (true, 0) => (n + days - 6, n + days),
            (false, 0) => (n - days, n - days + 6),
            (true, _) => (n + days, n + days),
            (false, _) => (n - days, n - days),
        };
        Self::new(span, span, said)
    }

    /// The stretch like this one that today belongs to, if this one is over: "better than last
    /// week" is about this week.
    pub fn as_baseline(&self, day: Day) -> Option<Self> {
        let (days, ago) = self.window?;
        let current = |stretch: Stretch| {
            let name = match stretch {
                Stretch::Week => "week",
                Stretch::Month => "month",
                Stretch::Quarter => "quarter",
                Stretch::Year => "year",
            };
            Self::current(day.calendar(stretch, 0), name)
        };
        if let Some(calendar) = self.calendar {
            return (ago > 0).then(|| current(calendar.stretch));
        }
        // "Since last week" starts there and ends now.
        let whole = match self.said.strip_prefix("since ") {
            Some("last week") => return Some(current(Stretch::Week)),
            Some("last month") => return Some(current(Stretch::Month)),
            Some("yesterday") => 1,
            // "Versus a month ago"
            _ if self.said.ends_with(" days ago") => {
                let n = self.said.split(' ').next()?.parse().ok()?;
                return Some(Self::last(n));
            }
            _ if ago > 0 => days,
            _ => return None,
        };
        Some(Self::last(whole.into()))
    }

    fn day(n: i64, day: Day) -> Self {
        Self::new((n, n), (n, n), day.name(n))
    }

    /// The last `n` days, counting today.
    pub fn last(n: i64) -> Self {
        let said = if n == 1 {
            "today".into()
        } else {
            format!("in the last {n} days")
        };
        Self {
            rolling: n > 1,
            ..Self::new((1 - n, 0), (1 - n, 0), said)
        }
    }

    /// "This month": the days of it until today for whatever looks back, and the rest of it for
    /// plans. A week ends on Sunday, even when that is today.
    fn current(calendar: Calendar, name: &str) -> Self {
        Self {
            calendar: Some(calendar),
            ..Self::new((calendar.from, 0), (0, calendar.to), format!("this {name}"))
        }
    }

    fn next(n: i64) -> Self {
        let to = if n < 7 { n } else { n - 1 };
        Self::new((0, 0), (0, to), format!("in the next {n} days"))
    }

    fn rolling(mut self, days: u16) -> Self {
        self.window = Some((days, 0));
        self
    }

    pub fn holds(&self, day: i64, minutes: Option<Span>, ahead: bool) -> bool {
        let (from, to) = if ahead { self.ahead } else { self.back };
        (from..=to).contains(&day)
            && self.hours.is_none_or(|(from, to)| {
                minutes.is_none_or(|(start, end)| start <= to && end >= from)
            })
    }
}

pub(crate) fn number(text: &str) -> Option<i64> {
    const SMALL: [&str; 13] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve",
    ];
    if let Some(n) = SMALL.iter().position(|w| *w == text) {
        return Some(n as i64);
    }
    match text {
        "couple" => Some(2),
        "few" => Some(3),
        "several" => Some(5),
        "thirteen" => Some(13),
        "fourteen" => Some(14),
        "fifteen" => Some(15),
        "sixteen" => Some(16),
        "seventeen" => Some(17),
        "eighteen" => Some(18),
        "nineteen" => Some(19),
        "twenty" => Some(20),
        "thirty" => Some(30),
        "forty" => Some(40),
        "fifty" => Some(50),
        "sixty" => Some(60),
        "seventy" => Some(70),
        "eighty" => Some(80),
        "ninety" => Some(90),
        _ => text.parse().ok().filter(|n| (0..100_000).contains(n)),
    }
}

/// "second", "2nd". Counts from one.
pub(crate) fn ordinal(text: &str) -> Option<i64> {
    const NAMES: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    if let Some(n) = NAMES.iter().position(|w| *w == text) {
        return Some(n as i64 + 1);
    }
    ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| text.strip_suffix(end)?.parse().ok())
}

pub(crate) fn unit(text: &str) -> Option<i64> {
    Some(match text {
        "day" | "days" | "night" | "nights" => 1,
        "week" | "weeks" | "wk" | "wks" => 7,
        "fortnight" => 14,
        "month" | "months" => 30,
        "quarter" => 90,
        "year" | "years" | "yr" => 365,
        _ => return None,
    })
}

fn weekday(text: &str) -> Option<i64> {
    let name = text.strip_suffix('s').unwrap_or(text);
    WEEKDAYS
        .iter()
        .position(|w| {
            let w = w.to_lowercase();
            w == name || w == text
        })
        .or(match text {
            "mon" => Some(0),
            "tue" | "tues" => Some(1),
            "wed" | "weds" => Some(2),
            "thu" | "thur" | "thurs" => Some(3),
            "fri" => Some(4),
            "sat" => Some(5),
            "sun" => Some(6),
            _ => None,
        })
        .map(|n| n as i64)
}

fn month(text: &str) -> Option<i64> {
    MONTHS
        .iter()
        .position(|m| {
            let m = m.to_lowercase();
            // "may" alone is nearly always the verb.
            m != "may" && (m == text || text.len() >= 3 && text.len() <= 4 && m.starts_with(text))
        })
        .map(|n| n as i64 + 1)
}

fn part(text: &str) -> Option<Span> {
    Some(match text {
        "morning" | "am" => (0, 12 * 60 - 1),
        "midday" | "noon" | "lunchtime" => (11 * 60 + 30, 13 * 60 + 30),
        "afternoon" | "pm" => (12 * 60, 18 * 60 - 1),
        "evening" | "night" | "tonight" => (17 * 60, 24 * 60 - 1),
        _ => return None,
    })
}

/// "14:30", "3pm", "10:15am".
/// "At eleven", "by 5": the hour that is meant in the middle of a day.
fn hour(text: &str) -> Option<i64> {
    let n = number(text).filter(|n| (1..=12).contains(n))?;
    Some(60 * if n < 7 { n + 12 } else { n })
}

pub(crate) fn clock(text: &str) -> Option<i64> {
    let (body, shift) = match (text.strip_suffix("pm"), text.strip_suffix("am")) {
        (Some(body), _) => (body, Some(12)),
        (_, Some(body)) => (body, Some(0)),
        _ => (text, None),
    };
    let (hours, minutes) = match body.split_once(':') {
        Some((h, m)) => (h, m.parse().ok()?),
        None if shift.is_some() => (body, 0),
        None => return None,
    };
    let hours: i64 = hours.parse().ok()?;
    let hours = match shift {
        Some(shift) => hours % 12 + shift,
        None => hours,
    };
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Every stretch of time named in `words`, with the words that named it.
pub(crate) fn find(words: &[Word], day: Day) -> Vec<(Range<usize>, When)> {
    let reader = Reader { words, day };
    let mut found = vec![];
    let mut i = 0;
    while i < words.len() {
        if let Some((end, when)) = reader.phrase(i) {
            found.push((i..end, when));
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

/// Whether a word for a time could just as well be part of a name: "Kamakura weekend".
pub(crate) fn could_name(text: &str) -> bool {
    weekday(text).is_some()
        || month(text).is_some()
        || clock(text).is_some()
        || matches!(
            text,
            "weekend" | "morning" | "afternoon" | "evening" | "night" | "noon"
        )
}

struct Reader<'a> {
    words: &'a [Word],
    day: Day,
}

impl Reader<'_> {
    fn at(&self, i: usize) -> &str {
        self.words.get(i).map_or("", |w| w.text.as_str())
    }

    fn phrase(&self, i: usize) -> Option<(usize, When)> {
        let point = |i| self.point(i);
        let named = |word: &str, p: &When| {
            let said = p.said.trim_start_matches("on ").trim_start_matches("in ");
            format!("{word} {said}")
        };
        match self.at(i) {
            "between" | "from" => {
                let now = (self.at(i + 1) == "now").then(|| (i + 2, When::day(0, self.day)));
                let (j, a) = now.or_else(|| point(i + 1))?;
                if matches!(self.at(j), "and" | "to" | "until" | "till" | "through")
                    && let Some((end, b)) = point(j + 1)
                {
                    let said = format!("{} to {}", named("from", &a), b.said.replace("on ", ""));
                    let back = (a.back.0.min(b.back.1), a.back.0.max(b.back.1));
                    let mut to = b.ahead.1;
                    if to < a.ahead.0 {
                        to += 7;
                    }
                    return Some((end, When::new(back, (a.ahead.0, to), said)));
                }
                (self.at(i) == "from").then_some((j, a))
            }
            "since" => {
                let (end, mut p) = point(i + 1)?;
                p.look_back();
                let since = When::new((p.back.0, 0), (p.back.0, 0), named("since", &p));
                // "Since the start of the month" is this month.
                let calendar = p.calendar.filter(|it| it.goes_on() && it.from == p.back.0);
                Some((end, When { calendar, ..since }))
            }
            "until" | "till" | "til" | "by" => {
                let (end, p) = point(i + 1)?;
                let said = named(if self.at(i) == "by" { "by" } else { "until" }, &p);
                Some((end, When::new((0, 0), (0, p.ahead.1), said)))
            }
            // "Before the day ends", "before today is over"
            "before" if self.closing(i + 1).is_some() => self.closing(i + 1),
            "before" => {
                let (end, p) = point(i + 1)?;
                let said = named("before", &p);
                let ahead = (0.min(p.ahead.0 - 1), p.ahead.0 - 1);
                Some((end, When::new((-EVER, p.back.0 - 1), ahead, said)))
            }
            "after" => {
                let (end, p) = point(i + 1)?;
                let said = named("after", &p);
                Some((
                    end,
                    When::new((p.back.1 + 1, 0), (p.ahead.1 + 1, EVER), said),
                ))
            }
            // "In three days" is a day. "Within three days" is all of them.
            "in" | "within" if self.amount(i + 1).is_some() => {
                let (end, n) = self.amount(i + 1)?;
                if self.at(i) == "within" {
                    return Some((end, When::next(n)));
                }
                let end = end + usize::from(self.at(end) == "time");
                let slack = if n < 7 { 0 } else { 1 + n / 14 };
                let said = format!("in {n} days");
                Some((end, When::new((0, 0), (n - slack, n + slack), said)))
            }
            "for" | "over" | "during" | "past" if self.amount(i + 1).is_some() => {
                let (end, n) = self.amount(i + 1)?;
                Some((end, When::last(n)))
            }
            "older" | "earlier" if self.at(i + 1) == "than" => {
                let (end, n) = self.amount(i + 2)?;
                let said = format!("more than {n} days ago");
                Some((end, When::new((-EVER, -n - 1), (-EVER, -n - 1), said)))
            }
            "newer" | "later" if self.at(i + 1) == "than" => {
                let (end, n) = self.amount(i + 2)?;
                Some((end, When::last(n)))
            }
            // "What came in today" is not "in today".
            "in" if month(self.at(i + 1)).is_none()
                && !matches!(self.at(i + 1), "the" | "next" | "last" | "past") =>
            {
                None
            }
            // "What's on this week" is not "on this week".
            "on" if weekday(self.at(i + 1)).is_none()
                && self.date(i + 1).is_none()
                && self.at(i + 1) != "the" =>
            {
                None
            }
            // "Have to be at tomorrow" is not "at tomorrow".
            "at" if clock(self.at(i + 1)).is_none()
                && !matches!(self.at(i + 1), "the" | "noon" | "midday" | "night") =>
            {
                None
            }
            "on" | "at" | "in" | "during" | "over" | "for" | "of" | "throughout" => point(i + 1),
            _ => point(i),
        }
    }

    /// "the day ends", "today is over", "the week is out": what is left of it.
    fn closing(&self, i: usize) -> Option<(usize, When)> {
        let i = i + usize::from(matches!(self.at(i), "the" | "this" | "my"));
        let end = match (self.at(i + 1), self.at(i + 2)) {
            ("ends" | "finishes" | "closes" | "end", _) => i + 2,
            ("is", "over" | "out" | "done" | "up" | "through") => i + 3,
            _ => return None,
        };
        match self.at(i) {
            "day" | "today" | "evening" | "tonight" => Some((end, When::day(0, self.day))),
            "week" => {
                let left = 6 - self.day.weekday(0);
                Some((end, When::new((0, 0), (0, left), "by the end of the week")))
            }
            _ => None,
        }
    }

    /// "three weeks", "a couple of days", "30 days", in days.
    fn amount(&self, i: usize) -> Option<(usize, i64)> {
        let mut j = i + usize::from(matches!(self.at(i), "a" | "an" | "the"));
        let article = j > i;
        let n = match number(self.at(j)) {
            Some(n) => {
                j += 1 + usize::from(self.at(j + 1) == "of");
                n
            }
            None if article => 1,
            None => return None,
        };
        let days = unit(self.at(j))?;
        Some((j + 1, (n * days).max(1)))
    }

    fn point(&self, i: usize) -> Option<(usize, When)> {
        let day = self.day;
        let today = day.weekday(0);
        let i = i + usize::from(matches!(self.at(i), "the" | "my" | "our"));
        let word = self.at(i);
        let next = self.at(i + 1);
        // "Tomorrow", "Friday" and the like can each be followed by a part of the day.
        let parted = |end: usize, mut when: When| {
            // "Tomorrow morning", "on the 20th in the morning"
            let apart = self.at(end) == "in" && self.at(end + 1) == "the";
            let at = end + if apart { 2 } else { 0 };
            if let Some(hours) = part(self.at(at)) {
                let of = if apart { "in the " } else { "" };
                when.hours = Some(hours);
                when.said = format!("{} {of}{}", when.said, self.at(at));
                when.was = when.was.map(|was| format!("{was} {of}{}", self.at(at)));
                return Some((at + 1, when));
            }
            if self.at(end) == "at"
                && let Some(time) = clock(self.at(end + 1)).or_else(|| hour(self.at(end + 1)))
            {
                when.hours = Some((time, time));
                return Some((end + 2, when));
            }
            Some((end, when))
        };
        if let Some((end, days)) = self.amount(i) {
            match self.at(end) {
                "ago" => {
                    let slack = if days < 7 { 0 } else { 1 + days / 14 };
                    let span = (-days - slack, -days + slack);
                    return Some((end + 1, When::new(span, span, format!("{days} days ago"))));
                }
                "from" if self.at(end + 1) == "now" => {
                    return Some((
                        end + 2,
                        When::new((0, 0), (days, days), day.name(days).clone()),
                    ));
                }
                // "How many a day" is a rate, not a stretch of time.
                _ if number(word).is_some() => return Some((end, When::last(days))),
                _ => {}
            }
        }
        // "At noon tomorrow", "at 3pm on Friday"
        let noon = matches!(word, "noon" | "midday").then_some(12 * 60);
        if let Some(time) = clock(word).or(noon) {
            let next = i + 1 + usize::from(self.at(i + 1) == "on");
            let dated = !self.at(next).is_empty();
            let that_day = dated.then(|| self.point(next)).flatten();
            let that_day = that_day.filter(|(_, d)| d.ahead.0 == d.ahead.1 && d.hours.is_none());
            if let Some((end, mut when)) = that_day {
                when.hours = Some((time, time));
                when.said = format!("{} at {word}", when.said);
                return Some((end, when));
            }
        }
        if let Some(time) = clock(word) {
            let mut when = When::new((-EVER, EVER), (0, EVER), format!("at {word}"));
            when.hours = Some((time, time));
            return Some((i + 1, when));
        }
        match (word, next) {
            ("today", _) => return parted(i + 1, When::day(0, day)),
            ("tonight", _) => {
                let mut when = When::day(0, day);
                when.hours = part("tonight");
                when.said = "tonight".into();
                return Some((i + 1, when));
            }
            ("tomorrow", _) => return parted(i + 1, When::day(1, day)),
            ("yesterday", _) => return parted(i + 1, When::day(-1, day)),
            ("day", "after") if self.at(i + 2) == "tomorrow" => {
                return parted(i + 3, When::day(2, day));
            }
            ("day", "before") if self.at(i + 2) == "yesterday" => {
                return parted(i + 3, When::day(-2, day));
            }
            // "And the day after?" is counted from the day on show.
            ("day" | "week", "after") if !matches!(self.at(i + 2), "tomorrow" | "next") => {
                let mut when = if word == "day" {
                    When::day(1, day)
                } else {
                    self.period(1, word)?
                };
                when.shift = 1;
                return Some((i + 2, when));
            }
            // "The week before last", and "the week before" what is on show.
            ("week" | "month", "before" | "prior") => {
                let last = self.at(i + 2) == "last";
                let mut when = self.period(-2, word)?;
                when.said = format!("the {word} before last");
                when.shift = if last { 0 } else { -1 };
                return Some((i + 2 + usize::from(last), when));
            }
            ("last", "night") => {
                let mut when = When::day(-1, day).rolling(1);
                when.hours = part("night");
                when.said = "last night".into();
                return Some((i + 2, when));
            }
            // "The last day of the year"
            ("last" | "first", "day") if self.at(i + 2) == "of" => {
                let j = i + 3 + usize::from(matches!(self.at(i + 3), "the" | "this"));
                let (year, month, _) = civil(day.today());
                let (from, next) = match self.at(j) {
                    "year" => (days(year, 1, 1), days(year + 1, 1, 1)),
                    "month" => (
                        days(year, month, 1),
                        days(year + month / 12, month % 12 + 1, 1),
                    ),
                    "week" => (day.today() - today, day.today() - today + 7),
                    _ => return None,
                };
                let at = if word == "last" { next - 1 } else { from } - day.today();
                let span = (at.min(0), at.min(0));
                return Some((j + 1, When::new(span, (at, at), day.name(at))));
            }
            ("end" | "rest", "of") => {
                let j = i + 2 + usize::from(self.at(i + 2) == "the");
                let to = match self.at(j) {
                    "day" => 0,
                    "week" => 6 - today,
                    "month" => 29,
                    _ => return None,
                };
                let said = format!("by the end of the {}", self.at(j));
                return Some((j + 1, When::new((0, 0), (0, to), said)));
            }
            _ => {}
        }
        // "Mistaking it for the sun" is not about Sunday.
        let star = i > 0 && word.len() < 4 && matches!(self.at(i - 1), "the" | "my" | "our");
        if let Some(target) = weekday(word).filter(|_| !star) {
            let (ahead, back) = (
                (target - today).rem_euclid(7),
                -(today - target).rem_euclid(7),
            );
            let said = format!("on {}", WEEKDAYS[target as usize]);
            return parted(i + 1, When::new((back, back), (ahead, ahead), said));
        }
        if let Some(found) = self.date(i) {
            return parted(found.0, found.1);
        }
        // "The start of November", "the beginning of the month"
        if matches!(word, "start" | "beginning") && next == "of" {
            // The month on the calendar, and not the last thirty days.
            let j = i + 2 + usize::from(matches!(self.at(i + 2), "the" | "this" | "our"));
            if let Some(stretch) = Stretch::named(self.at(j)) {
                let calendar = day.calendar(stretch, 0);
                let first = (calendar.from, calendar.from);
                let said = format!("the start of the {}", self.at(j));
                let when = When {
                    calendar: Some(calendar),
                    ..When::new(first, first, said)
                };
                return Some((j + 1, when));
            }
            let (end, whole) = self.point(i + 2)?;
            let first = (whole.back.0, whole.back.0);
            let said = whole.said.trim_start_matches("in ").to_owned();
            let said = format!("the start of {}", said.replace("this ", "the "));
            let when = When {
                calendar: whole.calendar,
                ..When::new(first, first, said)
            };
            return Some((end, when));
        }
        if word == "weekend" {
            return Some((i + 1, self.weekend(0)));
        }
        // "My day", "the week ahead".
        let alone = i > 0 && matches!(self.at(i - 1), "my" | "our" | "the");
        match word {
            // "The day we saw the hall" is not today.
            "day" | "week"
                if alone
                    && matches!(next, "i" | "we" | "he" | "she" | "they" | "that" | "when") =>
            {
                return None;
            }
            "day" if alone && !matches!(next, "by" | "to") => {
                let mut when = When::day(0, day);
                when.vague = true;
                return Some((i + 1, when));
            }
            // "The week so far" began on Monday. "My week" is any seven days.
            "week" | "month" | "quarter" | "year"
                if alone && matches!((next, self.at(i + 2)), ("so", "far") | ("to", "date")) =>
            {
                return Some((i + 3, self.period(0, word)?));
            }
            "week" | "month" if alone => {
                let days = unit(word)?;
                let said = format!("this {word}");
                let mut when = When::new((1 - days, 0), (0, days - 1), said);
                when.vague = true;
                return Some((i + 1, when));
            }
            _ => {}
        }
        let step = match word {
            "this" | "current" => 0,
            "next" | "coming" | "following" | "upcoming" => 1,
            "last" | "past" | "previous" => -1,
            _ => return None,
        };
        // "The last three", "next 30": how many comes before the unit.
        if step != 0
            && let Some(n) = number(next)
        {
            let j = i + 2 + usize::from(self.at(i + 2) == "of");
            let days = n * unit(self.at(j))?;
            let when = if step > 0 {
                When::next(days)
            } else {
                When::last(days)
            };
            return Some((j + 1, when));
        }
        if let Some(hours) = part(next).filter(|_| step == 0) {
            let mut when = When::day(0, day);
            when.hours = Some(hours);
            when.said = format!("this {next}");
            return Some((i + 2, when));
        }
        if let Some(target) = weekday(next) {
            let n = match step {
                0 => (target - today).rem_euclid(7),
                1 => 7 - today + target,
                _ => -((today - target - 1).rem_euclid(7) + 1),
            };
            let said = format!("on {} {}", day.weekday_name(n), day.date(n));
            return parted(i + 2, When::new((n, n), (n, n), said));
        }
        if next == "weekend" {
            return Some((i + 2, self.weekend(step)));
        }
        // "Last month" is on the calendar. "The last month" is the thirty days up to now.
        let article = i > 0 && self.at(i - 1) == "the";
        if word == "past" || word == "last" && article && unit(next).is_some_and(|n| n > 1) {
            return Some((i + 2, When::last(unit(next)?)));
        }
        Some((i + 2, self.period(step, next)?))
    }

    /// "This", "next" and "last" go by the calendar.
    fn period(&self, step: i64, name: &str) -> Option<When> {
        let days = unit(name).filter(|n| *n > 1)?;
        let calendar = Stretch::named(name).map(|stretch| self.day.calendar(stretch, step));
        let said = format!(
            "{} {name}",
            match step {
                0 => "this",
                1.. => "next",
                _ => "last",
            }
        );
        let (from, to) = match calendar {
            Some(calendar) if step == 0 => return Some(When::current(calendar, name)),
            Some(calendar) => (calendar.from, calendar.to),
            None if step == 0 => return Some(When::new((1 - days, 0), (0, days - 1), said)),
            None if step > 0 => (days, 2 * days - 1),
            None => (1 - 2 * days, -days),
        };
        Some(When {
            calendar,
            ..When::new((from, to), (from, to), said)
        })
    }

    fn weekend(&self, step: i64) -> When {
        let today = self.day.weekday(0);
        let saturday = 5 - today;
        let ahead = saturday + if step > 0 { 7 } else { 0 };
        let back = if saturday > 0 || step < 0 {
            saturday - 7
        } else {
            saturday
        };
        let said = match step {
            1 => "next weekend",
            -1 => "last weekend",
            _ => "over the weekend",
        };
        let span = if step < 0 { back } else { ahead };
        When::new(
            (back, back + 1),
            (span.max(0).min(span + 1), span + 1),
            said,
        )
    }

    /// Days that go by a name, as how many words it took, a month and a date.
    fn holiday(&self, i: usize) -> Option<(usize, i64, i64)> {
        let (word, next, third) = (self.at(i), self.at(i + 1), self.at(i + 2));
        Some(match (word, next) {
            ("christmas" | "xmas", "eve") => (2, 12, 24),
            ("christmas" | "xmas", "day") => (2, 12, 25),
            ("christmas" | "xmas", _) => (1, 12, 25),
            ("boxing", "day") => (2, 12, 26),
            ("new", "year" | "years") if third == "eve" => (3, 12, 31),
            ("new", "year" | "years") if third == "day" => (3, 1, 1),
            ("new", "year" | "years") => (2, 1, 1),
            ("valentine" | "valentines", "day") => (2, 2, 14),
            ("halloween", _) => (1, 10, 31),
            _ => return None,
        })
    }

    /// "25 December", "Dec 25th", "the 25th", "in December".
    fn date(&self, i: usize) -> Option<(usize, When)> {
        let day_of = |text: &str| {
            ordinal(text)
                .or_else(|| text.parse().ok())
                .filter(|d| (1..=31).contains(d))
        };
        let (word, next) = (self.at(i), self.at(i + 1));
        let (end, month, date) = if let Some((n, m, d)) = self.holiday(i) {
            (i + n, Some(m), Some(d))
        } else if let Some(m) = month(word) {
            match day_of(next) {
                Some(d) => (i + 2, Some(m), Some(d)),
                None => (i + 1, Some(m), None),
            }
        } else {
            let d = day_of(word)?;
            let j = i + 1 + usize::from(next == "of");
            match month(self.at(j)) {
                Some(m) => (j + 1, Some(m), Some(d)),
                None if ordinal(word).is_some() && word.as_bytes()[0].is_ascii_digit() => {
                    (i + 1, None, Some(d))
                }
                None => return None,
            }
        };
        let (year, this_month, _) = civil(self.day.today());
        // The nearest one each way, whatever the year.
        let near: Vec<Span> = match month {
            Some(m) => (year - 1..=year + 1)
                .map(|y| match date {
                    Some(d) => (days(y, m, d), days(y, m, d)),
                    None => (days(y, m, 1), days(y + m / 12, m % 12 + 1, 1) - 1),
                })
                .collect(),
            None => (-1..=1)
                .map(|step| {
                    let m = this_month - 1 + step;
                    let d = days(year + m.div_euclid(12), m.rem_euclid(12) + 1, date.unwrap());
                    (d, d)
                })
                .collect(),
        };
        let today = self.day.today();
        let near: Vec<Span> = near.iter().map(|s| (s.0 - today, s.1 - today)).collect();
        let ahead = *near.iter().find(|s| s.1 >= 0)?;
        let back = *near.iter().rev().find(|s| s.0 <= 0)?;
        let said = match date {
            Some(_) => format!("on {}", self.day.date(ahead.0)),
            None => format!("in {}", MONTHS[month? as usize - 1]),
        };
        let mut when = When::new((back.0, back.1.min(0)), ahead, said);
        when.calendar = date.is_none().then(|| {
            let (_, _, last) = civil(today + back.0 - 1);
            Calendar {
                stretch: Stretch::Month,
                from: back.0,
                to: back.1,
                before: last,
            }
        });
        let other = date.is_some() && back.0 != ahead.0;
        when.was = other.then(|| format!("on {}", self.day.date(back.0)));
        Some((end, when))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::words::read;

    /// Tuesday 22 December 2026, 09:20 UTC.
    const DAY: Day = Day {
        now: 1_797_931_200_000,
        offset: 0,
    };

    fn one(text: &str) -> When {
        let mut found = find(&read(text), DAY);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        found.remove(0).1
    }

    #[test]
    fn plans_look_ahead() {
        for (text, span) in [
            ("due tomorrow", (1, 1)),
            ("the day after tomorrow", (2, 2)),
            ("on Thursday", (2, 2)),
            ("next Thursday", (9, 9)),
            ("this week", (0, 5)),
            ("next week", (6, 12)),
            ("the weekend", (4, 5)),
            ("in 3 days", (3, 3)),
            ("on 31 December", (9, 9)),
            ("New Year's Eve", (9, 9)),
            ("on Christmas Day", (3, 3)),
            ("Jan 2nd", (11, 11)),
            ("the 3rd", (12, 12)),
            ("until Friday", (0, 3)),
            ("between Thursday and Monday", (2, 6)),
            ("within two weeks", (0, 13)),
            ("next month", (10, 40)),
        ] {
            assert_eq!(one(text).ahead, span, "{text}");
        }
        let afternoon = one("tomorrow afternoon");
        assert!(afternoon.holds(1, Some((13 * 60, 14 * 60)), true));
        assert!(!afternoon.holds(1, Some((8 * 60, 9 * 60)), true));
        assert!(one("at 3pm").holds(4, Some((14 * 60, 16 * 60)), true));
    }

    #[test]
    fn this_week_stops_on_the_local_sunday() {
        // The same instant is Sunday in one place and Monday in the other.
        let now = days(2026, 12, 28) * 86_400_000;
        for (offset, back, ahead) in [(-60, (-6, 0), (0, 0)), (60, (0, 0), (0, 6))] {
            let day = Day { now, offset };
            let week = &find(&read("this week"), day)[0].1;
            assert_eq!(week.back, back);
            assert_eq!(week.ahead, ahead);
            assert_eq!(find(&read("next week"), day)[0].1.ahead.0, ahead.1 + 1);
            assert_eq!(find(&read("next 7 days"), day)[0].1.ahead, (0, 6));
        }
    }

    #[test]
    fn messages_look_back() {
        for (text, span) in [
            ("on Friday", (-4, -4)),
            ("last Tuesday", (-7, -7)),
            ("since Sunday", (-2, 0)),
            ("last week", (-8, -2)),
            ("the past week", (-6, 0)),
            ("over the last couple of days", (-1, 0)),
            ("three days ago", (-3, -3)),
            ("last weekend", (-3, -2)),
            ("last month", (-51, -22)),
            ("the week before last", (-15, -9)),
            ("older than a week", (-EVER, -8)),
        ] {
            assert_eq!(one(text).back, span, "{text}");
        }
    }

    #[test]
    fn numbers_get_a_window_and_rates_do_not() {
        assert_eq!(one("for the last 30 days").window, Some((30, 0)));
        assert_eq!(one("past two weeks").window, Some((14, 0)));
        assert_eq!(one("yesterday").window, Some((1, 1)));
        assert_eq!(one("last night").window, Some((1, 0)));
        assert!(find(&read("how many do we get a day, day by day"), DAY).is_empty());
    }
}
