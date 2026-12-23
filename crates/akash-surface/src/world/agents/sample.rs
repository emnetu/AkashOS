//! Opt-in moments for `#next/fixture`: `?fixture=agent`, `?fixture=agents`
//! and `?fixture=withdrawn`. Never a fallback for a service error.

use std::{collections::HashMap, time::Duration};

use akash_proto::{
    QuestionId, QuestionState, Run, RunAgent, RunAnswer, RunChoice, RunDetail, RunFinding, RunId,
    RunLines, RunPlace, RunQuestion, RunReply, RunState, RunStep, RunStepKind, Said,
};
use leptos::prelude::*;
use web_sys::UrlSearchParams;

use super::{Asked, Clock, Crew, World};

const MINUTE: i64 = 60_000;
const LATER: i64 = (18 * 60 + 41) * MINUTE;
pub(super) const CLOCK: Clock = Clock {
    now_ms: LATER - MINUTE,
    offset_min: 0,
};
pub(super) const SWAP: &str = "sample-swap";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Moment {
    Following,
    Question,
    Withdrawn,
}

#[derive(Clone, Copy)]
pub(super) struct Sample {
    moment: Moment,
    steps: StoredValue<HashMap<RunId, Vec<RunStep>>>,
}

impl Sample {
    pub(super) fn of(world: World) -> Option<Self> {
        if !world.sample {
            return None;
        }
        let search = window().location().search().ok()?;
        let options = UrlSearchParams::new_with_str(&search).ok()?;
        let moment = match options.get("fixture")?.as_str() {
            "agent" => Moment::Following,
            "agents" => Moment::Question,
            "withdrawn" => Moment::Withdrawn,
            _ => return None,
        };
        Some(Self {
            moment,
            steps: StoredValue::new(HashMap::new()),
        })
    }

    pub(super) fn begin(self, crew: Crew) {
        // The frame's other sample interruptions aren't part of this moment.
        for place in crew.world.places.get_untracked() {
            place.standing.update(|s| s.needs.clear());
        }
        if self.moment == Moment::Following {
            let mut run = kite();
            run.project = "Harbor".into();
            run.question = None;
            run.steps = 0;
            self.step(
                &mut run,
                RunState::Working,
                RunStepKind::Started,
                "Started on a copy of Harbor.",
            );
            self.step(
                &mut run,
                RunState::Working,
                RunStepKind::Read,
                "Read the ticket rules.",
            );
            run.saying = Some(Said(
                "I’m fitting the new rule into the ticket page.".into(),
            ));
            run.read = 1;
            crew.runs.set(vec![run]);
        } else {
            set_timeout(
                move || crew.runs.set(vec![kite()]),
                Duration::from_millis(2600),
            );
        }
    }

