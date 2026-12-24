//! How a project stands because of its agents, and what they need from the person.

use akash_proto::{
    AskedBy, Deed, MayChange, MessageState, Need, NeedFrom, Offer, Pace, ProjectId, QuestionState,
    Run, RunAgent, RunMessage, RunQuestion, RunState, RunStepKind, Standing, in_short,
};

use crate::runs::Runs;

const ANSWER: usize = 160;

/// What is worth saying about a run, the most urgent first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stands {
    Asks,
    Stuck,
    Finished,
    Answered,
    Failed,
    CutOff,
    Works,
    Idle,
    Done,
}

impl Runs {
    /// One sentence about the agents in a project, and everything they wait for. `None`
    /// when there is nothing to say about them.
    pub fn standing(&self, project: &ProjectId) -> Option<Standing> {
        let place = self.0.asked_for(project).ok()?;
        let identity = place.project.identity();
        standing(self.0.views(|record| record.project == identity))
    }
}

/// How the project stands that has these runs.
pub(crate) fn standing(mut runs: Vec<Run>) -> Option<Standing> {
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
    let has = |what| runs.iter().any(|run| stands(run) == Some(what));
    let pace = if has(Stands::Failed) {
        Pace::Broken
    } else if has(Stands::Works) {
        Pace::Working
    } else {
        Pace::Quiet
    };
    let mut needs = questions(&runs);
    needs.extend(runs.iter().filter_map(|run| stuck(run, &runs)));
    needs.extend(runs.iter().filter_map(|run| handed_over(run, &runs)));
    needs.sort_by_key(Need::urgency);
    Some(Standing {
        line,
        since_ms: Some(since_ms),
        pace,
        needs,
    })
}

fn stands(run: &Run) -> Option<Stands> {
    // Whoever undid it knows it. They can still open it themselves.
    if run.last.kind == RunStepKind::Undone {
        return None;
    }
    match run.state {
        RunState::NeedsYou => Some(Stands::Asks),
        RunState::Ready if run.changed > 0 => Some(Stands::Finished),
        // There is nothing to decide about it.
        RunState::Ready if run.seen => None,
        RunState::Ready if run.may_change == MayChange::Nothing => Some(Stands::Answered),
        RunState::Ready => Some(Stands::Idle),
        RunState::Failed => Some(Stands::Failed),
        RunState::Working if run.stuck.is_some() => Some(Stands::Stuck),
        RunState::Working => Some(Stands::Works),
        RunState::Stopped => run.cut_off.then_some(Stands::CutOff),
        RunState::Reported => Some(Stands::Done),
        RunState::Applied => None,
    }
}

/// "3 agents: 1 asks you something, 2 are working.", and since when the first part is true.
fn count(runs: &[Run], what: &str) -> Option<(String, i64)> {
    let told = runs.iter().filter_map(|run| Some((stands(run)?, run)));
    let mut told: Vec<(Stands, &Run)> = told.collect();
    told.sort_by_key(|(stands, _)| *stands);
    if let [(Stands::Done, run)] = told[..] {
        let line = format!("{} is done. {}", at_the_start(&name(run)), run.because);
        return Some((line, run.since_ms));
    }
    let groups: Vec<_> = told.chunk_by(|a, b| a.0 == b.0).collect();
    let since_ms = groups.first()?.iter().map(|(_, run)| run.since_ms).max()?;
    let does = |group: &[(Stands, &Run)]| does(group[0].0, group.len() == 1);
    let line = match &groups[..] {
        [all] => format!("{} {}.", some(all.len(), what), does(all)),
        groups => {
            let parts = groups.iter().map(|it| format!("{} {}", it.len(), does(it)));
            let parts: Vec<String> = parts.collect();
            format!("{}: {}.", some(told.len(), what), parts.join(", "))
        }
    };
    Some((line, since_ms))
}

fn does(stands: Stands, one: bool) -> String {
    let (is, has) = if one { ("is", "has") } else { ("are", "have") };
    match stands {
        Stands::Asks if one => "asks you something".into(),
        Stands::Asks => "ask you something".into(),
        Stands::Stuck => format!("{is} stuck"),
        Stands::Finished if one => "is finished and waits for your review".into(),
        Stands::Finished => "are finished and wait for your review".into(),
        Stands::Answered => format!("{has} looked into your question"),
        Stands::Failed => "could not go on".into(),
        Stands::CutOff => "stopped when AkashOS was restarted".into(),
        Stands::Works => format!("{is} working"),
        Stands::Idle => format!("{is} finished and changed nothing"),
        Stands::Done => format!("{is} done"),
    }
}

fn some(n: usize, what: &str) -> String {
    match n {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    }
}

fn name(run: &Run) -> String {
    named(&run.by, &run.name)
}

/// What it is called. A practice run says each time that it is one.
pub(crate) fn named(by: &RunAgent, name: &str) -> String {
    match by {
        RunAgent::Practice => format!("practice run {name}"),
        RunAgent::Model { .. } | RunAgent::Sample => name.into(),
    }
}

/// Whoever started this one, and whoever started them.
fn above<'a>(run: &'a Run, runs: &'a [Run]) -> impl Iterator<Item = &'a Run> {
    let above = |run: &Run| {
        let above = run.under.as_ref()?;
        runs.iter().find(|run| run.run_id == *above)
    };
    std::iter::successors(above(run), move |run| above(run))
}

