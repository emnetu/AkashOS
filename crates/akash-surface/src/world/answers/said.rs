//! What is said above and below the pieces of an answer.

use std::collections::HashSet;

use akash_proto::{Item, ItemBody, ItemKind, Provenance, ViewSpec};

use super::{numbers, pictures, proof, question::name, rows};
use crate::canvas::{
    cards::{
        Around, TOLD,
        format::{Clock, capital, count, first, typeset},
        measure::Asked,
    },
    frame::{WHOLE, added},
};

/// For this long nobody needs to be told when an answer was read.
const FRESH_MS: i64 = 10 * 60 * 1000;

/// What it is called in the world: the question, or the one thing it shows.
pub fn title(view: &ViewSpec) -> String {
    if is_opened(view) {
        typeset(&view.title)
    } else {
        capital(&typeset(&view.request))
    }
}

/// What it says from far away.
pub fn line(view: &ViewSpec) -> String {
    if let Some(evidence) = &view.evidence {
        let said = proof::quoted(evidence).map(|said| format!("“{said}”"));
        return said.unwrap_or_else(|| typeset(&view.title));
    }
    let said = view.summary.as_deref().map(|said| first(said).0);
    typeset(said.unwrap_or(&view.title))
}

/// Somebody opened one item. Then there was no question worth repeating.
pub fn is_opened(view: &ViewSpec) -> bool {
    let mut items = view.cards.iter().flat_map(|card| &card.items);
    let opens = |name: &str| opens(&view.request, name);
    opens(&view.title) || items.any(|item| opens(&item.title))
}

/// Whether these words open what is called this, with or without quotation marks.
fn opens(words: &str, name: &str) -> bool {
    let words = typeset(words);
    let called = words.strip_prefix("Open ");
    let quoted = called.and_then(|it| it.strip_prefix('“')?.strip_suffix('”'));
    [called, quoted].contains(&Some(&typeset(name)))
}

/// Whether it is one card, drawn in one of these ways.
pub fn only(view: &ViewSpec, variants: &[&str]) -> bool {
    matches!(view.cards.as_slice(), [card] if variants.contains(&card.variant.as_str()))
}

/// What the pieces have to know about the answer they are in.
pub fn around(view: &ViewSpec) -> Around {
    let told = only(view, &TOLD);
    let summary = view.summary.as_ref();
    let heard = summary.filter(|_| !told);
    Around {
        made_ms: view.created_ms,
        alone: view.cards.len() == 1,
        title: view.title.clone(),
        said: summary.filter(|_| told).cloned(),
        heard: heard.map(|said| typeset(said)).unwrap_or_default(),
        compared: view.cards.len() == 1
            && summary.is_some()
            && matches!(view.provenance, Provenance::Local),
    }
}

/// What stands above the pieces. Nothing is said twice, so it depends on what they say
/// themselves.
pub struct Top {
    pub heading: Option<String>,
    pub rest: Option<String>,
    /// How many things there are, if the sentence says only one thing.
    pub count: Option<String>,
}

impl Top {
    pub fn of(view: &ViewSpec, offset_min: i32) -> Self {
        let mut top = Self {
            heading: None,
            rest: None,
            count: None,
        };
        let number = view.cards.first().filter(|_| only(view, &TOLD));
        let number = number.map(|card| Asked::of(card, &around(view), offset_min));
        if view.evidence.is_some() {
            // The title is the sentence that answers, and the rest qualifies it.
            top.heading = Some(typeset(&view.title));
            top.rest = view.summary.as_deref().map(typeset);
        } else if let Some([asked]) = number.as_deref() {
            let (heading, rest) = numbers::sentence(asked);
            (top.heading, top.rest) = (Some(heading), rest);
        } else if only(view, &WHOLE) {
            let item = view.cards.iter().find_map(|card| card.items.first());
            top.heading = Some(typeset(item.map_or(&view.title, |item| &item.title)));
            top.rest = added(view).as_deref().map(typeset);
        } else if let Some(said) = view.summary.as_deref() {
            let (heading, rest) = first(said);
            top.heading = Some(typeset(heading));
            top.count = rest.is_none().then(|| counted(view)).flatten();
            let rest = rest.filter(|rest| !pictures::are_names(view, rest));
            top.rest = rest.map(typeset);
        } else {
            top.heading = Some(typeset(&view.title));
            top.count = counted(view);
        }
        top
    }
}

