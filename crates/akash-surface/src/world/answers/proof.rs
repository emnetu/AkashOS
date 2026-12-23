//! An answer that rests on records: its sentence, the parts that prove it, and where all of
//! it is from.

mod lines;
mod quotes;
mod table;

use akash_proto::{Evidence, FieldName, Part, RecordId, Shows, Value};
use leptos::prelude::*;

use super::{
    Drill, Way,
    parts::Head,
    said::{lower, size},
};
use crate::canvas::cards::format::{Clock, typeset};

/// The sentence that answers. Words in it that stand for something known lead there. If
/// somebody else gave the answer, it's their sentence, and it stands in quotation marks.
pub fn sentence(title: &str, evidence: &Evidence) -> AnyView {
    if let Some(said) = quoted(evidence) {
        let size = size(said);
        return view! {
            <h1 data-size=size>
                <q dir="auto">{quotes::words(said)}</q>
            </h1>
        }
        .into_any();
    }
    let title = typeset(title);
    let size = size(&title);
    let words = pieces(&title, evidence).into_iter().map(|(text, way)| {
        let Some(way) = way else {
            return text.into_any();
        };
        view! { <Drill way>{text}</Drill> }.into_any()
    });
    view! { <h1 data-size=size>{words.collect_view()}</h1> }.into_any()
}

/// The heading of an answer that somebody else gave.
pub fn quoted(evidence: &Evidence) -> Option<&str> {
    quotes::answer(evidence).0
}

/// How long somebody else took for the answer, if it's theirs and that is known.
pub fn took(evidence: &Evidence) -> Option<Option<u64>> {
    let first = evidence.reply.first()?;
    let record = evidence.records.iter().find(|record| record.id == *first)?;
    Some(match record.known(FieldName::Took) {
        Some(Value::Span { ms }) => Some(*ms),
        _ => None,
    })
}

/// The rest of what they answered.
pub fn more(evidence: &Evidence) -> impl IntoView + use<> {
    quotes::more(evidence)
}

fn pieces(title: &str, evidence: &Evidence) -> Vec<(String, Option<Way>)> {
    let link = |words: &str, id: &RecordId| {
        let words = typeset(words);
        let from = title.find(&words)?;
        let record = evidence.records.iter().find(|record| record.id == *id)?;
        let way = Way::there(record.opens.as_ref()?)?;
        Some((from, from + words.len(), way))
    };
    let mentions = evidence.mentions.iter();
    let mut links: Vec<_> = mentions
        .filter_map(|mention| link(&mention.words, &mention.record))
        .collect();
    links.sort_by_key(|(from, ..)| *from);
    let mut pieces = Vec::new();
    let mut done = 0;
    for (from, to, way) in links {
        // Two that overlap can't both be a link.
        if from < done {
            continue;
        }
        pieces.push((title[done..from].to_owned(), None));
        pieces.push((title[from..to].to_owned(), Some(way)));
        done = to;
    }
    pieces.push((title[done..].to_owned(), None));
    pieces.retain(|(text, _)| !text.is_empty());
    pieces
}

/// The main part stands on a plane, what supports it below on the ground.
pub fn parts(evidence: &Evidence) -> impl IntoView + use<> {
    let parts = evidence.parts.iter().enumerate();
    let parts = parts.map(|(at, part)| piece(part, evidence, at == 0));
    let parts = parts.collect_view();
    (!evidence.parts.is_empty()).then(|| {
        view! {
            <div class="w-answer-pieces">
                <div class="w-answer-share">{parts}</div>
            </div>
        }
    })
}

fn piece(part: &Part, evidence: &Evidence, main: bool) -> impl IntoView + use<> {
    // The main part's sentence is the title, unless that is only the question.
    let says = part.says.as_deref();
    let head = Head {
        says: (says.filter(|_| !main || !evidence.reply.is_empty())).map(typeset),
        about: None,
    };
    let part = part.clone();
    let (shows, drawn) = match part.shows {
        Shows::Table => (
            "table",
            view! { <table::Rows head part evidence=evidence.clone() /> }.into_any(),
        ),
        Shows::Quotes => (
            "quotes",
            view! { <quotes::Quotes head part evidence=evidence.clone() /> }.into_any(),
        ),
    };
    view! {
        <div class="w-answer-piece" class:plane=main data-testid="part" data-shows=shows>
            {drawn}
        </div>
    }
}

