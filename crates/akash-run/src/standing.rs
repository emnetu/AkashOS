//! How a project stands because of its agents, and what they need from the person.

use akash_proto::{
    AskedBy, Deed, Need, NeedFrom, Offer, Pace, ProjectId, QuestionState, RunAgent, RunQuestion,
    RunState, Standing,
};

use crate::{Runs, question::sentence, store::Record};

/// What is worth saying about a run, the most urgent first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stands {
    Asks,
    Finished,
    Failed,
    CutOff,
    Works,
    Idle,
}

impl Runs {
    /// One sentence about the agents in a project, and everything they wait for. `None`
    /// when there is nothing to say about them.
    pub fn standing(&self, project: &ProjectId) -> Option<Standing> {
        let mut places = self.0.places.iter();
        let place = places.find(|place| place.id == *project)?;
        let identity = place.project.identity();
        let mut runs = self.0.records(|record| record.project == identity);
        // Practice comes last, whatever it wants.
        runs.sort_by_key(|run| (run.by == RunAgent::Practice, run.since_ms));

        let practice = runs.partition_point(|run| run.by != RunAgent::Practice);
        let (agents, practice) = runs.split_at(practice);
        let lines = [count(agents, "agent"), count(practice, "practice run")];
        let mut lines = lines.into_iter().flatten();
        let (mut line, since_ms) = lines.next()?;
        if let Some((more, _)) = lines.next() {
            line = format!("{line} {more}");
        }
        let has = |state| runs.iter().any(|run| run.state == state);
        Some(Standing {
            line,
            since_ms: Some(since_ms),
            pace: if has(RunState::Failed) {
                Pace::Broken
            } else if has(RunState::Working) {
                Pace::Working
            } else {
                Pace::Quiet
            },
            needs: questions(&runs)
                .into_iter()
                .chain(runs.iter().filter_map(review))
                .collect(),
        })
    }
}

fn stands(run: &Record) -> Option<Stands> {
    match run.state {
        RunState::NeedsYou => Some(Stands::Asks),
        RunState::Ready if run.changed > 0 => Some(Stands::Finished),
        RunState::Ready => Some(Stands::Idle),
        RunState::Failed => Some(Stands::Failed),
        RunState::Working => Some(Stands::Works),
        RunState::Stopped => run.cut_off.then_some(Stands::CutOff),
        RunState::Applied => None,
    }
}

/// "2 agents wait for your answer, 1 is at work.", and since when the first part is true.
fn count(runs: &[Record], what: &str) -> Option<(String, i64)> {
    let mut standing: Vec<(Stands, i64)> = runs
        .iter()
        .filter_map(|run| Some((stands(run)?, run.since_ms)))
        .collect();
    standing.sort_unstable();
    let mut parts = Vec::new();
    for group in standing.chunk_by(|a, b| a.0 == b.0) {
        let (stands, _) = group[0];
        let one = group.len() == 1;
        let (is, waits) = if one {
            ("is", "waits")
        } else {
            ("are", "wait")
        };
        let does = match stands {
            Stands::Asks => format!("{waits} for your answer"),
            Stands::Finished => format!("{is} finished and {waits} for your review"),
            Stands::Failed => "could not go on".into(),
            Stands::CutOff => "stopped when AkashOS was restarted".into(),
            Stands::Works => format!("{is} at work"),
            Stands::Idle => format!("{is} finished and changed nothing"),
        };
        let noun = match (parts.is_empty(), one) {
            (true, true) => format!(" {what}"),
            (true, false) => format!(" {what}s"),
            (false, _) => String::new(),
        };
        parts.push(format!("{}{noun} {does}", group.len()));
    }
    let first = standing.chunk_by(|a, b| a.0 == b.0).next()?;
    let since_ms = first.iter().map(|(_, since_ms)| *since_ms).max()?;
    Some((format!("{}.", parts.join(", ")), since_ms))
}

/// What it is called. A practice run says each time that it is one.
pub(crate) fn name(run: &Record) -> String {
    match run.by {
        RunAgent::Practice => format!("practice run {}", run.name),
        RunAgent::Model { .. } => run.name.clone(),
    }
}

