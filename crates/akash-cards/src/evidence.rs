//! The rules for what an answer rests on. Like the ones for cards, they run in the service
//! and again in the window.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use akash_proto::{
    Deed, Evidence, Field, MAX_FIELDS, MAX_NAME, MAX_PARTS, MAX_RECORDS, MAX_ROWS, MAX_SENTENCE,
    MAX_TEXT, MAX_VALUE, Record, Value, ViewSpec,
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

/// Text that somebody else wrote.
fn quoted(field: &Field) -> Option<&str> {
    match field {
        Field::Known(Value::Said { text, .. } | Value::Code(text)) => Some(text),
        _ => None,
    }
}

/// How many words in a row make a sentence that somebody could take for AkashOS's own.
const RUN: usize = 5;

/// Everything a view says in AkashOS's own name, by runs of two to five words.
struct Labels(HashSet<String>);

impl Labels {
    fn of(view: &ViewSpec, evidence: &Evidence) -> Self {
        let mut runs = HashSet::new();
        for label in labels(view, evidence) {
            let words = words(label);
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

/// Whatever a view says in AkashOS's own name.
fn labels<'a>(view: &'a ViewSpec, evidence: &'a Evidence) -> impl Iterator<Item = &'a str> {
    let around = [&view.title].into_iter().chain(&view.summary);
    let around = around.chain(&view.followups);
    let parts = evidence.parts.iter().filter_map(|part| part.says.as_ref());
    let from = evidence.from.iter().map(|from| &from.says);
    let names = evidence.records.iter().map(|record| &record.name);
    let labels = around.chain(parts).chain(from).chain(names);
    labels.map(String::as_str)
}

/// Takes out every quotation that also stands in a title or a label. Then nobody can read
/// words of a file or of an agent as AkashOS's own, and the answer still arrives.
pub fn set_quotations_apart(view: &mut ViewSpec) {
    let Some(mut evidence) = view.evidence.take() else {
        return;
    };
    let labels = Labels::of(view, &evidence);
    let fields = evidence.records.iter_mut();
    for field in fields.flat_map(|record| record.fields.values_mut()) {
        if quoted(field).is_some_and(|text| labels.repeat(text)) {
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
            | Deed::ShowMachine { .. }
            | Deed::ShowTerminal { .. }
            | Deed::ShowItem { .. }
    )
}

fn sound(field: &Field) -> bool {
    match field {
        Field::Missing { why } => line(why, MAX_SENTENCE),
        Field::Known(value) => match value {
            Value::Words(text) | Value::Code(text) | Value::Path(text) => line(text, MAX_VALUE),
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
            Value::Bytes { .. } | Value::Time { .. } | Value::State(_) => true,
        },
    }
}

fn size(record: &Record) -> usize {
    let text = |field: &Field| match field {
        Field::Missing { why } => why.len(),
        Field::Known(Value::Words(text) | Value::Code(text) | Value::Path(text)) => text.len(),
        Field::Known(Value::Said { text, .. }) => text.len(),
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
    let sentences = [&view.title].into_iter().chain(&view.followups);
    let sentences = sentences.chain(evidence.parts.iter().filter_map(|part| part.says.as_ref()));
    for text in sentences.filter(|text| text.chars().count() > MAX_SENTENCE) {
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
        if quotations.any(|text| labels.repeat(text)) {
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
