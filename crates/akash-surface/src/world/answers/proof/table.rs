//! Records as a table: one row each, and a column for every field the part names.

use std::collections::HashMap;

use akash_figures::Written;
use akash_proto::{
    Evidence, Field, FieldName, Mark, Part, Record, RecordId, RecordKind, Unit, Value,
};
use leptos::prelude::*;

use crate::{
    canvas::cards::format::{Clock, typeset},
    world::answers::{
        Here, Way,
        parts::{Cell, Column, Head, Row, Table, Voice},
        rows::size,
        said::span,
    },
};

#[component]
pub fn Rows(head: Head, part: Part, evidence: Evidence) -> impl IntoView {
    let here = Here::expect();
    let mut by_id: HashMap<RecordId, Record> = evidence
        .records
        .into_iter()
        .map(|record| (record.id.clone(), record))
        .collect();
    let records = part.rows.iter().filter_map(|id| by_id.remove(id));
    let records: Vec<Record> = records.collect();
    let kind = records.first().map(|record| record.kind);
    let kind = kind.filter(|kind| records.iter().all(|record| record.kind == *kind));
    let fields = part.fields;
    let columns = columns(kind, &fields, &records);
    let rows = Signal::derive(move || {
        let clock = here.clock.get();
        records
            .iter()
            .map(|record| row(record, &fields, clock))
            .collect::<Vec<_>>()
    });
    view! { <Table head columns rows noun=noun(kind) /> }
}

fn columns(kind: Option<RecordKind>, fields: &[FieldName], records: &[Record]) -> Vec<Column> {
    let named = Column::words(match kind {
        Some(RecordKind::Project) => "Project",
        Some(RecordKind::Edit) => "File",
        Some(RecordKind::Commit) => "Commit",
        Some(RecordKind::Run) => "Agent",
        Some(RecordKind::Load) => "Running",
        Some(RecordKind::Reply | RecordKind::Finding | RecordKind::Unanswered) => "What",
        Some(RecordKind::Item) | None => "What",
    });
    let column = |field: &FieldName| {
        let label = label(*field, kind);
        let mut known = records.iter().filter_map(|record| record.known(*field));
        match known.next() {
            Some(Value::Number { .. } | Value::Bytes { .. } | Value::Span { .. }) => {
                Column::number(label)
            }
            Some(Value::Time { .. }) => Column::time(label),
            _ => Column::words(label),
        }
    };
    std::iter::once(named)
        .chain(fields.iter().map(column))
        .collect()
}

fn noun(kind: Option<RecordKind>) -> &'static str {
    match kind {
        Some(RecordKind::Project) => "projects",
        Some(RecordKind::Edit) => "files",
        Some(RecordKind::Commit) => "commits",
        Some(RecordKind::Run) => "agents",
        Some(RecordKind::Finding) => "findings",
        Some(RecordKind::Load | RecordKind::Reply | RecordKind::Unanswered) => "things",
        Some(RecordKind::Item) | None => "things",
    }
}

fn label(field: FieldName, kind: Option<RecordKind>) -> &'static str {
    match field {
        FieldName::Project => "Project",
        FieldName::Path => "File",
        FieldName::Line => "Line",
        FieldName::Code => "Code",
        // It has stood like this for so long.
        FieldName::When if kind == Some(RecordKind::Run) => "Since",
        FieldName::When => "When",
        FieldName::By => "By",
        // Only an agent has a task. A message has a subject.
        FieldName::Task if kind == Some(RecordKind::Run) => "Task",
        FieldName::Task => "About",
        FieldName::State | FieldName::Did => "Status",
        FieldName::Files => "Files",
        FieldName::Processor => "Processor",
        FieldName::Memory => "Memory",
        FieldName::Says => "Said",
        FieldName::Why => "Why",
        FieldName::Took => "Took",
    }
}

fn row(record: &Record, fields: &[FieldName], clock: Clock) -> Row {
    let waits = record.known(FieldName::State) == Some(&Value::State(Mark::You));
    let named = Cell::text(record.name.clone());
    let cell = |field: &FieldName| match record.fields.get(field) {
        Some(Field::Known(value)) => cell(value, clock).needs(waits && *field == FieldName::Did),
        Some(Field::Missing { why }) => Cell::missing(typeset(why)),
        None => Cell::missing("Not known"),
    };
    Row {
        id: record.id.0.clone(),
        way: record.opens.as_ref().and_then(Way::there),
        done: None,
        cells: std::iter::once(named)
            .chain(fields.iter().map(cell))
            .collect(),
    }
}

