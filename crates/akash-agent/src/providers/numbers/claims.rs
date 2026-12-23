use std::sync::LazyLock;

use chrono::Month;
use regex::{Captures, Regex};
use text2num::{lang::English, replace_numbers_in_text};

#[derive(Eq, Hash, PartialEq)]
pub(super) enum Claim {
    Number(String, String),
    Date(Option<i32>, u32, u32),
    Clock(u32, u32),
    Day(String),
}

impl Claim {
    pub(super) fn number(n: f64, unit: &str) -> Self {
        Self::Number(n.to_string(), unit.to_string())
    }
}

// Match dates, times and quantities as wholes: a date isn't three independent
// values, and a count of 5 is not evidence for $5 or 5%.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    let month = r"(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
    let day = r"[0-9]{1,2}(?:st|nd|rd|th)?";
    let money = r"[$\x{a3}\x{a5}\x{20ac}]|(?:usd|gbp|eur|jpy|cad|aud|chf|inr)\b";
    Regex::new(&format!(r"(?xi)
        (?P<date>\b(?:[0-9]{{4}}[-/][0-9]{{1,2}}[-/][0-9]{{1,2}}
            |[0-9]{{1,2}}/[0-9]{{1,2}}(?:/[0-9]{{2,4}})?
            |(?:{month}\.?\s+{day}|{day}\s+(?:of\s+)?{month})(?:,?\s+[0-9]{{4}})?)\b)
      | (?P<day>\b(?:today|yesterday|tomorrow|mon(?:day)?|tue(?:sday)?|wed(?:nesday)?|thu(?:rsday)?|fri(?:day)?|sat(?:urday)?|sun(?:day)?)\b)
      | (?P<clock>\b[0-9]{{1,2}}(?::[0-9]{{2}}(?:\s*[ap]\.?m)?|\s*[ap]\.?m)\b)
      | (?P<negative>[-\x{{2212}}]|(?:minus|negative)\s+)?
        (?:(?P<prefix>{money})\s*)?
        (?P<value>(?:\d{{1,3}}(?:,\d{{3}})+|\d+)(?:\.\d+)?|\.\d+)
        (?:(?P<scale>[kmb]|\s+(?:thousand|million|billion|trillion))\b)?
        (?:[-\s]*(?:
            (?:(?:finished|completed?|full|comparable|matching|matched)\s+)?
                (?P<duration>days?|hours?|hrs?|h|minutes?|mins?)\b
          | (?P<suffix>%|{money}|(?:percent(?:age)?|dollars?|pounds?|euros?|yen)\b)
        ))?
    ")).expect("numeric claim syntax")
});

// "The one to answer" and "no one else" point at something. They don't count it.
static POINTING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:(?:the|no|any|every|each|this|that|which|another|some)\s+one|one\s+(?:of|else|another|by\s+one))\b",
    )
    .expect("pointing words")
});

pub(super) fn claims(text: &str) -> impl Iterator<Item = (String, Option<Claim>)> {
    let counted = POINTING.replace_all(text, "it");
    let digits = replace_numbers_in_text(&counted, &English::new(), 0.0).to_lowercase();
    TOKEN
        .captures_iter(&digits)
        .filter(|c| !is_order(c, &digits))
        .map(|c| (c[0].to_owned(), parse(&c)))
        .collect::<Vec<_>>()
        .into_iter()
}

/// First to ninth put things in order. Later ones usually name a day of the month.
fn is_order(c: &Captures<'_>, text: &str) -> bool {
    c.name("value").is_some_and(|value| {
        value.as_str().len() == 1
            && ["st", "nd", "rd", "th"]
                .iter()
                .any(|ending| text[value.end()..].starts_with(ending))
    })
}

