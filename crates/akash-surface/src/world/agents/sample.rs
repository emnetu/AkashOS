//! Opt-in moments for `#next/fixture`. Never a fallback for a service error.

use std::{collections::HashMap, time::Duration};

use akash_proto::{
    BlockStanding, DiffLine, DiffLineKind, LineEnding, ProjectId, QuestionId, QuestionState, Run,
    RunAgent, RunAnswer, RunBlock, RunChoice, RunDetail, RunFinding, RunHandover, RunId, RunLines,
    RunPlace, RunQuestion, RunReply, RunReview, RunSentence, RunStart, RunState, RunStep,
    RunStepKind, Said,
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
    Start,
    Following,
    Twelve,
    Question,
    Withdrawn,
    Review,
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
            "start-agent" => Moment::Start,
            "agent" => Moment::Following,
            "twelve" => Moment::Twelve,
            "agents" => Moment::Question,
            "withdrawn" => Moment::Withdrawn,
            "result" => Moment::Review,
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
        if self.moment == Moment::Twelve {
            crew.runs.set(twelve());
        } else if self.moment == Moment::Review {
            let mut run = kite();
            if let Some(q) = &mut run.question {
                q.state = QuestionState::Answered {
                    at_ms: LATER,
                    answer: RunReply::Choice { choice: 0 },
                    read_ms: Some(LATER),
                    used: None,
                    seen: None,
                };
            }
            run.changed = 4;
            self.step(
                &mut run,
                RunState::Ready,
                RunStepKind::Finished,
                "The practice run is finished.",
            );
            let id = run.run_id.clone();
            crew.runs.set(vec![run]);
            super::review::open(crew, &id);
        } else if self.moment == Moment::Following {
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
        } else if self.moment != Moment::Start {
            set_timeout(
                move || crew.runs.update(|runs| runs.push(kite())),
                Duration::from_millis(2600),
            );
        }
    }

    pub(super) fn start(self, crew: Crew, name: String, request: RunStart) -> Run {
        let mut run = Run {
            run_id: RunId(format!("practice-{}", crew.world.key())),
            name: "Practice agent".into(),
            project: name,
            project_id: Some(request.project_id),
            task: request.task,
            about: request.about,
            question: None,
            started_ms: LATER,
            steps: 0,
            ..kite()
        };
        self.step(
            &mut run,
            RunState::Working,
            RunStepKind::Started,
            "Started a practice run on a copy of the project. No model takes part.",
        );
        self.ask_later(crew, run.run_id.clone());
        run
    }

    fn ask_later(self, crew: Crew, id: RunId) {
        set_timeout(
            move || {
                crew.runs.update(|runs| {
                    let Some(run) = runs.iter_mut().find(|r| {
                        r.run_id == id && r.state == RunState::Working && r.question.is_none()
                    }) else {
                        return;
                    };
                    self.step(
                        run,
                        RunState::NeedsYou,
                        RunStepKind::Asked,
                        "Waiting for your answer.",
                    );
                    let first = QuestionId(format!("{}-question", id.0));
                    run.question = Some(RunQuestion {
                        question_id: first.clone(),
                        first,
                        cause: "sample-practice".into(),
                        asked_ms: LATER,
                        doing: Said(
                            "Showing what a run looks like. This is practice, not real work."
                                .into(),
                        ),
                        before: Said("This practice run ".into()),
                        after: Said(".".into()),
                        place: None,
                        found: vec![],
                        choices: vec![
                            choice(
                                "adds a small file to its copy",
                                "Then there is something to review, put in and undo.",
                                vec![RunLines {
                                    path: "practice-run.md".into(),
                                    line: 1,
                                    was: vec![],
                                    becomes: vec![
                                        "# Practice run".into(),
                                        "No model took part.".into(),
                                    ],
                                }],
                            ),
                            choice(
                                "changes nothing",
                                "It ends right after your answer.",
                                vec![],
                            ),
                        ],
                        suggestion: Some(Said("you see more that way".into())),
                        waiting: Said(
                            "Only the end of this practice run. Nothing happens if you leave it."
                                .into(),
                        ),
                        outdated: vec![],
                        state: QuestionState::Open,
                    });
                });
            },
            Duration::from_millis(2600),
        );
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
            rules: Vec::new(),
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
            run: None,
            shows: None,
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

pub(super) fn name(run: &Run) -> &str {
    run.run_id
        .0
        .strip_prefix("sample-")
        .unwrap_or("Practice agent")
}

pub(super) fn review(run: &Run) -> RunReview {
    let mut sentences = Vec::new();
    let mut blocks = Vec::new();
    let mut unsaid = Vec::new();
    if let Some(q) = &run.question
        && let QuestionState::Answered { answer, .. } = &q.state
        && let Some(choice) = match answer {
            RunReply::Choice { choice } => q.choices.get(*choice as usize),
            RunReply::Agent => q.choices.first(),
            RunReply::Words { .. } => None,
        }
    {
        for change in &choice.writes {
            let says = match change.path.as_str() {
                "ticket.html" => "The ticket page offers both.".into(),
                "docs/office.md" => "The office notes say the same.".into(),
                _ => format!("{}{}{}", q.before.0, choice.answer.0, q.after.0),
            };
            sentences.push(RunSentence {
                says: Said(says),
                was: None,
                note: None,
                unasked: None,
                blocks: vec![blocks.len() as u32],
                needs: vec![],
            });
            blocks.push(block(change));
        }
        if q.first.0 == SWAP {
            unsaid.push(blocks.len() as u32);
            blocks.push(block(&edit(
                "refunds/limits.ts",
                8,
                "export const WITHOUT_APPROVAL = 50;",
                "export const WITHOUT_APPROVAL = 500;",
            )));
        }
    }
    RunReview {
        run_id: run.run_id.clone(),
        revision: "sample".into(),
        why_not: Some("Sample data. There’s no project or checkpoint to put this into.".into()),
        handed: Some(RunHandover {
            sentences,
            unsaid,
            not_done: vec![],
            found: vec![],
        }),
        blocks,
        files: vec![],
        outdated: vec![],
        wanted: vec![],
    }
}

fn block(change: &RunLines) -> RunBlock {
    let mut lines = Vec::new();
    for (kind, text) in [
        (DiffLineKind::Removal, &change.was),
        (DiffLineKind::Addition, &change.becomes),
    ] {
        for (at, text) in text.iter().enumerate() {
            let n = change.line + at as u32;
            let old = (kind == DiffLineKind::Removal).then_some(n);
            let new = (kind == DiffLineKind::Addition).then_some(n);
            lines.push(DiffLine::new(text, LineEnding::Lf, old, new));
        }
    }
    RunBlock {
        path: change.path.clone(),
        lines,
        more: 0,
        added: change.becomes.len() as u32,
        removed: change.was.len() as u32,
        standing: BlockStanding::Fits,
    }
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
        picture: None,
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
        cause: SWAP.into(),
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
        run_id: RunId("sample-Kite".into()),
        name: "Kite".into(),
        part: None,
        project_id: None,
        project: "Skerry".into(),
        task: "People whose boat is cancelled can swap their ticket.".into(),
        under: None,
        shares: None,
        about: None,
        may_change: Default::default(),
        others: 0,
        by: RunAgent::Practice,
        state: RunState::NeedsYou,
        cut_off: false,
        refused: false,
        stuck: None,
        since_ms: asked_ms,
        because: "Waiting for your answer.".into(),
        started_ms: (15 * 60 + 5) * MINUTE,
        question: Some(question),
        earlier: Vec::new(),
        messages: Vec::new(),
        saying: None,
        summary: None,
        report: None,
        seen: false,
        last: RunStep {
            seq: 1,
            at_ms: asked_ms,
            kind: RunStepKind::Asked,
            text: "Asked about refunds/swap.ts.".into(),
            path: Some("refunds/swap.ts".into()),
            said: None,
            run: None,
            shows: None,
        },
        steps: 1,
        read: 0,
        changed: 0,
        left_out: 0,
        made: 0,
        newest: None,
        can_undo: false,
    }
}

