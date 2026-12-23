//! Somebody else's words: an answer that an agent gave, and what it rests on. Whatever is in
//! them, they are only ever drawn as text.

use akash_proto::{Evidence, Field, FieldName, MAX_SENTENCE, Part, Record, RecordId, Value};
use leptos::prelude::*;

use crate::{
    canvas::cards::format::typeset,
    world::{
        answers::{
            Drill, Way,
            parts::{Head, Heading},
        },
        work::diff::{Source, paint},
    },
};

fn find<'a>(evidence: &'a Evidence, id: &RecordId) -> Option<&'a Record> {
    evidence.records.iter().find(|record| record.id == *id)
}

fn said(field: Option<&Field>) -> Option<&str> {
    match field? {
        Field::Known(Value::Said { text, .. }) => Some(text),
        _ => None,
    }
}

/// Their answer: the sentence that stands as the heading, if it's short enough for one, and
/// the paragraphs below it.
pub fn answer(evidence: &Evidence) -> (Option<&str>, Vec<&str>) {
    let records = evidence.reply.iter().filter_map(|id| find(evidence, id));
    let mut all: Vec<&str> = records
        .filter_map(|record| said(record.fields.get(&FieldName::Says)))
        .collect();
    let short = |text: &&str| text.chars().count() <= MAX_SENTENCE;
    let heading = all.first().copied().filter(short);
    if heading.is_some() {
        all.remove(0);
    }
    (heading, all)
}

/// Names between backticks are set as code. Backticks that don't come in pairs stay.
fn pieces(text: &str) -> Vec<(bool, &str)> {
    let pieces = text.split('`').enumerate();
    let pieces: Vec<_> = pieces.map(|(at, text)| (at % 2 == 1, text)).collect();
    let paired = pieces.len() % 2 == 1;
    if !paired || pieces.iter().any(|(code, text)| *code && text.is_empty()) {
        return vec![(false, text)];
    }
    pieces
}

pub fn words(text: &str) -> impl IntoView + use<> {
    let pieces = pieces(text).into_iter().map(|(code, text)| {
        let text = text.to_owned();
        if code {
            view! { <code dir="ltr">{text}</code> }.into_any()
        } else {
            text.into_any()
        }
    });
    pieces.collect_view()
}

/// What follows the heading, paragraph by paragraph.
pub fn more(evidence: &Evidence) -> Option<impl IntoView + use<>> {
    let (_, more) = answer(evidence);
    let paragraphs = more.iter().map(|text| {
        view! { <p dir="auto">{words(text)}</p> }
    });
    let paragraphs = paragraphs.collect_view();
    (!more.is_empty()).then(|| {
        view! { <blockquote class="w-answer-more" data-testid="more">{paragraphs}</blockquote> }
    })
}

/// One below the other, each with the line that shows it.
#[component]
pub fn Quotes(head: Head, part: Part, evidence: Evidence) -> impl IntoView {
    let records = part.rows.iter().filter_map(|id| find(&evidence, id));
    let rows = records.map(|record| {
        let field = |name| {
            let field = record.fields.get(&name);
            field.filter(|_| part.fields.contains(&name))
        };
        let quote = |name| {
            let words = said(field(name)).map(words);
            words.map(|words| view! { <q dir="auto">{words}</q> })
        };
        let place = field(FieldName::Path).map(|path| place(record, path));
        view! {
            <li data-testid="quote">
                {quote(FieldName::Says)}
                <div class="w-answer-place">{place} {quote(FieldName::Why)}</div>
            </li>
        }
    });
    let rows = rows.collect_view();
    view! {
        <section class="part">
            <Heading head />
            <ul class="w-answer-quotes">{rows}</ul>
        </section>
    }
}

/// The file and the line, which open there, and what the line says. Or why there is none.
fn place(record: &Record, path: &Field) -> AnyView {
    let path = match path {
        Field::Known(Value::Path(path)) => path,
        Field::Missing { why } => return view! { <small>{typeset(why)}</small> }.into_any(),
        Field::Known(_) => return ().into_any(),
    };
    let at = match record.number(FieldName::Line) {
        Some(line) => format!("{path}, line {line}"),
        None => path.clone(),
    };
    let at = view! { <bdi>{at}</bdi> };
    let at = match record.opens.as_ref().and_then(Way::there) {
        Some(way) => view! { <Drill way>{at}</Drill> }.into_any(),
        None => view! { <span>{at}</span> }.into_any(),
    };
    let code = match record.known(FieldName::Code) {
        Some(Value::Code(code)) => {
            let source = Source::new(path);
            Some(view! { <code dir="ltr" use:paint=source>{code.clone()}</code> })
        }
        _ => None,
    };
    view! { {at} {code} }.into_any()
}

#[cfg(test)]
mod tests {
    use akash_proto::RecordKind;

    use super::*;

    fn replied(paragraphs: &[&str]) -> Evidence {
        let record = |(at, text): (usize, &&str)| {
            let says = Value::Said {
                text: (*text).into(),
                by: None,
            };
            Record::new(format!("reply-{at}"), RecordKind::Reply, "Answer")
                .with(FieldName::Says, says)
        };
        let records: Vec<_> = paragraphs.iter().enumerate().map(record).collect();
        Evidence {
            reply: records.iter().map(|record| record.id.clone()).collect(),
            records,
            ..Evidence::default()
        }
    }

    #[test]
    fn the_first_sentence_is_the_heading_unless_it_is_a_whole_text() {
        let evidence = replied(&["It shows the next four.", "Then it waits."]);
        let (heading, more) = answer(&evidence);
        assert_eq!(heading, Some("It shows the next four."));
        assert_eq!(more, ["Then it waits."]);

        let long = "It shows the next four and ".repeat(20);
        let evidence = replied(&[&long, "Then it waits."]);
        let (heading, more) = answer(&evidence);
        assert_eq!(heading, None);
        assert_eq!(more, [&long, "Then it waits."]);
    }

    #[test]
    fn only_backticks_in_pairs_make_code_and_nothing_else_is_lost() {
        let text = "The function `next` in `board.rs` sorts them.";
        let found = pieces(text);
        let code = found.iter().filter(|(code, _)| *code);
        let code: Vec<_> = code.map(|(_, text)| *text).collect();
        assert_eq!(code, ["next", "board.rs"]);
        for text in [
            "It's 5` long.",
            "```rust\nnext()\n```",
            "Nothing.",
            "a `` b `c`",
        ] {
            assert_eq!(pieces(text), [(false, text)], "{text}");
        }
    }
}
