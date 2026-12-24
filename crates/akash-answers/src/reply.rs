//! What an agent found out about a project: its answer in its own words, every finding with
//! the line that shows it, and what it couldn't find out.

use akash_proto::{
    Deed, Evidence, FieldName, Layout, MAX_LINES, MAX_ROWS, MAX_SENTENCE, MAX_VALUE, Part, PlaceId,
    Provenance, Record, RecordKind, Run, RunAgent, RunDetail, RunFinding, RunPlace, RunRead,
    RunReview, RunStep, RunStepKind, Said, Shows, Source, VIEW_VERSION, Value, ViewSpec, reply_id,
};

use crate::{
    cut, name,
    stopped::short,
    words::{capital, number},
};

/// Files that stand below the answer by their name. The others are counted.
const FILES: usize = 3;
/// Lines that stand before and after the one a finding names.
const AROUND: usize = MAX_LINES / 2;
/// Bytes of a question. A view has room for 512 letters of it.
const QUESTION: usize = 500;

/// `None` while there is no answer. `place` is where the project is, if its folder is open.
/// The same run and question always give the same view.
pub fn reply(told: &RunDetail, review: &RunReview, place: Option<&PlaceId>) -> Option<ViewSpec> {
    let run = &told.run;
    let is_end = |step: &&RunStep| step.kind == RunStepKind::Finished;
    let end = told.steps.iter().rev().find(is_end)?;
    let (question, asked_ms) = asked(told);

    let mut answer: Vec<Record> = paragraphs(&run.report.as_ref()?.0)
        .into_iter()
        .zip(1..)
        .map(|(text, at)| {
            let says = Value::Said { text, by: None };
            Record::new(format!("reply-{at}"), RecordKind::Reply, "What it answered")
                .with(FieldName::Says, says)
        })
        .collect();
    let first = answer.first_mut()?;
    let ms = took(&told.steps, asked_ms, end.at_ms);
    let run_id = run.run_id.clone();
    *first = (first.clone())
        .with(FieldName::Took, Value::Span { ms })
        .opens(Deed::ReviewRun { run: run_id });

    let project = place.map(|place| {
        let name = name(&run.project, "a project");
        let place = place.clone();
        Record::new(place.0.clone(), RecordKind::Project, name).opens(Deed::Go { place })
    });
    let handed = review.handed.as_ref();
    let mut found: Vec<&RunFinding> = handed.iter().flat_map(|handed| &handed.found).collect();
    // A guess doesn't come before anything that is shown.
    found.sort_by_key(|found| found.place.is_none());
    let found = found.into_iter().zip(1..);
    let found: Vec<Record> = found
        .filter_map(|(found, at)| finding(found, at, run, project.as_ref()))
        .collect();
    let open = handed.iter().flat_map(|handed| &handed.not_done).zip(1..);
    let open: Vec<Record> = open
        .filter_map(|(open, at)| {
            let record = Record::new(format!("open-{at}"), RecordKind::Unanswered, "Not found");
            let record = record.with(FieldName::Says, said(&open.says)?);
            Some(match said(&open.why) {
                Some(why) => record.with(FieldName::Why, why),
                None => record,
            })
        })
        .collect();

    let paths: Vec<&str> = handed
        .iter()
        .flat_map(|handed| &handed.found)
        .filter_map(|found| Some(found.place.as_ref()?.path.as_str()))
        .collect();
    let from = sources(told, asked_ms, &paths);
    let note = match review.outdated.as_slice() {
        [] if told.read.is_empty() => Some("No file was read for this answer.".into()),
        [] if paths.is_empty() => Some("The answer names no line that shows it.".into()),
        [] => None,
        [one] => Some(format!("{} has changed since it was read.", short(one))),
        more => {
            let changed = capital(number(more.len()));
            Some(format!(
                "{changed} files have changed since they were read."
            ))
        }
    };

    let part = |rows: &[Record], says: Option<&str>, fields: &[FieldName]| Part {
        shows: Shows::Quotes,
        says: says.map(Into::into),
        rows: rows.iter().map(|row| row.id.clone()).collect(),
        fields: fields.to_vec(),
    };
    let mut parts = Vec::new();
    if !found.is_empty() {
        let shown = [
            FieldName::Says,
            FieldName::Path,
            FieldName::Line,
            FieldName::Code,
        ];
        parts.push(part(&found, None, &shown));
    }
    if !open.is_empty() {
        let says = Some("What it couldn't find out");
        parts.push(part(&open, says, &[FieldName::Says, FieldName::Why]));
    }

    let request = name(&akash_cards::in_one_line(question, QUESTION), "A question");
    let evidence = Evidence {
        reply: answer.iter().map(|said| said.id.clone()).collect(),
        records: (project.into_iter().chain(answer).chain(found).chain(open)).collect(),
        parts,
        from,
        ..Evidence::default()
    };
    let mut view = ViewSpec {
        version: VIEW_VERSION,
        id: reply_id(&run.run_id, end.seq),
        title: akash_cards::in_one_line(&request, MAX_SENTENCE - 1),
        request,
        summary: note,
        layout: Layout::Focus,
        cards: Vec::new(),
        evidence: Some(Box::new(evidence)),
        followups: Vec::new(),
        words: None,
        provenance: match run.by.clone() {
            RunAgent::Practice | RunAgent::Sample => Provenance::Local,
            RunAgent::Model { provider, model } => Provenance::Model { provider, model },
        },
        created_ms: end.at_ms,
    };
    akash_cards::set_quotations_apart(&mut view);
    Some(view)
}