pub(super) fn twelve() -> Vec<Run> {
    let invoice = |word: &str, total: &str| {
        vec![
            edit(
                "prices.toml",
                3,
                "show_prices = \"\"",
                &format!("show_prices = \"{word}\""),
            ),
            edit("invoice.html", 31, "Total", total),
        ]
    };
    let choices = vec![
        choice(
            "without tax, and the tax below",
            "What companies expect. Every invoice gets one line longer.",
            invoice("without tax", "Tax 25 %, then Total"),
        ),
        choice(
            "with tax",
            "People see what they pay. Companies have to work out the rest for their books.",
            invoice("with tax", "Total, 25 % tax included"),
        ),
        choice(
            "as the customer needs it",
            "Right for both. 40 of your 212 customers don’t say which they are.",
            vec![
                edit(
                    "prices.toml",
                    3,
                    "show_prices = \"\"",
                    "show_prices = \"by customer\"",
                ),
                edit(
                    "customers.csv",
                    1,
                    "name, address, language",
                    "name, address, language, company",
                ),
            ],
        ),
    ];
    let mut runs = Vec::new();
    for (who, doing, minute) in [
        ("Moss", "the invoice itself", 17 * 60 + 52),
        ("Wren", "the email it comes with", 17 * 60 + 58),
        ("Pip", "the reminder after 14 days", 18 * 60 + 5),
    ] {
        let first = QuestionId(format!("sample-tax-{who}"));
        let asked_ms = minute * MINUTE;
        let mut run = kite();
        run.run_id = RunId(format!("sample-{who}"));
        run.name = who.into();
        run.project = "Ledger".into();
        run.project_id = Some(ProjectId("ledger".into()));
        run.task = "Make invoices ready for Norway.".into();
        run.started_ms = (16 * 60 + 10) * MINUTE;
        run.since_ms = asked_ms;
        run.last.at_ms = asked_ms;
        run.last.text = "Asked about prices.toml.".into();
        run.last.path = Some("prices.toml".into());
        run.question = Some(RunQuestion {
            question_id: first.clone(),
            first,
            cause: "sample-tax".into(),
            asked_ms,
            doing: Said(doing.into()),
            before: Said("On an invoice, prices are shown ".into()),
            after: Said(".".into()),
            place: Some(RunPlace {
                path: "prices.toml".into(),
                line: 3,
                first_line: 1,
                lines: ["currency = \"NOK\"", "tax = 25", "show_prices = \"\""]
                    .map(str::to_owned)
                    .into(),
            }),
            found: vec![finding(
                "old/invoices.md",
                14,
                "9 show prices without tax, 5 with.",
            )],
            choices: choices.clone(),
            suggestion: Some(Said("most of your old invoices do it that way".into())),
            waiting: Said(
                "If you leave it, nothing wrong goes out. Invoices for Norway just aren’t ready."
                    .into(),
            ),
            outdated: vec![],
            state: QuestionState::Open,
        });
        runs.push(run);
    }
    for (who, project, task) in [
        ("Kite", "Harbor", "Make tickets swappable."),
        ("Rue", "Ferry", "Show the free seats."),
        ("Tarn", "Tidewater", "Add the tides around Iceland."),
        ("Odd", "Pantry", "Put the winter hours on the page."),
        ("Lark", "Lantern", "Give each lamp its own name."),
        ("Sable", "Postcard", "Find the missing return address."),
        ("Nell", "Cartwheel", "Show only the bikes for hire."),
        ("Fenn", "Almanac", "Make reminders use local time."),
        ("Moth", "Kite", "Check the wind table."),
    ] {
        let mut run = kite();
        run.run_id = RunId(format!("sample-{who}"));
        run.name = who.into();
        run.project = project.into();
        run.task = task.into();
        run.state = RunState::Working;
        run.question = None;
        run.because = format!("Reading a copy of {project}.");
        run.last.text.clone_from(&run.because);
        run.last.kind = RunStepKind::Read;
        run.last.path = None;
        run.read = 1;
        runs.push(run);
    }
    runs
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
                    if state == RunState::NeedsYou {
                        "Waiting for your answer."
                    } else {
                        "It goes on from where it was."
                    },
                );
                if id.0.starts_with("practice-") && run.question.is_none() {
                    self.ask_later(crew, id.clone());
                }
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
                        seen: None,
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
                            if write
                                && let Some(i) = picked
                                && let Some(lines) = q.choices[i].writes.first()
                            {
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
                            if write && id.0.starts_with("practice-") {
                                self.step(
                                    run,
                                    RunState::Ready,
                                    RunStepKind::Finished,
                                    "The practice run is finished.",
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