fn parse(c: &Captures<'_>) -> Option<Claim> {
    if let Some(date) = c.name("date") {
        return parse_date(date.as_str());
    }
    if let Some(day) = c.name("day") {
        let name = day.as_str();
        return Some(Claim::Day(
            match name {
                "today" | "tomorrow" | "yesterday" => name,
                _ => &name[..3],
            }
            .into(),
        ));
    }
    if let Some(clock) = c.name("clock") {
        let text = clock.as_str().replace([' ', '.'], "");
        let time = text.trim_end_matches(['a', 'm', 'p']);
        let (hour, minute) = time.split_once(':').unwrap_or((time, "0"));
        let mut hour: u32 = hour.parse().ok()?;
        if text.ends_with("am") || text.ends_with("pm") {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if text.ends_with("pm") { 12 } else { 0 };
        }
        return Some(Claim::Clock(hour, minute.parse().ok()?));
    }
    let mut n = c
        .name("value")?
        .as_str()
        .replace(',', "")
        .parse::<f64>()
        .ok()?;
    if c.name("negative").is_some() {
        n = -n;
    }
    n *= match c.name("scale").map(|s| s.as_str().trim()) {
        Some("k" | "thousand") => 1e3,
        Some("m" | "million") => 1e6,
        Some("b" | "billion") => 1e9,
        Some("trillion") => 1e12,
        _ => 1.0,
    };
    let unit = match c
        .name("prefix")
        .or_else(|| c.name("suffix"))
        .or_else(|| c.name("duration"))
        .map(|s| s.as_str())
    {
        Some("$" | "dollar" | "dollars") => "USD",
        Some("\u{a3}" | "pound" | "pounds") => "GBP",
        Some("\u{a5}" | "yen") => "JPY",
        Some("\u{20ac}" | "euro" | "euros") => "EUR",
        Some("%" | "percent" | "percentage") => "%",
        Some("h" | "hr" | "hrs" | "hour" | "hours") => "h",
        Some("min" | "mins" | "minute" | "minutes") => "min",
        Some("day" | "days") => "days",
        Some(code) => return Some(Claim::number(n, &code.to_ascii_uppercase())),
        None => "",
    };
    n.is_finite().then(|| Claim::number(n, unit))
}

fn parse_date(text: &str) -> Option<Claim> {
    let mut parts = text
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty() && *p != "of");
    let first = parts.next()?;
    let second = parts.next()?;
    if first.len() == 4 && first.bytes().all(|b| b.is_ascii_digit()) {
        return Some(Claim::Date(
            Some(first.parse().ok()?),
            second.parse().ok()?,
            parts.next()?.parse().ok()?,
        ));
    }
    let month = |name: &str| {
        name.get(..3)?
            .parse::<Month>()
            .ok()
            .map(|m| m.number_from_month())
    };
    let day = |s: &str| {
        s.trim_end_matches(|c: char| c.is_ascii_alphabetic())
            .parse()
            .ok()
    };
    let (m, d) = if let Some(m) = month(first) {
        (m, day(second)?)
    } else if let Some(m) = month(second) {
        (m, day(first)?)
    } else {
        let m = first.parse().ok()?;
        let d = second.parse().ok()?;
        if m > 12 { (d, m) } else { (m, d) }
    };
    let year = match parts.next() {
        Some(s) => Some(s.parse::<i32>().ok()? + if s.len() == 2 { 2000 } else { 0 }),
        None => None,
    };
    Some(Claim::Date(year, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        claims(text).map(|(raw, _)| raw).collect()
    }

    #[test]
    fn counts_of_finished_days_are_durations_not_order_counts() {
        for sentence in [
            "Over the six finished days",
            "6 completed days",
            "6-day total",
        ] {
            let (_, claim) = claims(sentence).next().unwrap();
            assert!(claim == Some(Claim::number(6.0, "days")));
        }
        let (_, count) = claims("six finished lamps").next().unwrap();
        assert!(count == Some(Claim::number(6.0, "")));
    }

    #[test]
    fn order_and_pointing_words_are_not_quantities() {
        for text in [
            "Start with Kenji first.",
            "Kenji's is the one to answer first.",
            "No one else is waiting.",
            "The second room is at risk.",
            "One of them can wait.",
        ] {
            assert!(found(text).is_empty(), "{text}: {:?}", found(text));
        }
        assert_eq!(found("One email needs a reply."), ["1"]);
        assert_eq!(
            found("Three replies, and the third by the 14th."),
            ["3", "14"]
        );
        assert_eq!(found("Preorders are up 3%."), ["3%"]);
    }
}
