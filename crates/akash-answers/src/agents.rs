//! "What did the agents do last night?" and "What are the agents doing?"

mod worked;

use std::ops::Range;

use akash_proto::{FieldName, MAX_ROWS, Mention, Part, Shows};

pub(crate) use worked::Stands;
pub use worked::Worked;

use crate::{
    Answer, Clock, Day,
    words::{capital, counted, number},
};

/// `known` are all there are. Without a day it is about now.
pub fn agents(day: Option<Day>, known: &[Worked], clock: Clock) -> Answer {
    let span = match day {
        Some(Day::Last) => last(known, clock),
        Some(day) => clock.span(day),
        None => clock.today(),
    };
    let mut there: Vec<&Worked> = known
        .iter()
        .filter(|worked| match day {
            Some(_) => worked.worked_in(&span, clock.now_ms),
            None => worked.is_open(&span),
        })
        .collect();
    if there.is_empty() {
        return nobody(day, known, clock);
    }
    there.sort_by_key(|worked| (worked.is_practice(), worked.stands(), worked.run.since_ms));
    let agents = there.partition_point(|worked| !worked.is_practice());
    let practice = there.len() - agents;
    // Practice is only ever the subject when there is nothing else.
    let (told, what) = match agents {
        0 => (&there[..], "practice run"),
        _ => (&there[..agents], "agent"),
    };
    let stand = stand(told, day.is_none().then_some(what));
    let says = match day {
        None => stand,
        Some(day) => {
            let when = match day {
                Day::Last => format!(" {}", clock.day(span.start)),
                _ => String::new(),
            };
            let worked = match (agents, practice) {
                (0, 1) => "There was only a practice run".into(),
                (0, _) => "There were only practice runs".into(),
                (1, _) => "One agent worked".into(),
                (several, _) => format!("{} agents worked", capital(number(several))),
            };
            format!("{worked}{when}. {stand}")
        }
    };

    let mut who = vec![counted(told.len(), what)];
    if agents > 0 && practice > 0 {
        who.push(counted(practice, "practice run"));
    }
    let who = who.join(" and ");
    let steps = there.iter().flat_map(|worked| worked.at_work());
    let steps = steps.filter(|at| span.contains(at)).count();
    let from = match (day, steps) {
        (None, _) | (_, 0) => who,
        _ => format!("{} of {who}", counted(steps, "step")),
    };
    let mut answer = Answer::new(says, from, clock).then(next(day));
    answer.note = match (agents, practice) {
        (0, _) | (_, 0) => None,
        (_, 1) => Some("The last row is a practice run.".into()),
        (_, several) => Some(format!(
            "The last {} rows are practice runs.",
            number(several)
        )),
    };
    there.truncate(MAX_ROWS);
    let mut fields = vec![FieldName::Task, FieldName::Did, FieldName::When];
    if there.iter().any(|w| w.run.project != there[0].run.project) {
        fields.insert(1, FieldName::Project);
    }
    answer.evidence.records = there.iter().map(|worked| worked.record()).collect();
    let rows = answer.evidence.records.iter();
    answer.evidence.parts = vec![Part {
        shows: Shows::Table,
        says: None,
        rows: rows.map(|record| record.id.clone()).collect(),
        fields,
    }];
    answer
}

/// The last day on which an agent did something. Practice only counts when no agent ever did.
fn last(known: &[Worked], clock: Clock) -> Range<i64> {
    let newest = |practice| {
        let runs = known.iter().filter(|w| w.is_practice() == practice);
        let steps = runs.flat_map(Worked::at_work);
        steps.filter(|at| *at <= clock.now_ms).max()
    };
    let newest = newest(false).or_else(|| newest(true));
    newest.map_or(0..0, |newest| clock.around(newest))
}

/// "One needs you, two are ready to review." More than two groups would be a list, and that
/// is what the rows are.
fn stand(told: &[&Worked], what: Option<&str>) -> String {
    let groups = told.chunk_by(|a, b| a.stands() == b.stands());
    let said: Vec<String> = groups
        .take(2)
        .enumerate()
        .map(|(at, group)| {
            let n = group.len();
            let who = match what {
                Some(what) if at == 0 && n == 1 => format!("one {what}"),
                Some(what) if at == 0 => format!("{} {what}s", number(n)),
                None if told.len() == 1 => "it".into(),
                None if n == told.len() && n == 2 => "both".into(),
                None if n == told.len() => format!("all {}", number(n)),
                _ => number(n),
            };
            format!("{who} {}", group[0].stands().said(n == 1))
        })
        .collect();
    format!("{}.", capital(said.join(", ")))
}

fn nobody(day: Option<Day>, known: &[Worked], clock: Clock) -> Answer {
    let list = "the list of your agents";
    let real = known.iter().filter(|worked| !worked.is_practice());
    let ends = real.filter_map(|worked| Some((worked.at_work().max()?, worked)));
    let Some((at, worked)) = ends.max_by_key(|(at, _)| *at) else {
        return Answer::new("No agent has worked for you yet.", list, clock);
    };
    let nobody = match day {
        None => "No agent is at work, and none waits for you.".into(),
        Some(day) => format!("No agent worked {}.", day.said()),
    };
    let one = "The last one";
    let says = format!("{nobody} {one} worked {}.", clock.when(at));
    let mut answer = Answer::new(says, list, clock).then(next(day));
    let record = worked.record();
    answer.evidence.mentions = vec![Mention {
        words: one.into(),
        record: record.id.clone(),
    }];
    answer.evidence.records = vec![record];
    answer
}

fn next(day: Option<Day>) -> &'static [&'static str] {
    match day {
        None => &["What did the agents do last night?", "Where did I stop?"],
        Some(Day::Today | Day::Last) => &["What are the agents doing?", "Where did I stop?"],
        Some(_) => &["What are the agents doing?", "Where did I stop yesterday?"],
    }
}