/// How many things of each kind there are.
fn kinds(view: &ViewSpec) -> Vec<(ItemKind, usize)> {
    let mut seen = HashSet::new();
    let mut kinds: Vec<(ItemKind, usize)> = Vec::new();
    for item in view.cards.iter().flat_map(|card| &card.items) {
        if !seen.insert(&item.id) {
            continue;
        }
        match kinds.iter_mut().find(|(kind, _)| *kind == item.kind()) {
            Some((_, count)) => *count += 1,
            None => kinds.push((item.kind(), 1)),
        }
    }
    kinds
}

/// What somebody has in front of them who says something about it: "these three messages".
pub fn these(view: &ViewSpec) -> String {
    let kinds = kinds(view);
    let kind = match kinds.as_slice() {
        [] => return "this".into(),
        [(kind, _)] => Some(*kind),
        _ => None,
    };
    let some = kinds.iter().map(|(_, count)| count).sum();
    let what = rows::noun(kind, some);
    // Nobody is given the pictures themselves, only what is known about them.
    let about = if kind == Some(ItemKind::Media) {
        "about "
    } else {
        ""
    };
    match some {
        1 => format!("{about}this {what}"),
        _ => format!("{about}these {} {what}", count(some as i64)),
    }
}

/// "Three messages, two tasks". An answer in words has nothing to count.
fn counted(view: &ViewSpec) -> Option<String> {
    let words = |kind: Option<ItemKind>, items: usize| {
        format!("{} {}", count(items as i64), rows::noun(kind, items))
    };
    let kinds = kinds(view);
    let said = match kinds.as_slice() {
        [] => return None,
        [(kind, items)] => words(Some(*kind), *items),
        [(kind, items), (other, more)] => {
            format!(
                "{}, {}",
                words(Some(*kind), *items),
                words(Some(*other), *more)
            )
        }
        _ => words(None, kinds.iter().map(|(_, count)| count).sum()),
    };
    Some(capital(&said))
}

/// What is known about one thing, beside its name. The first can be who it is from.
pub fn facts(item: &Item, clock: Clock) -> Vec<(bool, String)> {
    let plain = |text: String| (false, text);
    let day = |ms: i64| format!("{}, {}", clock.day(ms), clock.exact(ms));
    let mut facts = Vec::new();
    match &item.body {
        ItemBody::Email(mail) => {
            facts.push((true, mail.from.name.clone()));
            facts.extend(mail.from.address.clone().map(plain));
            facts.push(plain(day(mail.sent_ms)));
        }
        ItemBody::Todo(task) => {
            facts.extend(task.project.as_deref().map(typeset).map(plain));
            facts.push(plain(match task.due_ms {
                _ if task.done => "Done".into(),
                Some(due) => clock.due(due).0,
                None => "No date".into(),
            }));
        }
        ItemBody::Media(media) => {
            facts.extend(media.album.as_deref().map(typeset).map(plain));
            facts.extend(media.place.as_deref().map(typeset).map(plain));
            facts.push(plain(clock.day(item.created_ms)));
        }
        ItemBody::File(file) => {
            facts.push(plain(file.format.clone()));
            facts.push(plain(rows::size(file.size_bytes)));
            facts.push(plain(format!(
                "Edited {}",
                lower(&clock.day(item.updated_ms))
            )));
        }
        ItemBody::Event(event) => {
            facts.push(plain(format!(
                "{} to {}",
                day(event.start_ms),
                clock.exact(event.end_ms)
            )));
            facts.extend(event.place.as_deref().map(typeset).map(plain));
        }
        ItemBody::Note(_) => {
            facts.push(plain(format!(
                "Edited {}",
                lower(&clock.day(item.updated_ms))
            )));
            facts.extend(item.tags.iter().map(|tag| plain(typeset(tag))));
        }
        ItemBody::Metric(_) => {}
    }
    facts
}

