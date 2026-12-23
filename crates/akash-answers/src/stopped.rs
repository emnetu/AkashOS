//! "Where did I stop yesterday?" One sentence is the whole answer, and it leads there.

use akash_cards::in_one_line;
use akash_proto::{
    Deed, DiffLine, DiffLineKind, Evidence, FieldName, Mention, PlaceId, ProjectId, Record,
    RecordKind, Source, Value,
};

use crate::{Answer, Clock};

/// How much of a path or a message a sentence has room for.
const ROOM: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    Yesterday,
    Today,
    /// No day was named, so it is the last time at all.
    Last,
}

/// A project whose folder is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// Only until the service starts again.
    pub id: ProjectId,
    pub place: PlaceId,
    pub name: String,
}

/// Something that got done at a certain time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    pub at_ms: i64,
    pub project: Project,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// The person saved this file in the window.
    Saved { path: String },
    /// Somebody did. `author` when more than one person works on the project.
    Committed {
        message: String,
        author: Option<String>,
    },
}

/// A line of a file as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub line: u32,
    pub code: String,
}

/// The trace to tell about, and whether it is of the day that was asked for. What the person
/// saved comes before any commit, because it is certainly theirs.
pub fn pick(traces: &[Trace], day: Day, clock: Clock) -> Option<(&Trace, bool)> {
    let asked = match day {
        Day::Yesterday => clock.yesterday(),
        Day::Today => clock.today(),
        Day::Last => i64::MIN..clock.now_ms + 1,
    };
    let of_the_day = traces.iter().filter(|trace| asked.contains(&trace.at_ms));
    let is_saved = |trace: &&Trace| matches!(trace.what, What::Saved { .. });
    let newest = of_the_day.max_by_key(|trace| (is_saved(trace), trace.at_ms));
    if let Some(newest) = newest {
        return Some((newest, true));
    }
    let earlier = traces.iter().filter(|trace| trace.at_ms < asked.start);
    let nearest = earlier.max_by_key(|trace| trace.at_ms);
    let nearest = nearest.or_else(|| traces.iter().max_by_key(|trace| trace.at_ms));
    nearest.map(|trace| (trace, false))
}

/// Where a save changed something last, in the file as it is `now`. `None` when that line is
/// gone, or was never known.
pub fn spot(before: &str, after: &str, now: &str) -> Option<Spot> {
    let hunks = akash_diff::diff_file(before, after).ok()?;
    let lines = &hunks.last()?.lines;
    let has_words = |line: &&DiffLine| line.text.contains(char::is_alphanumeric);
    let mut added = lines
        .iter()
        .rev()
        .filter(|line| line.kind == DiffLineKind::Addition);
    let line = match added.clone().find(has_words).or_else(|| added.next()) {
        Some(line) => line,
        // Something was only taken out, so it is where the rest closed up.
        None => {
            let gone = |line: &DiffLine| line.kind == DiffLineKind::Removal;
            let last = lines.iter().rposition(gone)?;
            lines.get(last + 1).or_else(|| lines.first())?
        }
    };
    let (at, code) = (line.new_line?, line.text.as_str());
    let line = if after == now {
        at
    } else if has_words(&line) {
        let same = now.lines().zip(1..).filter(|(text, _)| *text == code);
        same.map(|(_, line)| line)
            .min_by_key(|line: &u32| line.abs_diff(at))?
    } else {
        return None;
    };
    let code = in_one_line(code, 300);
    Some(Spot { line, code })
}

/// The end of a long path says more than its beginning.
fn short(path: &str) -> String {
    let path = in_one_line(path, 1000);
    let cuts = path.match_indices('/').map(|(at, _)| &path[at..]);
    let fits = |end: &&str| end.len() + 3 <= ROOM;
    match path.len() <= ROOM {
        true => path,
        false => match cuts.clone().find(fits) {
            Some(end) => format!("…{end}"),
            None => in_one_line(path.rsplit('/').next().unwrap_or(&path), ROOM),
        },
    }
}

