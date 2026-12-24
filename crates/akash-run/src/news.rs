//! What finished, got stuck or asked since a moment, over all projects.

use std::cmp::Reverse;

use akash_proto::{
    Deed, NamedRun, Need, NeedFrom, ProjectId, ProjectNews, Run, RunEvent, RunEventKind, RunId,
    RunNews, RunState, Standing, in_short,
};

use crate::standing::named;

/// A project with its agents, as they are now.
pub(crate) struct Here {
    pub id: Option<ProjectId>,
    pub name: String,
    pub runs: Vec<Run>,
    pub standing: Option<Standing>,
    /// Pictures and pages since that moment.
    pub made: usize,
}

pub(crate) fn news(now_ms: i64, since_ms: i64, projects: Vec<Here>) -> RunNews {
    let news = projects.into_iter().map(|here| {
        let (line, needs) = match here.standing {
            Some(standing) => (standing.line, standing.needs),
            None => (String::new(), Vec::new()),
        };
        let working = |run: &&Run| run.state == RunState::Working && run.stuck.is_none();
        let news = ProjectNews {
            project_id: here.id,
            project: here.name,
            line,
            events: events(&here.runs, &needs, since_ms),
            at_work: here.runs.iter().filter(working).count() as u32,
            made: here.made as u32,
        };
        (needs.is_empty(), news)
    });
    let mut news: Vec<(bool, ProjectNews)> = news.collect();
    news.sort_by_key(|(calm, news)| (*calm, news.events.is_empty() && news.made == 0));
    RunNews {
        now_ms,
        projects: news.into_iter().map(|(_, news)| news).collect(),
    }
}

/// The way down to a run, from the one the person started.
pub(crate) fn way<'a>(run: &'a Run, find: impl Fn(&RunId) -> Option<&'a Run>) -> Vec<NamedRun> {
    let mut way = Vec::new();
    let mut next = Some(run);
    while let Some(run) = next {
        way.push(NamedRun {
            run_id: run.run_id.clone(),
            name: run.name.clone(),
            task: in_short(&run.task),
        });
        next = run.under.as_ref().and_then(&find);
    }
    way.reverse();
    way
}

fn events(runs: &[Run], needs: &[Need], since_ms: i64) -> Vec<RunEvent> {
    let events = runs.iter().filter_map(|run| {
        let (what, at_ms, text) = event(run)?;
        let place = needs.iter().position(|need| is_about(need, run));
        // What still needs the person counts, however old it is.
        if place.is_none() && at_ms < since_ms {
            return None;
        }
        let event = RunEvent {
            what,
            at_ms,
            who: way(run, |id| runs.iter().find(|run| run.run_id == *id)),
            text,
            need: place.map(|place| needs[place].id.clone()),
        };
        Some((place.unwrap_or(usize::MAX), event))
    });
    let mut events: Vec<(usize, RunEvent)> = events.collect();
    events.sort_by_key(|(place, event)| (*place, Reverse(event.at_ms)));
    events.into_iter().map(|(_, event)| event).collect()
}

/// Several agents can wait with the same question.
fn is_about(need: &Need, run: &Run) -> bool {
    let asks_too = need.offers.iter().any(|offer| match &offer.deed {
        Deed::AnswerRun { also, .. } => also.iter().any(|it| it.run == run.run_id),
        _ => false,
    });
    let from = NeedFrom::Run {
        run: run.run_id.clone(),
    };
    need.from == from || asks_too
}

/// Whether there is something to tell about it, since when, and in words.
fn event(run: &Run) -> Option<(RunEventKind, i64, String)> {
    let name = named(&run.by, &run.name);
    let told = match run.state {
        RunState::NeedsYou => {
            let question = run.question.as_ref()?;
            let asks = format!("{name} asks “{}”", question.sentence());
            (RunEventKind::Asked, question.asked_ms, asks)
        }
        RunState::Working => {
            let stuck = run.stuck.as_ref()?;
            let why = format!("{name} is stuck. {}", stuck.why);
            (RunEventKind::Stuck, stuck.since_ms, why)
        }
        RunState::Ready | RunState::Reported => {
            let done = match (run.state, run.changed) {
                (RunState::Reported, _) => format!("{name} is done. {}", run.because),
                (_, 0) => format!("{name} is finished and changed nothing."),
                (_, 1) => format!("{name} is finished. 1 changed file waits for your review."),
                (_, n) => format!("{name} is finished. {n} changed files wait for your review."),
            };
            (RunEventKind::Finished, run.since_ms, done)
        }
        RunState::Failed => {
            let why = format!("{name} could not go on. {}", run.because);
            (RunEventKind::Stuck, run.since_ms, why)
        }
        RunState::Stopped if run.cut_off => {
            let why = format!("{name} stopped when AkashOS was restarted.");
            (RunEventKind::Stuck, run.since_ms, why)
        }
        RunState::Stopped | RunState::Applied => return None,
    };
    Some(told)
}