/// "“Open later on Saturdays”: Kite", for a sentence about one of them. Whoever works for
/// others says for whom: "Finch, for Kite,".
fn with_its_task(run: &Run, runs: &[Run]) -> String {
    let above: Vec<&str> = above(run, runs).map(|run| run.name.as_str()).collect();
    let (task, name) = (in_short(&run.task), name(run));
    match above.is_empty() {
        true => format!("“{task}”: {name}"),
        false => format!("“{task}”: {name}, for {},", above.join(" and ")),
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
fn questions(runs: &[Run]) -> Vec<Need> {
    let mut groups: Vec<Vec<(&Run, &RunQuestion)>> = Vec::new();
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
    let needs = groups.into_iter().map(|asking| question(asking, runs));
    needs.collect()
}

fn question(mut asking: Vec<(&Run, &RunQuestion)>, runs: &[Run]) -> Need {
    asking.sort_by_key(|(_, question)| question.asked_ms);
    let (run, question) = asking[0];
    let practice = asking
        .iter()
        .filter(|(run, _)| run.by == RunAgent::Practice);
    let practice = practice.count();
    let names: Vec<String> = asking.iter().map(|(run, _)| name(run)).collect();
    // Nobody above them can finish before they do.
    let mut held: Vec<&Run> = asking.iter().map(|(run, _)| *run).collect();
    for run in asking.iter().flat_map(|(run, _)| above(run, runs)) {
        if !held.iter().any(|it| it.run_id == run.run_id) {
            held.push(run);
        }
    }
    let who = match &names[..] {
        [_] => format!("{} asks", with_its_task(run, runs)),
        [others @ .., last] if others.len() < 4 => {
            format!("{} and {last} ask the same:", others.join(", "))
        }
        _ => {
            let kinds = [
                (asking.len() - practice, "agent"),
                (practice, "practice run"),
            ];
            let kinds = kinds.iter().filter(|(n, _)| *n > 0);
            let all: Vec<String> = kinds.map(|(n, what)| some(*n, what)).collect();
            format!("{} ask the same:", all.join(" and "))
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
            "{} “{}”",
            at_the_start(&who),
            one_line(&question.sentence())
        ),
        since_ms: question.asked_ms,
        by_ms: None,
        holds_up: held.into_iter().map(name).collect(),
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

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The beginning of an answer, up to a whole word.
fn begins(report: &str) -> String {
    let text = one_line(report);
    let Some((end, _)) = text.char_indices().nth(ANSWER) else {
        return text;
    };
    let end = text[..end].rfind(' ').unwrap_or(end);
    format!("{} …", &text[..end])
}

/// What doesn't get any further by itself. Once the person has said something to it alone,
/// it's the agent's turn, until it has read that.
fn stuck(run: &Run, runs: &[Run]) -> Option<Need> {
    let stuck = run.stuck.as_ref()?;
    let to_it_alone = |words: &RunMessage| {
        let same = |it: &RunMessage| it.message_id == words.message_id;
        let told = runs.iter().filter(|run| run.messages.iter().any(same));
        words.from.is_none() && told.count() == 1
    };
    let mut waiting = run.messages.iter();
    if waiting.any(|it| it.state == MessageState::Queued && to_it_alone(it))
        || stands(run) != Some(Stands::Stuck)
    {
        return None;
    }
    let run_id = || run.run_id.clone();
    Some(Need {
        id: format!("run:{}:stuck", run.run_id.0),
        asks: format!("{} is stuck. {}", with_its_task(run, runs), stuck.why),
        since_ms: stuck.since_ms,
        by_ms: None,
        holds_up: vec![name(run)],
        from: NeedFrom::Run { run: run_id() },
        offers: vec![Offer {
            label: "Stop it".into(),
            effect: "It ends at once and keeps what it has done. It can go on later.".into(),
            way_back: true,
            deed: Deed::StopRun { run: run_id() },
        }],
    })
}

/// A result to decide about, or an answer to read.
fn handed_over(run: &Run, runs: &[Run]) -> Option<Need> {
    let it = with_its_task(run, runs);
    let (what, asks, label, effect) = match stands(run)? {
        Stands::Finished => {
            let files = match run.changed {
                1 => "1 changed file waits".into(),
                n => format!("{n} changed files wait"),
            };
            (
                "review",
                format!("{it} is finished. {files} for your review."),
                "Review it",
                "Shows every change. Your project is untouched until you apply them.",
            )
        }
        Stands::Answered => (
            "answer",
            match &run.report {
                Some(report) => format!("{it} has answered “{}”", begins(&report.0)),
                None => format!("{it} ended without an answer."),
            },
            "Read it",
            "Shows the whole answer and what it rests on.",
        ),
        _ => return None,
    };
    Some(Need {
        id: format!("run:{}:{what}", run.run_id.0),
        asks,
        since_ms: run.since_ms,
        by_ms: None,
        holds_up: Vec::new(),
        from: NeedFrom::Run {
            run: run.run_id.clone(),
        },
        offers: vec![Offer {
            label: label.into(),
            effect: effect.into(),
            way_back: true,
            deed: Deed::ReviewRun {
                run: run.run_id.clone(),
            },
        }],
    })
}
