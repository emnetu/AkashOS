//! Opt in to a single interruption with `?fixture=agents#next/fixture` or
//! `?fixture=withdrawn#next/fixture`. Never a fallback for a service error.

use std::time::Duration;

use akash_proto::{
    QuestionId, QuestionOutcome, Run, RunAgent, RunAnswer, RunChoice, RunId, RunPlace, RunQuestion,
    RunReply, RunState, RunStep, RunStepKind, Said,
};
use leptos::prelude::*;
use web_sys::UrlSearchParams;

use super::{Asked, Crew, World};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Moment {
    Question,
    Withdrawn,
}

pub(super) fn moment(world: World) -> Option<Moment> {
    if !world.sample {
        return None;
    }
    let search = window().location().search().ok()?;
    let options = UrlSearchParams::new_with_str(&search).ok()?;
    match options.get("fixture")?.as_str() {
        "agents" => Some(Moment::Question),
        "withdrawn" => Some(Moment::Withdrawn),
        _ => None,
    }
}

impl Moment {
    pub(super) fn begin(self, crew: Crew) {
        // The frame's other sample interruptions aren't part of this moment.
        for place in crew.world.places.get_untracked() {
            place.standing.update(|s| s.needs.clear());
        }
        set_timeout(
            move || crew.runs.set(vec![kite(crew.clock().now_ms)]),
            Duration::from_millis(2600),
        );
    }

    pub(super) fn opened(self, crew: Crew, run: &Run) {
        if self == Self::Withdrawn
            && let Some(asked) = Asked::of(run)
        {
            set_timeout(
                move || {
                    if crew.runs.with_untracked(|runs| {
                        asked.find(runs).is_some_and(|q| q.outcome.is_none())
                    }) {
                        withdraw(
                            crew,
                            &asked.run,
                            RunState::Working,
                            "docs/office.md changed at 18:41. Line 31 now says “Boat off? They get their money back”, like the ticket. The two agree, so Kite goes on with that.",
                        );
                    }
                },
                Duration::from_millis(5200),
            );
        }
    }
}

pub(super) fn name(_run: &Run) -> &'static str {
    "Kite"
}

const MINUTE: i64 = 60_000;

fn kite(now: i64) -> Run {
    let day = now.div_euclid(1440 * MINUTE) * 1440 * MINUTE;
    let asked_ms = day + (17 * 60 + 38) * MINUTE;
    let question = RunQuestion {
        question_id: QuestionId("1".into()),
        asked_ms,
        doing: Said("I’ve written it, except for one rule. I found two answers to that one.".into()),
        question: Said("When a boat is cancelled, people can swap their ticket for ‹›.".into()),
        place: Some(RunPlace {
            path: "refunds/swap.ts".into(),
            line: 7,
            first_line: 3,
            lines: [
                "// What someone can have when their boat is cancelled.",
                "export function swapFor(ticket: Ticket): Offer[] {",
                "  if (!ticket.cancelled) return [];",
                "",
                "  return ‹›;",
                "}",
            ].map(str::to_owned).into(),
        }),
        choices: [
            ("the next boat", "Costs nothing. No help if the next one is on Tuesday."),
            ("their money back", "About €1,900 a month, going by last winter."),
            ("the next boat or their money back", "They choose. About €950 a month, if half of them take the boat."),
        ].into_iter().map(|(answer, effect)| RunChoice {
            answer: Said(answer.into()),
            effect: Said(effect.into()),
        }).collect(),
        waiting: Said("Nobody else waits for this. If you leave it, nothing breaks. Nobody can swap yet, that’s all.".into()),
        outcome: None,
    };
    Run {
        run_id: RunId("sample-kite".into()),
        project_id: None,
        project: "Skerry".into(),
        task: "People whose boat is cancelled can swap their ticket.".into(),
        by: RunAgent::Practice,
        state: RunState::NeedsYou,
        since_ms: asked_ms,
        because: "Waiting for your answer.".into(),
        started_ms: day + (15 * 60 + 5) * MINUTE,
        question: Some(question),
        saying: None,
        report: None,
        last: RunStep {
            seq: 1,
            at_ms: asked_ms,
            kind: RunStepKind::Asked,
            text: "Asked about refunds/swap.ts.".into(),
            path: Some("refunds/swap.ts".into()),
            said: None,
        },
        steps: 1,
        read: 0,
        changed: 0,
        left_out: 0,
        can_undo: false,
    }
}

pub(super) fn preview(line: &str, choice: Option<u32>) -> String {
    let fill = match choice {
        Some(0) => "[nextBoat(ticket)]",
        Some(1) => "[moneyBack(ticket)]",
        Some(2) => "[nextBoat(ticket), moneyBack(ticket)]",
        _ => "____",
    };
    line.replace("‹›", fill)
}

fn withdraw(crew: Crew, id: &RunId, state: RunState, why: &str) {
    crew.runs.update(|runs| {
        if let Some(run) = runs.iter_mut().find(|r| r.run_id == *id) {
            run.state = state;
            run.because = why.into();
            if let Some(q) = run.question.as_mut().filter(|q| q.outcome.is_none()) {
                q.outcome = Some(QuestionOutcome::Withdrawn {
                    at_ms: q.asked_ms + 63 * MINUTE,
                    why: why.into(),
                });
            }
        }
    });
}

pub(super) fn stop(crew: Crew, run: &RunId) {
    withdraw(
        crew,
        run,
        RunState::Stopped,
        "You stopped Kite at 18:41, so nobody needs to know. What it wrote is safe in its copy.",
    );
}

pub(super) fn answer(crew: Crew, answer: RunAnswer) {
    let id = answer.run_id;
    let used = match answer.answer {
        RunReply::Choice { .. } => {
            "It’s in Kite’s copy now: refunds/swap.ts, line 7. Kite goes on."
        }
        RunReply::Words { .. } => "Kite read it at 18:41, and writes the line now.",
    };
    crew.runs.update(|runs| {
        if let Some(run) = runs.iter_mut().find(|r| r.run_id == id)
            && let Some(q) = &mut run.question
        {
            run.state = RunState::Working;
            run.because = "Kite hasn’t read it yet.".into();
            q.outcome = Some(QuestionOutcome::Answered {
                at_ms: q.asked_ms + 63 * MINUTE,
                answer: answer.answer,
            });
        }
    });
    for (delay, status) in [(1700, "Kite read it at 18:41."), (4200, used)] {
        let id = id.clone();
        set_timeout(
            move || {
                crew.runs.update(|runs| {
                    if let Some(run) = runs
                        .iter_mut()
                        .find(|r| r.run_id == id && r.state == RunState::Working)
                    {
                        run.because = status.into();
                    }
                });
            },
            Duration::from_millis(delay),
        );
    }
}