/// What the person asked last, and when. A run can go on with another question.
fn asked(told: &RunDetail) -> (&str, i64) {
    const AGAIN: [&str; 2] = ["You sent it back: ", "You let it go on and said: "];
    let again = told.steps.iter().rev().find_map(|step| {
        let mut starts = AGAIN.iter().filter(|_| step.kind == RunStepKind::Resumed);
        let words = starts.find_map(|start| step.text.strip_prefix(start))?;
        Some((words, step.at_ms))
    });
    again.unwrap_or((&told.run.task, told.run.started_ms))
}

/// How long it worked on that. Waiting for the person doesn't count.
fn took(steps: &[RunStep], from_ms: i64, to_ms: i64) -> u64 {
    let mut waited = 0;
    let mut since = None;
    for step in steps.iter().filter(|step| step.at_ms >= from_ms) {
        waited += since.take().map_or(0, |since| step.at_ms - since);
        if let RunStepKind::Asked | RunStepKind::Stopped | RunStepKind::Failed = step.kind {
            since = Some(step.at_ms);
        }
    }
    (to_ms - from_ms - waited).max(0) as u64
}

fn said(said: &Said) -> Option<Value> {
    let text = cut(&said.0);
    (!text.is_empty()).then_some(Value::Said { text, by: None })
}

fn finding(found: &RunFinding, at: usize, run: &Run, project: Option<&Record>) -> Option<Record> {
    let id = format!("finding-{at}");
    let says = said(&found.says)?;
    let Some(place) = &found.place else {
        let record = Record::new(id, RecordKind::Finding, "A guess").with(FieldName::Says, says);
        return Some(record.without(FieldName::Path, "A guess: it names no line for this."));
    };
    let path = name(&place.path, "a file");
    let mut record = Record::new(id, RecordKind::Finding, path.clone())
        .with(FieldName::Says, says)
        .with(FieldName::Path, Value::Path(path))
        .with(FieldName::Line, Value::count(place.line as usize));
    if let Some(lines) = lines(place) {
        record = record.with(FieldName::Code, lines);
    }
    if let Some(project) = &run.project_id {
        record = record.opens(Deed::OpenFile {
            project: project.clone(),
            path: place.path.clone(),
            line: Some(place.line),
        });
    }
    Some(match project {
        Some(project) => record.of(&project.id),
        None => record,
    })
}