/// "Today" and "Yesterday" in the middle of a line. The names of days stay as they are.
pub fn lower(day: &str) -> String {
    match day {
        "Today" | "Yesterday" | "Tomorrow" => day.to_lowercase(),
        day => day.into(),
    }
}

/// Who answered and how long it took. What this computer put together says so only where
/// somebody else adds words to it.
pub fn maker(view: &ViewSpec) -> Option<String> {
    if let Some(took) = view.evidence.as_deref().and_then(proof::took) {
        let took = took
            .map(|ms| format!(" in {}", span(ms)))
            .unwrap_or_default();
        return Some(match &view.provenance {
            Provenance::Local => format!("A practice run answered{took}, without a model"),
            Provenance::Model { provider, model } if model.is_empty() => {
                format!("{} answered{took}", name(*provider))
            }
            Provenance::Model { provider, model } => {
                format!("{} ({model}) answered{took}", name(*provider))
            }
        });
    }
    match &view.provenance {
        Provenance::Local => {
            let shared = view.words.is_some();
            shared.then(|| "Found on this computer".to_owned())
        }
        Provenance::Model { provider, model } if model.is_empty() => {
            Some(format!("Composed by {}", name(*provider)))
        }
        Provenance::Model { provider, model } => {
            Some(format!("Composed by {} ({model})", name(*provider)))
        }
    }
}

/// What it was read from, and when, once that is a while ago.
pub fn read(view: &ViewSpec, clock: Clock) -> Option<String> {
    let from = view.evidence.as_deref();
    if let Some(origin) = from.and_then(|from| proof::origin(from, clock)) {
        return Some(origin);
    }
    let at = view.created_ms;
    if clock.now_ms - at < FRESH_MS {
        return None;
    }
    let did = if view.cards.iter().all(|card| card.items.is_empty()) {
        "Answered"
    } else {
        "Read"
    };
    Some(if clock.days_away(at) == 0 {
        format!("{did} at {}", clock.exact(at))
    } else {
        format!("{did} {} at {}", lower(&clock.day(at)), clock.exact(at))
    })
}

/// Invented data says so wherever it is shown.
pub fn invented(view: &ViewSpec) -> Option<String> {
    let items: Vec<_> = view.cards.iter().flat_map(|card| &card.items).collect();
    let invented = items.iter().filter(|item| item.sample).count();
    let kind = items.first().map(|item| item.kind());
    let same = items.iter().all(|item| Some(item.kind()) == kind);
    match invented {
        0 => None,
        some if some < items.len() => Some("Some of it is sample data".into()),
        _ if !same => Some("Sample data".into()),
        _ => Some(match kind? {
            ItemKind::Email => "Sample mail".into(),
            kind => format!("Sample {}", rows::noun(Some(kind), 2)),
        }),
    }
}

/// "12 seconds", "3 minutes", "1 hour 20 minutes".
pub fn span(ms: u64) -> String {
    let some = |count: u64, unit: &str| {
        let more = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{more}")
    };
    let seconds = ms.div_ceil(1000);
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        _ if seconds < 90 => some(seconds, "second"),
        (0, minutes) => some(minutes, "minute"),
        (hours, 0) => some(hours, "hour"),
        (hours, minutes) => format!("{} {}", some(hours, "hour"), some(minutes, "minute")),
    }
}

/// Short sentences stand large. A long one is set like text, so that it can be read.
pub fn size(heading: &str) -> &'static str {
    match heading.chars().count() {
        0..=64 => "title",
        65..=130 => "large",
        _ => "sentence",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_something_by_its_name_asks_nothing() {
        assert!(opens("Open Moth, lit", "Moth, lit"));
        assert!(opens("Open “Names we didn’t use”", "Names we didn't use"));
        assert!(opens("Open ““Moth” at night”", "“Moth” at night"));
        assert!(!opens("Open the budget", "Tokyo launch budget"));
        assert!(!opens("Moth, lit", "Moth, lit"));
    }
}
