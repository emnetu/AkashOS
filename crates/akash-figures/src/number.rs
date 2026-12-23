//! Numbers as text. Only exact arithmetic here and in the scales: `powi` and `log10`
//! may differ between the service and WebAssembly, and then so would the words.

use std::fmt;

use akash_proto::Unit;

/// A number as a person would write it. `to_string` gives all of it. The parts let a
/// unit be set smaller than its digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Digits(String),
    Unit(String),
}

impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.parts.iter().try_for_each(|part| match part {
            Part::Digits(text) | Part::Unit(text) => f.write_str(text),
        })
    }
}

impl Written {
    /// For a headline or a sentence: "1,284", "$308,160", "7 h 10 min", "4.8/5".
    pub fn full(value: f64, unit: &Unit) -> Self {
        let size = value.abs();
        if *unit == Unit::Hours {
            return Self::hours(value);
        }
        let (places, trim) = precision(size, unit, false);
        let (before, after) = affixes(unit, false);
        Self::signed(value, before, fixed(size, places, trim), &after)
    }

    /// For tight places: "1.3k", "$308k", "7.2 h", "4.8".
    pub fn short(value: f64, unit: &Unit) -> Self {
        let size = value.abs();
        if *unit == Unit::Hours && (size * 60.0).round() < 60.0 {
            return Self::hours(value);
        }
        let digits = if size.round() >= 1000.0 {
            compact(size)
        } else {
            let (places, trim) = precision(size, unit, true);
            fixed(size, places, trim)
        };
        let (before, after) = affixes(unit, true);
        Self::signed(value, before, digits, &after)
    }

    /// How long something takes, to the minute: "45 min", "2 h 30 min", "3 days".
    pub fn length(ms: i64) -> Self {
        let minutes = ms.max(0).saturating_add(30_000) / 60_000;
        let days = (minutes as f64 / 1440.0).round();
        let after = match minutes {
            0 => return Self::signed(0.0, "", "0".into(), " min"),
            1440 => " day",
            ..2880 => return Self::hours(minutes as f64 / 60.0),
            _ => " days",
        };
        Self::signed(days, "", fixed(days, 0, false), after)
    }

    /// How far apart two values are, as precisely as they are shown themselves.
    /// `None` when they would look the same. That says nothing about whether they are.
    pub(crate) fn between(a: f64, b: f64, unit: &Unit) -> Option<Self> {
        let written = Self::distance(a, b, unit, shown(a, unit).max(shown(b, unit)));
        let alike = Self::full(a, unit) == Self::full(b, unit);
        (!alike && written.shows_something()).then_some(written)
    }

    /// How far apart two values are, also when they would look the same.
    pub(crate) fn apart(a: f64, b: f64, unit: &Unit) -> Self {
        Self::between(a, b, unit).unwrap_or_else(|| Self::distance(a, b, unit, usize::MAX))
    }

    /// The difference between two values, with at most so many digits after the point.
    fn distance(a: f64, b: f64, unit: &Unit, most: usize) -> Self {
        let size = (a - b).abs().min(f64::MAX);
        if *unit == Unit::Hours {
            return Self::hours(size);
        }
        let (places, trim) = precision(size, unit, false);
        let (before, after) = match unit {
            Unit::Percent => ("", " points".to_owned()),
            Unit::Rating { .. } => ("", String::new()),
            _ => affixes(unit, false),
        };
        Self::signed(size, before, fixed(size, places.min(most), trim), &after)
    }

    /// A share of one in whole percent, or `None` when that rounds to nothing.
    pub(crate) fn percent(share: f64) -> Option<Self> {
        let digits = fixed((share * 100.0).abs(), 0, false);
        let written = Self::signed(1.0, "", digits, "%");
        written.shows_something().then_some(written)
    }

    /// A label on a scale. All of a scale's labels share their size and precision:
    /// `step` is `digits` times ten to the `power`.
    pub(crate) fn tick(value: f64, largest: f64, step: (f64, i32), unit: &Unit) -> Self {
        let (scale, zeros, suffix) = match largest {
            v if v >= HUGE => (1.0, 0, ""),
            v if v >= 1e12 => (1e12, 12, "T"),
            v if v >= 1e9 => (1e9, 9, "B"),
            v if v >= 1e6 => (1e6, 6, "M"),
            v if v >= 1e4 => (1e3, 3, "k"),
            _ => (1.0, 0, ""),
        };
        let size = value.abs() / scale;
        let digits = if size == 0.0 {
            "0".to_owned()
        } else {
            let (digits, power) = step;
            let places = (zeros - power + i32::from(digits.fract() != 0.0)).max(0);
            fixed(size, places as usize, false) + suffix
        };
        let (before, after) = affixes(unit, true);
        Self::signed(value, before, digits, &after)
    }