/// The line it names, between its neighbours. A model is easily one line off, and then the
/// person still sees what the sentence is about.
fn lines(place: &RunPlace) -> Option<Value> {
    let named = place.line.checked_sub(place.first_line)? as usize;
    place.lines.get(named)?;
    let says = |at: &usize| {
        let line = place.lines.get(*at);
        line.is_some_and(|line| !line.trim().is_empty())
    };
    // An empty line shows nothing at either end.
    let before = (named.saturating_sub(AROUND)..named).find(says);
    let after = (named + 1..=named + AROUND).rev().find(says);
    let (first, last) = (before.unwrap_or(named), after.unwrap_or(named));
    let lines: Vec<String> = place.lines[first..=last]
        .iter()
        .map(|line| akash_cards::as_it_stands(line, MAX_VALUE - 1))
        .collect();
    let from = place.line - (named - first) as u32;
    let shows = lines.iter().any(|line| !line.is_empty());
    shows.then_some(Value::Lines { from, lines })
}

/// What the answer rests on, beginning with the files that its findings are in.
fn sources(told: &RunDetail, asked_ms: i64, paths: &[&str]) -> Vec<Source> {
    let source = |says: String, read_ms| Source { says, read_ms };
    let mut read: Vec<&RunRead> = told.read.iter().collect();
    // Another question may rest on what was read for the one before.
    if read.iter().any(|file| file.at_ms >= asked_ms) {
        read.retain(|file| file.at_ms >= asked_ms || paths.contains(&file.path.as_str()));
    }
    read.sort_by_key(|file| (!paths.contains(&file.path.as_str()), file.at_ms));
    let (named, others) = match read.len() > FILES + 1 {
        true => read.split_at(FILES),
        false => read.split_at(read.len()),
    };
    let mut from: Vec<Source> = named
        .iter()
        .map(|file| {
            let some = if file.in_part { "some lines of " } else { "" };
            source(format!("{some}{}", short(&file.path)), file.at_ms)
        })
        .collect();
    if let Some(oldest) = others.iter().map(|file| file.at_ms).min() {
        let more = number(others.len());
        from.push(source(format!("{more} more files"), oldest));
    }
    if from.is_empty() {
        let mut looked = told
            .steps
            .iter()
            .rev()
            .filter(|step| step.kind == RunStepKind::Looked && step.at_ms >= asked_ms);
        from.push(match looked.next() {
            Some(step) if step.said.is_some() => {
                source("a search in the project".into(), step.at_ms)
            }
            Some(step) => source("the names of the project's files".into(), step.at_ms),
            None => source("the question alone".into(), asked_ms),
        });
    }
    from
}

/// Its words, one paragraph each and short enough for one value. The first is only a
/// sentence, because it becomes the heading. Nothing is left out.
fn paragraphs(report: &str) -> Vec<String> {
    let clean = |text: &str| akash_cards::in_one_line(text, usize::MAX);
    let mut lines: Vec<String> = report.lines().map(clean).collect();
    lines.retain(|line| !line.is_empty());
    // That many lines can only be a list or code. As one text it still fits.
    if lines.len() > MAX_ROWS / 2 {
        lines = vec![lines.join(" ")];
    }
    if let Some(first) = lines.first_mut() {
        let rest = first.split_off(sentence(first));
        lines.insert(1, rest);
    }
    lines.iter().flat_map(|line| fitting(line)).collect()
}

/// Where the first sentence ends. After a short word a dot may only shorten it, and then
/// the next sentence belongs to it as well.
fn sentence(text: &str) -> usize {
    let ends = text.match_indices(['.', '!', '?']);
    let mut ends = ends.filter_map(|(at, mark)| {
        let (before, after) = text.split_at(at + 1);
        let word = before.rsplit(' ').next()?;
        let letters = word.chars().filter(|c| c.is_alphabetic()).count();
        let next = after.strip_prefix(' ')?.chars().next()?;
        ((mark != "." || letters > 3) && !next.is_lowercase()).then_some(at + 1)
    });
    ends.next().unwrap_or(text.len())
}

fn fitting(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = if rest.len() < MAX_VALUE {
            rest.len()
        } else {
            let most = rest.floor_char_boundary(MAX_VALUE - 1);
            let after = |mark: &str| rest[..most].rfind(mark).filter(|end| *end > most / 2);
            let end = after(". ").map(|end| end + 1).or_else(|| after(" "));
            end.unwrap_or(most)
        };
        pieces.push(rest[..end].trim_end().to_owned());
        rest = rest[end..].trim_start();
    }
    pieces
}
