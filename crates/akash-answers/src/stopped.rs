//! "Where did I stop yesterday?" One sentence is the whole answer, and it leads there.

use std::{cmp::Reverse, ops::Range};

use akash_proto::{
    Deed, DiffLine, DiffLineKind, FieldName, Mention, Part, Person, PlaceId, ProjectId, Record,
    RecordKind, Shows, Value,
};

use crate::{Answer, Clock, Day, cut, name};

/// How much of a path a sentence has room for.
const ROOM: usize = 60;
/// Commits below the sentence, when no edit is known.
const COMMITS: usize = 5;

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
    /// Somebody did, not necessarily the person.
    Committed {
        id: String,
        message: String,
        author: Person,
    },
}

/// A line of a file as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub line: u32,
    pub code: String,
}

/// Where somebody looked for traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Looked<'a> {
    /// How many projects have their folder open.
    pub projects: usize,
    /// Those that could not be read, or not completely.
    pub missed: &'a [String],
}

impl Looked<'_> {
    fn missed(self) -> Option<String> {
        let (first, more) = self.missed.split_first()?;
        let first = akash_cards::in_one_line(&name(first, "a project"), ROOM);
        let rest = match more.len() {
            0 => String::new(),
            1 => " and one more project".into(),
            more => format!(" and {more} more projects"),
        };
        Some(format!("Not everything in {first}{rest} could be read"))
    }
}

/// Someone's last night began with the evening before. Without a day it is the last one on
/// which anything got done.
fn span(traces: &[Trace], day: Day, clock: Clock) -> Range<i64> {
    match day {
        Day::LastNight => clock.span(Day::Yesterday),
        Day::Last => {
            let known = traces.iter().map(|trace| trace.at_ms);
            let newest = known.filter(|at| *at <= clock.now_ms).max();
            newest.map_or(0..0, |newest| clock.around(newest))
        }
        day => clock.span(day),
    }
}

/// The trace to tell about, and whether it is of the day that was asked for. What the person
/// saved comes before any commit, because it is certainly theirs.
pub fn pick(traces: &[Trace], day: Day, clock: Clock) -> Option<(&Trace, bool)> {
    let asked = span(traces, day, clock);
    let known = traces.iter().filter(|trace| trace.at_ms <= clock.now_ms);
    let of_the_day = known.clone().filter(|trace| asked.contains(&trace.at_ms));
    let is_saved = |trace: &&Trace| matches!(trace.what, What::Saved { .. });
    let newest = of_the_day.max_by_key(|trace| (is_saved(trace), trace.at_ms));
    if let Some(newest) = newest {
        return Some((newest, true));
    }
    let earlier = known.clone().filter(|trace| trace.at_ms < asked.start);
    let nearest = earlier.max_by_key(|trace| trace.at_ms);
    let nearest = nearest.or_else(|| known.max_by_key(|trace| trace.at_ms));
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
    let code = cut(code);
    Some(Spot { line, code })
}

/// The end of a long path says more than its beginning.
pub(crate) fn short(path: &str) -> String {
    let path = akash_cards::in_one_line(path, usize::MAX);
    if path.is_empty() {
        return "a file".into();
    }
    if path.len() <= ROOM {
        return path;
    }
    let mut ends = path.match_indices('/').map(|(at, _)| &path[at..]);
    match ends.find(|end| end.len() + 3 <= ROOM) {
        Some(end) => format!("…{end}"),
        None => akash_cards::in_one_line(path.rsplit('/').next().unwrap_or(&path), ROOM),
    }
}

