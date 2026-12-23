//! Small pieces of plain English.

use akash_cards::plain_text;

use crate::gather::facts::split;

/// "three" up to ten, digits from there.
pub(super) fn number(n: usize) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS.get(n).map_or_else(|| grouped(n), |w| (*w).into())
}

/// 12345 as "12,345".
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// "three emails". A `*` marks where the s goes: "email* from Kenji".
pub(super) fn count(n: usize, noun: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    let noun = if noun.contains('*') {
        noun.replacen('*', s, 1)
    } else {
        format!("{noun}{s}")
    };
    format!("{} {noun}", number(n))
}

pub(super) fn verb(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

/// "Kenji, Theo and Saoirse"
pub(super) fn join(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The same for names, and "Kenji, Theo, Ines and four others" when there are many.
pub(super) fn list(names: &[String]) -> String {
    if names.len() <= 5 {
        return join(names);
    }
    let others = number(names.len() - 3);
    format!("{} and {others} others", names[..3].join(", "))
}

/// As many of these as fit on a line, and how many more there are.
pub(super) fn some_of(names: &[String]) -> String {
    let most = if names.len() > 5 { 3 } else { 5 };
    let mut length = 0;
    let fits = names.iter().take(most).take_while(|name| {
        length += name.chars().count() + 2;
        length <= LARGEST
    });
    let fits = fits.count().max(1);
    match names.len() - fits.min(names.len()) {
        0 => join(names),
        more => format!("{} and {}", names[..fits].join(", "), count(more, "other")),
    }
}

pub(crate) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

pub(super) fn uncapital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next();
    // "PDF" and "UK" keep their capitals.
    if chars.clone().next().is_some_and(char::is_uppercase) {
        return text.into();
    }
    first.map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

/// A sentence, with a capital and an end.
pub(super) fn stopped(text: &str) -> String {
    let text = text.trim();
    let end = if text.ends_with(['.', '?', '!', '…']) {
        ""
    } else {
        "."
    };
    format!("{}{end}", capital(text))
}

/// Without the full stop, unless it belongs to the last word: "3 a.m."
pub(super) fn unstopped(text: &str) -> &str {
    let text = text.trim();
    match text.strip_suffix('.') {
        Some(rest) if !rest.ends_with('.') && !abbreviated(rest) => rest,
        _ => text,
    }
}

fn abbreviated(text: &str) -> bool {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    word.contains('.') && word.split('.').all(|part| part.chars().count() < 2)
}

pub(super) fn quoted(title: &str) -> String {
    format!("“{}”", title.trim())
}

/// A name as it can be said. Letters come from anyone, and a name is no place for an address:
/// "Booking.com" is Booking.
pub(crate) fn spoken(name: &str) -> String {
    const MOST: usize = 60;
    let odd = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '<' | '>' | '`' | '*' | '_' | '~' | '[' | ']' | '/' | '\\'
            )
    };
    let kept = name
        .split(odd)
        .filter(|word| !word.contains('@'))
        .map(|word| {
            if plain_text(word, 4 * MOST) {
                return word.to_owned();
            }
            let dots = |c: char| !c.is_alphanumeric() && !matches!(c, '-' | '\'' | '’' | '&' | ',');
            let parts: Vec<&str> = word.split(dots).filter(|part| !part.is_empty()).collect();
            match parts.as_slice() {
                [first, ..] if first.chars().count() > 2 => (*first).into(),
                parts => parts.join(" "),
            }
        });
    let kept: Vec<String> = kept.filter(|word| !word.is_empty()).collect();
    let name = kept.join(" ");
    if !plain_text(&name, 4 * MOST) {
        return "someone without a name".into();
    }
    if name.chars().count() > MOST {
        return cut(&name, MOST);
    }
    name
}

/// "in 9 days", "yesterday"
pub(super) fn away(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        n if n > 0 => format!("in {n} days"),
        n => format!("{} days ago", -n),
    }
}

pub(super) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// The first sentences that fit in a paragraph.
pub(super) fn shorten(text: &str) -> String {
    const PARAGRAPH: usize = 170;
    if text.chars().count() <= PARAGRAPH {
        return text.into();
    }
    let mut kept = String::new();
    for sentence in split(text) {
        if kept.chars().count() + sentence.chars().count() > PARAGRAPH {
            break;
        }
        if !kept.is_empty() {
            kept.push(' ');
        }
        kept.push_str(sentence);
    }
    if kept.is_empty() {
        return cut(text, PARAGRAPH);
    }
    kept
}

/// What reads at a glance in large type, and the most that still fits.
const LARGE: usize = 64;
const LARGEST: usize = 84;

/// The point of a text, short enough to set large. Whole sentences come first, then
/// what stands before "or", "and" or "but", then as many words as fit.
pub(super) fn short(text: &str) -> String {
    let text = text.trim();
    let long = |text: &str| text.chars().count();
    if long(text) <= LARGE {
        return capital(unstopped(text));
    }
    let sentences = split(text);
    let first = sentences.first().copied().unwrap_or(text);
    // "Climbing." alone says too little.
    let first = if long(first) < 12 && sentences.len() > 1 {
        let start = text.find(sentences[1]).unwrap_or(0);
        &text[..start + sentences[1].len()]
    } else {
        first
    };
    if long(first) <= LARGE {
        return capital(unstopped(first));
    }
    let ends = |marks: &[&str], most: usize| {
        let at = marks.iter().flat_map(|m| first.match_indices(m));
        at.map(|(at, _)| at)
            .filter(|at| (18..=most).contains(&long(&first[..*at])))
            .max()
    };
    let end = ends(&[", or ", ", and ", ", but ", "; "], LARGE)
        .or_else(|| (long(first) <= LARGEST).then_some(first.len()))
        .or_else(|| ends(&[", ", ": "], LARGEST));
    capital(&match end {
        Some(end) => unstopped(&first[..end]).to_owned(),
        None => cut(first, LARGEST),
    })
}

fn cut(text: &str, most: usize) -> String {
    let start: String = text.chars().take(most - 1).collect();
    let whole = start.rsplit_once(' ').map_or(start.as_str(), |(a, _)| a);
    format!("{}…", whole.trim_end_matches([',', ';', ':']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_sentence_gives_up_its_point() {
        for (long, point) in [
            (
                "Kenji needs the headcount by tomorrow evening, or you lose the second room.",
                "Kenji needs the headcount by tomorrow evening",
            ),
            (
                "Theo's brass hinges are four days late. Fly the 40 finished lamps, or wait?",
                "Theo's brass hinges are four days late",
            ),
            (
                "Priya loved the numbers and will introduce you to a shop in Kyoto next year.",
                "Priya loved the numbers and will introduce you to a shop in Kyoto next year",
            ),
            (
                "Climbing. The best day was 55 orders, when Slow Objects linked to it.",
                "Climbing. The best day was 55 orders, when Slow Objects linked to it",
            ),
            (
                "coffee for the studio, $34.50.",
                "Coffee for the studio, $34.50",
            ),
            ("Worse at 3 a.m.", "Worse at 3 a.m."),
        ] {
            assert_eq!(short(long), point);
        }
        assert!(short(&"word ".repeat(40)).chars().count() <= LARGEST);
    }

    #[test]
    fn counts_read_like_speech() {
        assert_eq!(count(1, "email* from Kenji"), "one email from Kenji");
        assert_eq!(count(3, "email* from Kenji"), "three emails from Kenji");
        assert_eq!(count(1240, "file"), "1,240 files");
    }
}