/// `spot` belongs to `picked`. `open` is how many projects could be looked at.
pub fn stopped(
    day: Day,
    picked: Option<(&Trace, bool)>,
    spot: Option<Spot>,
    open: usize,
    clock: Clock,
) -> Answer {
    let source = |says: &str| Source {
        says: says.into(),
        read_ms: clock.now_ms,
    };
    let Some((trace, is_of_the_day)) = picked else {
        let (says, from) = match open {
            0 => ("I can't know that. No project is open.", "no project"),
            1 => ("I can't know that. No edit was recorded yet.", "1 project"),
            _ => (
                "I can't know that. No edit was recorded yet.",
                "your projects",
            ),
        };
        return Answer {
            says: says.into(),
            evidence: Evidence {
                from: vec![source(from)],
                ..Evidence::default()
            },
        };
    };
    let name = in_one_line(&trace.project.name, ROOM);
    let place = trace.project.place.clone();
    let project =
        Record::new(place.0.clone(), RecordKind::Project, name.clone()).opens(Deed::Go { place });
    let asked = match day {
        Day::Last => clock.when(trace.at_ms),
        Day::Yesterday if clock.days_away(trace.at_ms) == 0 => {
            format!("at {} last night", clock.time(trace.at_ms))
        }
        _ => format!("at {}", clock.time(trace.at_ms)),
    };
    let missed = match day {
        Day::Today => "I know of no edit today.",
        _ => "I know of no edit yesterday.",
    };
    let when = clock.when(trace.at_ms);
    let (says, words, record, from) = match &trace.what {
        What::Saved { path } => {
            let file = short(path);
            let (at, words) = match &spot {
                Some(spot) => ("on", format!("line {} of {file}", spot.line)),
                None => ("in", file.clone()),
            };
            let says = match is_of_the_day {
                true => format!("In {name}, {at} {words}, {asked}."),
                false => format!("{missed} The last one was {when}, {at} {words} in {name}."),
            };
            let mut record = Record::new("edit", RecordKind::Edit, file)
                .with(FieldName::Path, Value::Code(in_one_line(path, 1000)))
                .opens(Deed::OpenFile {
                    project: trace.project.id.clone(),
                    path: path.clone(),
                    line: spot.as_ref().map(|spot| spot.line),
                });
            record = match spot {
                Some(Spot { line, code }) if !code.is_empty() => record
                    .with(FieldName::Line, Value::count(line as usize))
                    .with(FieldName::Code, Value::Code(code)),
                Some(Spot { line, .. }) => {
                    record.with(FieldName::Line, Value::count(line as usize))
                }
                None => record.without(FieldName::Line, "The file has changed since."),
            };
            (says, words, record, "your last edit")
        }
        What::Committed { message, author } => {
            let message = in_one_line(message.lines().next().unwrap_or_default(), ROOM);
            let by = author.as_ref().map(|author| in_one_line(author, ROOM));
            let by = by.map_or_else(String::new, |author| format!(" by {author}"));
            let says = match is_of_the_day {
                true => format!("In {name}, with “{message}”, committed{by} {asked}."),
                false => {
                    format!("{missed} The last commit was {when}{by}, “{message}” in {name}.")
                }
            };
            let record = Record::new("commit", RecordKind::Commit, message);
            (says, name, record, "the last commit")
        }
    };
    let record = record
        .with(FieldName::When, Value::at(trace.at_ms))
        .of(&project.id);
    let leads_to = match record.opens {
        Some(_) => &record.id,
        None => &project.id,
    };
    Answer {
        says,
        evidence: Evidence {
            mentions: vec![Mention {
                words,
                record: leads_to.clone(),
            }],
            records: vec![project, record],
            from: vec![source(from)],
            ..Evidence::default()
        },
    }
}