    fn hours(value: f64) -> Self {
        let size = value.abs();
        let minutes = (size * 60.0).round();
        if size == 0.0 || minutes >= 6000.0 {
            let (places, trim) = precision(size, &Unit::Hours, false);
            return Self::signed(value, "", fixed(size, places, trim), " h");
        }
        if minutes < 1.0 {
            return Self::full(value * 60.0, &Unit::Minutes);
        }
        let (hours, minutes) = ((minutes / 60.0).floor(), minutes % 60.0);
        if hours == 0.0 {
            return Self::signed(value, "", format!("{minutes}"), " min");
        }
        let mut written = Self::signed(value, "", format!("{hours}"), " h");
        if minutes > 0.0 {
            written.parts.pop();
            written.parts.extend([
                Part::Unit(" h ".into()),
                Part::Digits(format!("{minutes}")),
                Part::Unit(" min".into()),
            ]);
        }
        written
    }

    fn signed(value: f64, before: &str, digits: String, after: &str) -> Self {
        let mut parts = Vec::with_capacity(4);
        if value < 0.0 && digits.contains(|c: char| ('1'..='9').contains(&c)) {
            parts.push(Part::Digits("\u{2212}".into()));
        }
        if !before.is_empty() {
            parts.push(Part::Unit(before.into()));
        }
        parts.push(Part::Digits(digits));
        if !after.is_empty() {
            parts.push(Part::Unit(after.into()));
        }
        Self { parts }
    }

    fn shows_something(&self) -> bool {
        self.parts.iter().any(|part| match part {
            Part::Digits(text) => text.contains(|c: char| ('1'..='9').contains(&c)),
            Part::Unit(_) => false,
        })
    }
}

/// Past this a number is a power of ten, not something to count commas in.
const HUGE: f64 = 1e15;

fn affixes(unit: &Unit, tight: bool) -> (&'static str, String) {
    let (before, after) = match unit {
        Unit::Count => ("", ""),
        Unit::Percent => ("", "%"),
        Unit::Hours => ("", " h"),
        Unit::Minutes => ("", " min"),
        Unit::Rating { .. } if tight => ("", ""),
        Unit::Rating { out_of } => return ("", format!("/{out_of}")),
        Unit::Currency { code } => match code.as_str() {
            "USD" => ("$", ""),
            "EUR" => ("€", ""),
            "GBP" => ("£", ""),
            "JPY" => ("¥", ""),
            _ => return ("", format!(" {code}")),
        },
    };
    (before, after.to_owned())
}

/// Digits after the point, and whether trailing zeros there say nothing.
fn precision(size: f64, unit: &Unit, tight: bool) -> (usize, bool) {
    let places = |size: f64| match unit {
        Unit::Count => usize::from(size < 100.0) + usize::from(size < 1.0),
        Unit::Hours => usize::from(size < 100.0),
        Unit::Minutes => usize::from(size < 10.0),
        Unit::Percent => usize::from(size < if tight { 10.0 } else { 100.0 }),
        Unit::Rating { .. } => 1,
        Unit::Currency { code } => {
            let cents = if matches!(code.as_str(), "JPY" | "KRW") {
                0
            } else {
                2
            };
            let whole = round(size, cents).fract() == 0.0;
            let most = if tight { 100.0 } else { 1000.0 };
            if whole || size >= most { 0 } else { cents }
        }
    };
    let trim = matches!(unit, Unit::Count | Unit::Hours | Unit::Minutes);
    let normal = places(size);
    // Something small is still something: 0.004%, not 0.0%.
    if size > 0.0 && size * ten(normal as i32) < 1.0 {
        return (leading(size) + 1, true);
    }
    // 99.96% rounds into the next size up, and is 100% there, not 100.0%.
    (normal.min(places(round(size, normal))), trim)
}

/// Digits after the point that are left once zeros that say nothing are gone.
fn shown(value: f64, unit: &Unit) -> usize {
    let size = value.abs();
    let (mut places, trim) = precision(size, unit, false);
    while trim && places > 0 && round(size, places - 1) == round(size, places) {
        places -= 1;
    }
    places
}

/// Digits after the point up to the first that is not zero.
fn leading(size: f64) -> usize {
    let mut places = 0;
    let mut size = size;
    while size < 1.0 && places < 300 {
        size *= 10.0;
        places += 1;
    }
    places
}

fn round(size: f64, places: usize) -> f64 {
    let scale = ten(places as i32);
    let scaled = size * scale;
    if scaled < HUGE {
        scaled.round() / scale
    } else {
        size
    }
}

/// Exact up to 22, which covers every number anyone reads.
pub(crate) fn ten(power: i32) -> f64 {
    (0..power).fold(1.0, |n, _| n * 10.0)
}

fn fixed(size: f64, places: usize, trim: bool) -> String {
    if size >= HUGE || places > 7 {
        return format!("{size:.1e}");
    }
    let text = format!("{:.places$}", round(size, places));
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let rest = if trim {
        rest.trim_end_matches('0')
    } else {
        rest
    };
    let mut out = String::with_capacity(text.len() + 4);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out
}

fn compact(size: f64) -> String {
    for (scale, suffix) in [(1e3, "k"), (1e6, "M"), (1e9, "B"), (1e12, "T")] {
        let scaled = size / scale;
        let places = usize::from(scaled < 9.95);
        if round(scaled, places) < 1000.0 {
            return fixed(scaled, places, true) + suffix;
        }
    }
    fixed(size, 0, true)
}
