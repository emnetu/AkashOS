//! The rules for what an answer rests on. Like the ones for cards, they run in the service
//! and again in the window.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashSet},
};

use akash_proto::{
    Deed, Evidence, Field, FieldName, MAX_FIELDS, MAX_LINES, MAX_NAME, MAX_PARTS, MAX_RECORDS,
    MAX_ROWS, MAX_SENTENCE, MAX_TEXT, MAX_VALUE, Record, RecordId, Value, ViewSpec,
};

use crate::{
    Fault,
    validate::{control, id},
};

/// One line that hides nothing. What stands in a file or a commit may look like markup or a
/// link. It's only ever shown as text.
fn line(text: &str, most: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= most && !text.chars().any(control)
}

/// Text that somebody else wrote. In a file a sentence can go on in the next line.
fn quoted(field: &Field) -> Option<Cow<'_, str>> {
    match field {
        Field::Known(Value::Said { text, .. } | Value::Code(text)) => Some(text.into()),
        Field::Known(Value::Lines { lines, .. }) => Some(lines.join(" ").into()),
        _ => None,
    }
}

/// How many words in a row make a sentence that somebody could take for AkashOS's own.
const RUN: usize = 5;

/// Everything a view says in AkashOS's own name, by runs of two to five words.
struct Labels(HashSet<String>);

impl Labels {
    fn of(view: &ViewSpec, evidence: &Evidence) -> Self {
        // In somebody else's answer the title is the question, and the names are those of
        // files. They may use the words of both.
        if evidence.reply.is_empty() {
            Self::new(labels(view, evidence))
        } else {
            Self::new(sentences(view, evidence).skip(1).chain(&view.summary))
        }
    }

    fn new<T: AsRef<str>>(labels: impl IntoIterator<Item = T>) -> Self {
        let mut runs = HashSet::new();
        for label in labels {
            let words = words(label.as_ref());
            for size in 2..=RUN {
                runs.extend(words.windows(size).map(|run| run.join(" ")));
            }
        }
        Self(runs)
    }

    /// Whether they repeat five words of this quotation in a row, or all of a shorter one.
    /// A single word says too little to be mistaken.
    fn repeat(&self, quotation: &str) -> bool {
        let words = words(quotation);
        let size = words.len().min(RUN);
        size > 1 && (words.windows(size)).any(|run| self.0.contains(&run.join(" ")))
    }
}

fn words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

/// The title, then the other sentences around the answer.
fn sentences<'a>(view: &'a ViewSpec, evidence: &'a Evidence) -> impl Iterator<Item = &'a String> {
    let parts = evidence.parts.iter().filter_map(|part| part.says.as_ref());
    ([&view.title].into_iter())
        .chain(&view.followups)
        .chain(parts)
}

/// Whatever a view says in AkashOS's own name.
fn labels<'a>(view: &'a ViewSpec, evidence: &'a Evidence) -> impl Iterator<Item = &'a String> {
    let from = evidence.from.iter().map(|from| &from.says);
    let names = evidence.records.iter().map(|record| &record.name);
    let labels = sentences(view, evidence).chain(&view.summary);
    labels.chain(from).chain(names)
}

/// Whether the title is what the person asked, as far as it fits.
fn asks(view: &ViewSpec) -> bool {
    let start = view.title.strip_suffix('…');
    view.title == view.request || start.is_some_and(|start| view.request.starts_with(start))
}

/// Takes out what AkashOS says around somebody else's answer when they use the same words.
fn give_way(view: &mut ViewSpec, evidence: &mut Evidence) {
    let fields = evidence
        .records
        .iter()
        .flat_map(|record| record.fields.values());
    let said: Vec<Cow<str>> = fields.filter_map(quoted).collect();
    let stays = |own: &String| {
        let own = Labels::new([own]);
        !said.iter().any(|said| own.repeat(said))
    };
    view.summary = view.summary.take().filter(stays);
    view.followups.retain(stays);
    for part in &mut evidence.parts {
        part.says = part.says.take().filter(stays);
    }
}

/// Takes out every quotation that also stands in a title or a label. Then nobody can read
/// words of a file or of an agent as AkashOS's own, and the answer still arrives. If the
/// quotations are the answer, the labels go instead.
pub fn set_quotations_apart(view: &mut ViewSpec) {
    let Some(mut evidence) = view.evidence.take() else {
        return;
    };
    if !evidence.reply.is_empty() {
        give_way(view, &mut evidence);
        view.evidence = Some(evidence);
        return;
    }
    let labels = Labels::of(view, &evidence);
    let fields = evidence.records.iter_mut();
    for field in fields.flat_map(|record| record.fields.values_mut()) {
        if quoted(field).is_some_and(|text| labels.repeat(&text)) {
            let why = "Left out, because the same words stand in the answer.".into();
            *field = Field::Missing { why };
        }
    }
    view.evidence = Some(evidence);
}

/// A record leads to something that can be looked at. It never changes anything.
fn only_shows(deed: &Deed) -> bool {
    matches!(
        deed,
        Deed::Go { .. }
            | Deed::OpenFile { .. }
            | Deed::Compare { .. }
            | Deed::Find { .. }
            | Deed::ReviewRun { .. }
            | Deed::ShowMade { .. }
            | Deed::ShowMachine { .. }
            | Deed::ShowTerminal { .. }
            | Deed::ShowItem { .. }
            | Deed::ShowPulls { .. }
    )
}