impl Trace {
    fn record(&self, spot: Option<Spot>) -> Record {
        let record = match &self.what {
            What::Saved { path } => {
                let record = Record::new("edit", RecordKind::Edit, name(path, "a file"))
                    .with(FieldName::Path, Value::Path(name(path, "a file")))
                    .opens(Deed::OpenFile {
                        project: self.project.id.clone(),
                        path: path.clone(),
                        line: spot.as_ref().map(|spot| spot.line),
                    });
                match spot {
                    None => record.without(FieldName::Line, "The line isn't known any more."),
                    Some(Spot { line, code }) => {
                        let record = record.with(FieldName::Line, Value::count(line as usize));
                        match code.is_empty() {
                            true => record,
                            false => record.with(FieldName::Code, Value::Code(code)),
                        }
                    }
                }
            }
            What::Committed {
                id,
                message,
                author,
            } => {
                let first = message.lines().next().unwrap_or_default();
                let message = name(first, "A commit without a message");
                let mut author = author.clone();
                author.name = name(&author.name, "Nobody named");
                Record::new(format!("commit-{id}"), RecordKind::Commit, message)
                    .with(FieldName::By, Value::Person(author))
            }
        };
        let place = akash_proto::RecordId(self.project.place.0.clone());
        record
            .with(FieldName::When, Value::at(self.at_ms))
            .of(&place)
    }
}

/// `spot` belongs to what [`pick`] picks.
pub fn stopped(
    day: Day,
    traces: &[Trace],
    spot: Option<Spot>,
    looked: Looked,
    clock: Clock,
) -> Answer {
    let Some((trace, is_of_the_day)) = pick(traces, day, clock) else {
        if looked.projects == 0 {
            return Answer::unread("I can't know that. No project is open.");
        }
        let why = looked.missed();
        let why = why.unwrap_or_else(|| "No edit was recorded yet".into());
        return Answer::new(format!("I can't know that. {why}."), "your projects", clock);
    };
    let missing = looked.missed();
    let missing = missing.map(|missed| format!("{missed}, so there may be something later."));
    let project = akash_cards::in_one_line(&name(&trace.project.name, "a project"), ROOM);
    let missed = format!("I know of no edit {}.", day.said());
    let when = clock.when(trace.at_ms);
    let asked = match day {
        Day::Last => when.clone(),
        Day::Yesterday if clock.days_away(trace.at_ms) == 0 => {
            format!("at {} last night", clock.time(trace.at_ms))
        }
        _ => format!("at {}", clock.time(trace.at_ms)),
    };
    let place = trace.project.place.clone();
    let project_record = Record::new(place.0.clone(), RecordKind::Project, project.clone())
        .opens(Deed::Go { place });
    if let What::Saved { path } = &trace.what {
        let file = short(path);
        let (at, words) = match &spot {
            Some(spot) => ("on", format!("line {} of {file}", spot.line)),
            None => ("in", file),
        };
        let says = match is_of_the_day {
            true => format!("In {project}, {at} {words}, {asked}."),
            false => format!("{missed} The last one was {when}, {at} {words} in {project}."),
        };
        let record = trace.record(spot);
        let mut answer = Answer::new(says, "your last edit", clock);
        let mention = Mention {
            words,
            record: record.id.clone(),
        };
        answer.evidence.mentions.push(mention);
        answer.evidence.records.extend([project_record, record]);
        answer.note = missing;
        return answer.then(&["What did the agents do last night?"]);
    }
    let says = match is_of_the_day {
        true => format!("The last thing I know of is a commit in {project}, {asked}."),
        false => format!("{missed} The last thing was a commit in {project}, {when}."),
    };
    let span = match is_of_the_day {
        true => span(traces, day, clock),
        false => clock.around(trace.at_ms),
    };
    let mut commits: Vec<&Trace> = traces.iter().filter(|other| *other != trace).collect();
    commits.retain(|other| {
        let is_commit = matches!(other.what, What::Committed { .. });
        is_commit && other.project == trace.project && span.contains(&other.at_ms)
    });
    commits.sort_by_key(|other| Reverse(other.at_ms));
    let rows = std::iter::once(trace).chain(commits.into_iter().take(COMMITS - 1));
    let rows: Vec<Record> = rows.map(|trace| trace.record(None)).collect();
    let mut answer = Answer::new(says, "the last commits", clock);
    answer.evidence.parts.push(Part {
        shows: Shows::Table,
        says: None,
        rows: rows.iter().map(|row| row.id.clone()).collect(),
        fields: vec![FieldName::By, FieldName::When],
    });
    answer.evidence.mentions.push(Mention {
        words: project,
        record: project_record.id.clone(),
    });
    answer.evidence.records.push(project_record);
    answer.evidence.records.extend(rows);
    answer.note = missing;
    answer.then(&["What did the agents do last night?"])
}