    pub(super) fn opened(self, crew: Crew, run: &Run) {
        if self.moment == Moment::Withdrawn
            && let Some(asked) = Asked::of(run)
        {
            set_timeout(
                move || {
                    if crew.runs.with_untracked(|runs| {
                        asked
                            .find(runs)
                            .is_some_and(|q| q.state == QuestionState::Open)
                    }) {
                        self.withdraw(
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

    pub(super) fn detail(self, crew: Crew, id: &RunId) -> Result<RunDetail, String> {
        let run = crew.find(id).ok_or("That agent isn’t here any more.")?;
        let steps = self
            .steps
            .with_value(|steps| steps.get(id).cloned())
            .unwrap_or_else(|| vec![run.last.clone()]);
        Ok(RunDetail {
            run,
            steps,
            read: vec![],
            changed: vec![],
            left_out: vec![],
        })
    }

    fn step(self, run: &mut Run, state: RunState, kind: RunStepKind, text: &str) {
        let step = RunStep {
            seq: run.steps + 1,
            at_ms: LATER,
            kind,
            text: text.into(),
            path: None,
            said: None,
        };
        self.steps.update_value(|steps| {
            let list = steps.entry(run.run_id.clone()).or_default();
            if list.is_empty() && run.steps > 0 {
                list.push(run.last.clone());
            }
            list.push(step.clone());
        });
        run.since_ms = step.at_ms;
        run.steps = step.seq;
        run.last = step;
        run.state = state;
        run.because = text.into();
        run.saying = None;
    }
}

pub(super) fn name(_run: &Run) -> &'static str {
    "Kite"
}

fn finding(path: &str, line: u32, says: &str) -> RunFinding {
    RunFinding {
        says: Said(says.into()),
        place: Some(RunPlace {
            path: path.into(),
            line,
            first_line: line,
            lines: vec![says.into()],
        }),
    }
}

fn edit(path: &str, line: u32, was: &str, becomes: &str) -> RunLines {
    RunLines {
        path: path.into(),
        line,
        was: vec![was.into()],
        becomes: vec![becomes.into()],
    }
}

fn choice(answer: &str, effect: &str, writes: Vec<RunLines>) -> RunChoice {
    RunChoice {
        answer: Said(answer.into()),
        effect: Said(effect.into()),
        writes,
    }
}

pub(super) fn kite() -> Run {
    let asked_ms = (17 * 60 + 38) * MINUTE;
    let office = |new: &str| {
        edit(
            "docs/office.md",
            31,
            "Boat off? Put them on the next one.",
            new,
        )
    };
    let ticket = |new: &str| {
        edit(
            "ticket.html",
            22,
            "If we cancel, you get your money back.",
            new,
        )
    };
    let swap = |take: &str| {
        edit(
            "refunds/swap.ts",
            7,
            "  return [];",
            &format!("  return [{take}];"),
        )
    };
    let question = RunQuestion {
        question_id: QuestionId(SWAP.into()),
        first: QuestionId(SWAP.into()),
        asked_ms,
        doing: Said("I’ve written it, except for one rule. I found two answers to that one.".into()),
        before: Said("When a boat is cancelled, people can swap their ticket for ".into()),
        after: Said(".".into()),
        place: Some(RunPlace {
            path: "refunds/swap.ts".into(),
            line: 7,
            first_line: 3,
            lines: [
                "// What someone can have when their boat is cancelled.",
                "export function swapFor(ticket: Ticket): Offer[] {",
                "  if (!ticket.cancelled) return [];",
                "",
                "  return [];",
                "}",
            ].map(str::to_owned).into(),
        }),
        found: vec![
            finding("docs/office.md", 31, "Boat off? Put them on the next one."),
            finding("ticket.html", 22, "If we cancel, you get your money back."),
            RunFinding { says: Said("Added up: €11,400 paid back in 6 months.".into()), place: None },
        ],
        choices: vec![
            choice("the next boat or their money back", "They choose. About €950 a month, if half of them take the boat.", vec![
                swap("nextBoat(ticket), moneyBack(ticket)"),
                ticket("If we cancel, take the next boat or your money back."),
                office("Boat off? The next one or their money back. They choose."),
            ]),
            choice("the next boat", "Costs nothing. No help if the next one is on Tuesday.", vec![
                swap("nextBoat(ticket)"), ticket("If we cancel, you can take the next boat."),
            ]),
            choice("their money back", "About €1,900 a month, going by last winter.", vec![
                swap("moneyBack(ticket)"), office("Boat off? They get their money back."),
            ]),
        ],
        suggestion: Some(Said("then both answers it found stay true".into())),
        waiting: Said("Nobody else waits for this. If you leave it, nothing breaks. Nobody can swap yet, that’s all.".into()),
        outdated: vec![],
        state: QuestionState::Open,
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
        started_ms: (15 * 60 + 5) * MINUTE,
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

impl Sample {
    fn withdraw(self, crew: Crew, id: &RunId, state: RunState, why: &str) {
        crew.runs.update(|runs| {
            if let Some(run) = runs.iter_mut().find(|r| r.run_id == *id) {
                let kind = if state == RunState::Stopped {
                    RunStepKind::Stopped
                } else {
                    RunStepKind::Withdrawn
                };
                self.step(run, state, kind, why);
                if let Some(q) = run
                    .question
                    .as_mut()
                    .filter(|q| q.state == QuestionState::Open)
                {
                    q.state = QuestionState::Withdrawn {
                        at_ms: LATER,
                        why: why.into(),
                        path: (state != RunState::Stopped).then(|| "docs/office.md".into()),
                    };
                }
            }
        });
    }

    pub(super) fn stop(self, crew: Crew, id: &RunId) {
        let Some(run) = crew.find(id) else {
            crew.world.trouble("That agent isn’t here any more.");
            return;
        };
        let who = name(&run);
        let reason = if run.state == RunState::NeedsYou {
            format!(
                "You stopped {who} at 18:41, so nobody needs to know. What it wrote is safe in its copy."
            )
        } else {
            format!("You stopped {who} at 18:41. What it wrote is safe in its copy.")
        };
        self.withdraw(crew, id, RunState::Stopped, &reason);
    }

    pub(super) fn resume(self, crew: Crew, id: &RunId) {
        crew.runs.update(|runs| {
            if let Some(run) = runs.iter_mut().find(|r| r.run_id == *id) {
                let mut state = RunState::Working;
                if let Some(q) = &mut run.question
                    && matches!(q.state, QuestionState::Withdrawn { path: None, .. })
                {
                    q.state = QuestionState::Open;
                    state = RunState::NeedsYou;
                }
                self.step(
                    run,
                    state,
                    RunStepKind::Resumed,
                    "It goes on from where it was.",
                );
            }
        });
    }

    pub(super) fn answer(self, crew: Crew, answer: RunAnswer) {
        let id = answer.run_id;
        let picked = match answer.answer {
            RunReply::Choice { choice } => Some(choice as usize),
            RunReply::Agent => Some(0),
            RunReply::Words { .. } => None,
        };
        crew.runs.update(|runs| {
            if let Some(run) = runs.iter_mut().find(|r| r.run_id == id) {
                self.step(
                    run,
                    RunState::Working,
                    RunStepKind::Answered,
                    "Has your answer.",
                );
                if let Some(q) = &mut run.question {
                    q.state = QuestionState::Answered {
                        at_ms: LATER,
                        answer: answer.answer,
                        read_ms: None,
                        used: None,
                    };
                }
            }
        });
        for (delay, write) in [(1700, false), (4200, true)] {
            let id = id.clone();
            set_timeout(
                move || {
                    crew.runs.update(|runs| {
                        if let Some(run) = runs
                            .iter_mut()
                            .find(|r| r.run_id == id && r.state == RunState::Working)
                            && let Some(q) = &mut run.question
                            && let QuestionState::Answered { read_ms, used, .. } = &mut q.state
                        {
                            *read_ms = Some(LATER);
                            if write && let Some(i) = picked {
                                let lines = &q.choices[i].writes[0];
                                *used = Some(RunPlace {
                                    path: lines.path.clone(),
                                    line: lines.line,
                                    first_line: lines.line,
                                    lines: lines.becomes.clone(),
                                });
                                run.changed = q.choices[i].writes.len() as u32;
                                self.step(
                                    run,
                                    RunState::Working,
                                    RunStepKind::Changed,
                                    "Used your answer in its copy.",
                                );
                            }
                        }
                    });
                },
                Duration::from_millis(delay),
            );
        }
    }
}