fn at_the_start(name: &str) -> String {
    match name.strip_prefix("practice") {
        Some(rest) => format!("Practice{rest}"),
        None => name.into(),
    }
}

/// What the agents ask. One answer fits all who ask with the same cause, so that is one
/// need. A question whose files changed since stands alone.
fn questions(runs: &[Record]) -> Vec<Need> {
    let mut groups: Vec<Vec<(&Record, &RunQuestion)>> = Vec::new();
    for run in runs {
        let open = |question: &&RunQuestion| question.state == QuestionState::Open;
        let Some(question) = run.question.as_ref().filter(open) else {
            continue;
        };
        let up_to_date = question.outdated.is_empty();
        let group = groups.iter_mut().find(|group| {
            let (_, other) = group[0];
            up_to_date && other.outdated.is_empty() && other.cause == question.cause
        });
        match group {
            Some(group) => group.push((run, question)),
            None => groups.push(vec![(run, question)]),
        }
    }
    groups.into_iter().map(question).collect()
}

fn question(mut asking: Vec<(&Record, &RunQuestion)>) -> Need {
    asking.sort_by_key(|(_, question)| question.asked_ms);
    let (run, question) = asking[0];
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let practice = asking
        .iter()
        .filter(|(run, _)| run.by == RunAgent::Practice);
    let practice = practice.count();
    let some = |n: usize, what: &str| match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        n => Some(format!("{n} {what}s")),
    };
    let names: Vec<String> = asking.iter().map(|(run, _)| name(run)).collect();
    let who = match &names[..] {
        [one] => format!("{one} asks"),
        [others @ .., last] if others.len() < 4 => {
            format!("{} and {last} ask the same", others.join(", "))
        }
        _ => {
            let agents = some(asking.len() - practice, "agent");
            let all = agents.into_iter().chain(some(practice, "practice run"));
            format!("{} ask the same", all.collect::<Vec<_>>().join(" and "))
        }
    };
    let also = asking[1..].iter().map(|(run, question)| AskedBy {
        run: run.run_id.clone(),
        question: question.question_id.clone(),
    });
    let also: Vec<_> = also.collect();
    let words = match asking.len() {
        1 => "In the agent's words".into(),
        n => format!("Answers all {n}. In their words"),
    };
    let offers = question.choices.iter().zip(0..).map(|(choice, i)| Offer {
        label: format!("“{}”", one_line(&choice.answer.0)),
        effect: format!("{words}: “{}”", one_line(&choice.effect.0)),
        way_back: true,
        deed: Deed::AnswerRun {
            run: run.run_id.clone(),
            question: question.question_id.clone(),
            choice: i,
            also: also.clone(),
        },
    });
    Need {
        id: format!("run:{}:{}", run.run_id.0, question.first.0),
        asks: format!(
            "{}: “{}”",
            at_the_start(&who),
            one_line(&sentence(question))
        ),
        since_ms: question.asked_ms,
        by_ms: None,
        holds_up: names,
        from: NeedFrom::Run {
            run: run.run_id.clone(),
        },
        // What an outdated question shows is no longer true. That is only said where the
        // whole question is shown.
        offers: if question.outdated.is_empty() {
            offers.collect()
        } else {
            Vec::new()
        },
    }
}

fn review(run: &Record) -> Option<Need> {
    if stands(run) != Some(Stands::Finished) {
        return None;
    }
    let name = at_the_start(&name(run));
    let files = match run.changed {
        1 => "1 changed file waits".into(),
        n => format!("{n} changed files wait"),
    };
    Some(Need {
        id: format!("run:{}:review", run.run_id.0),
        asks: format!("{name} is finished. {files} for your review."),
        since_ms: run.since_ms,
        by_ms: None,
        holds_up: Vec::new(),
        from: NeedFrom::Run {
            run: run.run_id.clone(),
        },
        offers: vec![Offer {
            label: "Review it".into(),
            effect: "Shows every change. Your project is untouched until you apply them.".into(),
            way_back: true,
            deed: Deed::ReviewRun {
                run: run.run_id.clone(),
            },
        }],
    })
}
