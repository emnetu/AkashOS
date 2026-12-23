//! Small pieces of plain English.

pub(super) fn count(n: usize, noun: &str) -> String {
    format!(
        "{} {noun}{}",
        grouped(n as f64),
        if n == 1 { "" } else { "s" }
    )
}

pub(super) fn verb(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

/// 12345 as "12,345".
pub(super) fn grouped(n: f64) -> String {
    let digits = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if n < 0.0 { format!("-{out}") } else { out }
}

/// "Kenji, Theo and Saoirse", "Kenji, Theo, Ines and 4 others".
pub(super) fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] if names.len() <= 5 => format!("{} and {last}", rest.join(", ")),
        _ => format!("{} and {} others", names[..3].join(", "), names.len() - 3),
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

pub(super) fn quoted(title: &str) -> String {
    format!("“{}”", title.trim_end_matches('.'))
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

pub(super) fn duration(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, 30) => format!("{h}.5 h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub(super) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{} MB", bytes / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

pub(super) fn shorten(text: &str) -> String {
    shorten_to(text, 170)
}

/// The first sentences that fit on a line this long.
pub(super) fn shorten_to(text: &str, line: usize) -> String {
    if text.chars().count() <= line {
        return text.into();
    }
    let mut kept = String::new();
    for sentence in text.split_inclusive(['.', '?', '!']) {
        if kept.chars().count() + sentence.chars().count() > line {
            break;
        }
        kept.push_str(sentence);
    }
    if kept.trim().is_empty() {
        let cut: String = text.chars().take(line - 1).collect();
        kept = format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a));
    }
    kept.trim_end().into()
}