/// "Read at 08:57 from 5 steps of 4 agents". What was read first is the oldest of it.
pub fn origin(evidence: &Evidence, clock: Clock) -> Option<String> {
    let read = evidence.from.iter().map(|source| source.read_ms).min()?;
    let mut said = String::from("Read");
    if clock.days_away(read) != 0 {
        said = format!("{said} {}", lower(&clock.day(read)));
    }
    said = format!("{said} at {} from ", clock.exact(read));
    let last = evidence.from.len() - 1;
    for (at, source) in evidence.from.iter().enumerate() {
        said += match at {
            0 => "",
            at if at == last => " and ",
            _ => ", ",
        };
        said += &typeset(&source.says);
    }
    Some(said)
}

/// Text needs less room than a table with many columns.
pub fn width(evidence: &Evidence) -> f64 {
    let fields = evidence.parts.iter().map(|part| part.fields.len()).max();
    match fields {
        Some(3..) => super::room::WIDE,
        _ => super::room::SENTENCE,
    }
}

/// How high everything below the heading will be, roughly.
pub fn height(evidence: &Evidence) -> f64 {
    let parts = evidence.parts.iter().map(|part| {
        let row = match part.shows {
            Shows::Table => 48.0,
            Shows::Quotes => 72.0,
        };
        90.0 + row * part.rows.len().min(12) as f64
    });
    let lines = |text: &str| 1 + text.chars().count() / 90;
    let more = quotes::answer(evidence).1;
    let more: usize = more.into_iter().map(lines).sum();
    parts.sum::<f64>() + 28.0 * more as f64
}

#[cfg(test)]
mod tests {
    use akash_proto::{Deed, Mention, Record, RecordKind, Source};

    use super::*;

    const HOUR: i64 = 3_600_000;

    fn answer() -> Evidence {
        let record = |id: &str| Record::new(id, RecordKind::Project, id).opens(Deed::ShowWorld);
        let mention = |words: &str, id: &str| Mention {
            words: words.into(),
            record: RecordId(id.into()),
        };
        Evidence {
            records: vec![
                record("line"),
                record("river"),
                Record::new("shut", RecordKind::Project, "lake"),
            ],
            mentions: vec![
                mention("line 12 of src/board.rs", "line"),
                mention("river", "river"),
                mention("lake", "shut"),
                mention("12 of", "river"),
            ],
            ..Evidence::default()
        }
    }

    #[test]
    fn words_lead_to_what_they_stand_for_and_nothing_gets_lost() {
        let title = "In river, on line 12 of src/board.rs, and not in lake.";
        let pieces = pieces(title, &answer());
        let whole: String = pieces.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(whole, title);
        let links = pieces.iter().filter(|(_, way)| way.is_some());
        let links: Vec<_> = links.map(|(text, _)| text.as_str()).collect();
        // Nothing opens the lake, and what overlaps isn't a link of its own.
        assert_eq!(links, ["river", "line 12 of src/board.rs"]);
    }

    #[test]
    fn where_it_is_from_names_everything_that_was_read_and_the_oldest_time() {
        let clock = Clock {
            now_ms: 20 * 24 * HOUR + 9 * HOUR,
            offset_min: 0,
        };
        let from = |hours: &[i64]| Evidence {
            from: hours
                .iter()
                .map(|hour| Source {
                    says: format!("{hour} commits"),
                    read_ms: clock.now_ms - hour * HOUR,
                })
                .collect(),
            ..Evidence::default()
        };
        let said = |hours: &[i64]| origin(&from(hours), clock);
        assert_eq!(said(&[]), None);
        assert_eq!(said(&[1]).unwrap(), "Read at 08:00 from 1 commits");
        assert_eq!(
            said(&[2, 3, 10]).unwrap(),
            "Read yesterday at 23:00 from 2 commits, 3 commits and 10 commits"
        );
    }
}