fn cell(value: &Value, clock: Clock) -> Cell {
    match value {
        Value::Words(words) => Cell::text(typeset(words)),
        Value::Said { text, by } => Cell::text(text.clone())
            .voice(Voice::Said)
            .small(by.clone()),
        Value::Code(code) => Cell::text(code.clone()).voice(Voice::Code),
        Value::Lines { lines, .. } => Cell::text(lines.join("\n")).voice(Voice::Code),
        Value::Path(path) => Cell::text(path.clone()),
        Value::Number {
            value,
            unit,
            between,
        } => Cell::sorted(number(*value, unit, *between), *value),
        Value::Bytes { used, of } => Cell::sorted(bytes(*used, *of), *used as f64),
        Value::Time { at_ms } => Cell::sorted(when(*at_ms, clock), *at_ms as f64),
        Value::Span { ms } => Cell::sorted(span(*ms), *ms as f64),
        Value::Person(person) => Cell::text(person.name.clone()).small(person.address.clone()),
        Value::State(mark) => Cell::text(match mark {
            Mark::Done => "Done",
            Mark::Now => "At work",
            Mark::Next => "Not begun",
            Mark::You => "Needs you",
            Mark::Failed => "Failed",
            Mark::Stopped => "Stopped",
            Mark::Unknown => "Not known",
        }),
    }
}

/// An estimate says where the value lies, and not only its middle.
fn number(value: f64, unit: &Unit, between: Option<[f64; 2]>) -> String {
    let written = |value| Written::full(value, unit).to_string();
    match between {
        Some([low, high]) => format!("{} to {}", written(low), written(high)),
        None => written(value),
    }
}

/// "7.2 of 16 GB". The unit stands once when both have the same.
fn bytes(used: u64, of: Option<u64>) -> String {
    let used = size(used);
    let Some(of) = of.map(size) else {
        return used;
    };
    match (used.split_once(' '), of.split_once(' ')) {
        (Some((digits, unit)), Some((_, same))) if unit == same => format!("{digits} of {of}"),
        _ => format!("{used} of {of}"),
    }
}

/// "08:32" today, "Yesterday, 23:41" before that.
fn when(at_ms: i64, clock: Clock) -> String {
    match clock.days_away(at_ms) {
        0 => clock.exact(at_ms),
        _ => format!("{}, {}", clock.day(at_ms), clock.exact(at_ms)),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::Deed;

    use super::*;

    const HOUR: i64 = 3_600_000;
    const CLOCK: Clock = Clock {
        now_ms: 20 * 24 * HOUR + 9 * HOUR,
        offset_min: 0,
    };

    #[test]
    fn a_value_says_what_it_is() {
        for (value, text) in [
            (
                Value::Bytes {
                    used: 7_200_000_000,
                    of: Some(16_000_000_000),
                },
                "7.2 of 16 GB",
            ),
            (
                Value::Bytes {
                    used: 640_000_000,
                    of: Some(16_000_000_000),
                },
                "640 MB of 16 GB",
            ),
            (Value::at(CLOCK.now_ms - HOUR), "08:00"),
            (Value::at(CLOCK.now_ms - 10 * HOUR), "Yesterday, 23:00"),
            (
                Value::Number {
                    value: 4.0,
                    unit: Unit::Count,
                    between: Some([3.0, 6.0]),
                },
                "3 to 6",
            ),
        ] {
            assert_eq!(cell(&value, CLOCK).text, text);
        }
    }

    #[test]
    fn only_what_waits_for_the_person_stands_out_and_what_is_missing_says_why() {
        let run = |state| {
            Record::new("run-1", RecordKind::Run, "Ada")
                .with(FieldName::State, Value::State(state))
                .with(FieldName::Did, Value::Words("3 files to review".into()))
                .without(FieldName::Project, "Its folder isn't open.")
                .opens(Deed::ShowWorld)
        };
        let fields = [FieldName::Did, FieldName::Project];
        let waiting = row(&run(Mark::You), &fields, CLOCK);
        let needs: Vec<_> = waiting.cells.iter().map(|cell| cell.needs).collect();
        assert_eq!(needs, [false, true, false]);
        assert!(waiting.cells[2].missing);
        assert_eq!(waiting.cells[2].text, "Its folder isn\u{2019}t open.");
        assert!(!row(&run(Mark::Done), &fields, CLOCK).cells[1].needs);
    }
}