fn sound(field: &Field) -> bool {
    match field {
        Field::Missing { why } => line(why, MAX_SENTENCE),
        Field::Known(value) => match value {
            Value::Words(text) | Value::Code(text) | Value::Path(text) => line(text, MAX_VALUE),
            Value::Lines { from, lines } => {
                let whole = |line: &String| {
                    let hides = |c: char| c != '\t' && control(c);
                    line.chars().count() <= MAX_VALUE && !line.chars().any(hides)
                };
                *from > 0
                    && lines.len() <= MAX_LINES
                    && lines.iter().all(whole)
                    && lines.iter().any(|line| !line.trim().is_empty())
            }
            Value::Said { text, by } => {
                line(text, MAX_VALUE) && by.as_ref().is_none_or(|by| line(by, MAX_NAME))
            }
            Value::Number { value, between, .. } => {
                value.is_finite()
                    && between.is_none_or(|[low, high]| {
                        low.is_finite() && high.is_finite() && low <= *value && *value <= high
                    })
            }
            Value::Person(person) => line(&person.name, MAX_NAME),
            Value::Bytes { .. } | Value::Time { .. } | Value::Span { .. } | Value::State(_) => true,
        },
    }
}

fn size(record: &Record) -> usize {
    let text = |field: &Field| match field {
        Field::Missing { why } => why.len(),
        Field::Known(Value::Words(text) | Value::Code(text) | Value::Path(text)) => text.len(),
        Field::Known(Value::Said { text, .. }) => text.len(),
        Field::Known(Value::Lines { lines, .. }) => lines.iter().map(String::len).sum(),
        Field::Known(_) => 0,
    };
    record.name.len() + record.fields.values().map(text).sum::<usize>()
}

/// What is wrong with the evidence of a view.
pub(crate) fn faults(view: &ViewSpec, evidence: &Evidence) -> Vec<Fault> {
    let mut found = vec![];
    let mut fault = |at: String, problem: &str| {
        let problem = problem.into();
        found.push(Fault { at, problem });
    };
    let records = &evidence.records;
    if records.len() > MAX_RECORDS || records.iter().map(size).sum::<usize>() > MAX_TEXT {
        fault("evidence.records".into(), "More than an answer can hold.");
        return found;
    }
    for text in labels(view, evidence).filter(|text| !line(text, MAX_NAME)) {
        fault(format!("{text:?}"), "Expected plain text in one line.");
    }
    let long = |text: &&String| text.chars().count() > MAX_SENTENCE;
    for text in sentences(view, evidence).filter(long) {
        fault(format!("{text:?}"), "Too long for a sentence.");
    }
    let by_id: BTreeMap<_, _> = records.iter().map(|record| (&record.id, record)).collect();
    if by_id.len() < records.len() {
        fault("evidence.records".into(), "Repeated record id.");
    }
    let labels = Labels::of(view, evidence);
    for record in records {
        let at = format!("evidence.records.{}", record.id.0);
        if !id(&record.id.0) {
            fault(at.clone(), "Invalid id.");
        }
        if let Some((name, _)) = record.fields.iter().find(|(_, field)| !sound(field)) {
            fault(format!("{at}.{name:?}"), "Invalid value.");
        }
        if record.of.as_ref().is_some_and(|of| !by_id.contains_key(of)) {
            fault(format!("{at}.of"), "Unknown record.");
        }
        if record.opens.as_ref().is_some_and(|deed| !only_shows(deed)) {
            fault(format!("{at}.opens"), "It may only show something.");
        }
        let mut quotations = record.fields.values().filter_map(quoted);
        if quotations.any(|text| labels.repeat(&text)) {
            fault(at, "Somebody else's words stand in a title or a label.");
        }
    }
    if evidence.parts.len() > MAX_PARTS {
        fault("evidence.parts".into(), "At most three parts.");
    }
    for (i, part) in evidence.parts.iter().enumerate() {
        let at = format!("evidence.parts[{i}]");
        if part.rows.len() > MAX_ROWS || part.fields.len() > MAX_FIELDS {
            fault(at.clone(), "Too many rows or columns.");
        }
        let mut rows = BTreeSet::new();
        let mut each = part.rows.iter();
        if !each.all(|row| by_id.contains_key(row) && rows.insert(row)) {
            fault(format!("{at}.rows"), "Unknown or repeated record.");
        }
    }
    if !evidence.reply.is_empty() {
        let mut said = BTreeSet::new();
        let mut each = evidence.reply.iter();
        let speaks = |id: &RecordId| {
            let says = by_id
                .get(id)
                .and_then(|record| record.known(FieldName::Says));
            matches!(says, Some(Value::Said { .. }))
        };
        if evidence.reply.len() > MAX_ROWS || !each.all(|id| speaks(id) && said.insert(id)) {
            fault(
                "evidence.reply".into(),
                "Expected somebody's words, each once.",
            );
        }
        if !asks(view) || !evidence.mentions.is_empty() {
            fault("title".into(), "Expected the question, without links.");
        }
    }
    for mention in &evidence.mentions {
        let stands = !mention.words.is_empty() && view.title.contains(&mention.words);
        if !stands || !by_id.contains_key(&mention.record) {
            fault(format!("{:?}", mention.words), "No such words or record.");
        }
    }
    if evidence.from.is_empty() && !records.is_empty() {
        fault("evidence.from".into(), "Records say where they were read.");
    }
    found
}
