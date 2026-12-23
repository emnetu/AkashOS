//! The rules for what an answer rests on. Like the ones for cards, they run in the service
//! and again in the window.

use std::collections::{BTreeMap, BTreeSet};

use akash_proto::{Deed, Evidence, Field, FieldName, Part, Record, RecordId, Shows, Value};

use crate::{
    Fault,
    validate::{id, typed_text},
};

pub const MAX_SENTENCE: usize = 240;
pub const MAX_PARTS: usize = 3;
/// More than anyone looks through. Whatever is beyond is counted, not listed.
pub const MAX_RECORDS: usize = 4000;

const MAX_NAME: usize = 300;
const MAX_WORDS: usize = 1000;

/// Records to look up by their id, and by what they belong to.
pub struct Known<'a> {
    by_id: BTreeMap<&'a RecordId, &'a Record>,
    of: BTreeMap<&'a RecordId, Vec<&'a Record>>,
}

impl<'a> Known<'a> {
    pub fn new(records: &'a [Record]) -> Self {
        let mut of: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for record in records {
            if let Some(whole) = &record.of {
                of.entry(whole).or_default().push(record);
            }
        }
        Self {
            by_id: records.iter().map(|record| (&record.id, record)).collect(),
            of,
        }
    }

    pub fn get(&self, id: &RecordId) -> Option<&'a Record> {
        self.by_id.get(id).copied()
    }

    /// The records that belong to this one, in the order they were given.
    pub fn grains(&self, id: &RecordId) -> &[&'a Record] {
        self.of.get(id).map_or(&[], Vec::as_slice)
    }
}

/// The part as it can really be drawn. One that promises more than is known takes the next
/// simpler form and says what it would have been.
pub fn fitting(part: &Part, known: &Known<'_>) -> Part {
    let lies_in_time = |id: &RecordId| {
        let mut grains = known.grains(id).iter();
        grains.any(|grain| grain.time(FieldName::When).is_some())
    };
    let counted = |id: &RecordId| {
        let row = known.get(id);
        row.is_some_and(|row| row.number(FieldName::Count).is_some())
    };
    let fits = match part.shows {
        Shows::Table => true,
        Shows::Lanes => part.span.is_some() && part.rows.iter().any(lies_in_time),
        Shows::Connects => part.rows.iter().any(counted),
    };
    if fits {
        return part.clone();
    }
    Part {
        shows: Shows::Table,
        instead_of: Some(part.instead_of.unwrap_or(part.shows)),
        ..part.clone()
    }
}

/// A record leads somewhere. It never changes anything by itself.
fn only_opens(deed: &Deed) -> bool {
    matches!(
        deed,
        Deed::Go { .. }
            | Deed::OpenFile { .. }
            | Deed::Compare { .. }
            | Deed::Find { .. }
            | Deed::ReviewRun { .. }
            | Deed::ShowTerminal { .. }
            | Deed::ShowItem { .. }
    )
}

fn sound(field: &Field) -> bool {
    match field {
        Field::Missing { why } => typed_text(why, MAX_WORDS),
        Field::Known(value) => match value {
            Value::Words(text) | Value::Code(text) => typed_text(text, MAX_WORDS),
            Value::Said { text, by } => {
                typed_text(text, MAX_WORDS) && by.as_ref().is_none_or(|by| typed_text(by, MAX_NAME))
            }
            Value::Number { value, between, .. } => {
                value.is_finite()
                    && between.is_none_or(|[low, high]| {
                        low.is_finite() && high.is_finite() && low <= *value && *value <= high
                    })
            }
            Value::Person(person) => typed_text(&person.name, MAX_NAME),
            Value::Time { .. } | Value::State(_) => true,
        },
    }
}

/// What is wrong with the evidence for `title`.
pub(crate) fn faults(title: &str, evidence: &Evidence) -> Vec<Fault> {
    let mut found = vec![];
    let mut fault = |at: String, problem: &str| {
        found.push(Fault {
            at: format!("evidence.{at}"),
            problem: problem.into(),
        });
    };
    if evidence.records.len() > MAX_RECORDS {
        fault("records".into(), "Too many records.");
        return found;
    }
    let known = Known::new(&evidence.records);
    if known.by_id.len() < evidence.records.len() {
        fault("records".into(), "Repeated record id.");
    }
    for (i, record) in evidence.records.iter().enumerate() {
        if !id(&record.id.0) || !typed_text(&record.name, MAX_NAME) {
            fault(format!("records[{i}]"), "Invalid id or name.");
        }
        if let Some((name, _)) = record.fields.iter().find(|(_, field)| !sound(field)) {
            fault(format!("records[{i}].{name:?}"), "Invalid value.");
        }
        if record.of.as_ref().is_some_and(|of| known.get(of).is_none()) {
            fault(format!("records[{i}].of"), "Unknown record.");
        }
        if record.opens.as_ref().is_some_and(|deed| !only_opens(deed)) {
            fault(format!("records[{i}].opens"), "It may only lead somewhere.");
        }
    }
    if evidence.parts.len() > MAX_PARTS {
        fault("parts".into(), "At most three parts.");
    }
    for (i, part) in evidence.parts.iter().enumerate() {
        let mut rows = BTreeSet::new();
        if !part
            .rows
            .iter()
            .all(|row| known.get(row).is_some() && rows.insert(row))
        {
            fault(format!("parts[{i}].rows"), "Unknown or repeated record.");
        }
        if part.span.is_some_and(|[from, until]| from >= until) {
            fault(format!("parts[{i}].span"), "It ends before it begins.");
        }
        let mut words = part.says.iter().chain(&part.about);
        if !words.all(|text| typed_text(text, MAX_SENTENCE)) {
            fault(format!("parts[{i}]"), "Expected plain text in one line.");
        }
    }
    for (i, mention) in evidence.mentions.iter().enumerate() {
        let stands = !mention.words.is_empty() && title.contains(&mention.words);
        if !stands || known.get(&mention.record).is_none() {
            fault(
                format!("mentions[{i}]"),
                "Its words or its record are missing.",
            );
        }
    }
    if evidence.from.is_empty() {
        fault("from".into(), "An answer says what was read for it.");
    }
    if !evidence
        .from
        .iter()
        .all(|from| typed_text(&from.says, MAX_NAME))
    {
        fault("from".into(), "Expected plain text in one line.");
    }
    found
}
