use akash_proto::{Deed, QuestionState, Run, RunAgent, RunAnswer, RunQuestion, RunReply};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{Element, KeyboardEvent};

use super::{Crew, Group, Thing, lines, sample, together};
use crate::{
    canvas::cards::format::length,
    world::keys::{self, Keys},
};

#[derive(Clone, Default)]
pub(super) struct Draft {
    text: String,
    picked: Option<RunReply>,
}

impl Draft {
    fn reply(&self) -> Option<RunReply> {
        self.picked.clone().or_else(|| {
            let text = self.text.trim();
            (!text.is_empty()).then(|| RunReply::Words { text: text.into() })
        })
    }

    fn preview(&self) -> Option<u32> {
        match self.picked {
            Some(RunReply::Choice { choice }) => Some(choice),
            Some(RunReply::Agent) => Some(0),
            _ => None,
        }
    }
}

pub(super) fn valid(q: &RunQuestion, answer: &RunAnswer) -> bool {
    q.question_id == answer.question_id
        && q.state == QuestionState::Open
        && match &answer.answer {
            RunReply::Choice { choice } => q.choices.get(*choice as usize).is_some(),
            RunReply::Words { text } => !text.trim().is_empty(),
            RunReply::Agent => q.suggestion.is_some() && !q.choices.is_empty(),
        }
}

fn numeric(q: &RunQuestion) -> bool {
    q.choices.iter().any(|c| {
        c.answer
            .0
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit())
    })
}

#[derive(Clone)]
struct Answer {
    word: String,
    effect: String,
    reply: RunReply,
}

fn answers(q: &RunQuestion) -> Vec<Answer> {
    let mut answers = q
        .choices
        .iter()
        .enumerate()
        .map(|(i, choice)| Answer {
            word: choice.answer.0.clone(),
            effect: choice.effect.0.clone(),
            reply: RunReply::Choice { choice: i as u32 },
        })
        .collect::<Vec<_>>();
    if let (Some(why), Some(first)) = (&q.suggestion, answers.first()) {
        let word = first.word.clone();
        // The service always carries the suggestion first. Kite offers it third.
        if q.first.0 == sample::SWAP {
            answers.rotate_left(1);
        } else if q.first.0.starts_with("sample-tax-") && answers.len() >= 2 {
            answers.swap(0, 1);
        }
        answers.push(Answer {
            word,
            effect: why.0.clone(),
            reply: RunReply::Agent,
        });
    }
    answers
}

#[component]
pub(super) fn Question(crew: Crew, thing: Thing) -> impl IntoView {
    // A new word in another agent's report mustn't replace the input or move its caret.
    let shown = Memo::new(move |_| {
        let group = crew.current.get()?;
        let question = crew.runs.with(|runs| group.lead.find(runs).cloned())?;
        Some((group, question))
    });
    move || {
        let Some((group, q)) = shown.get() else {
            return view! {
                <p class="w-agents-roll" role="status" tabindex="-1" data-first>
                    "That question isn’t here any more."
                </p>
            }
            .into_any();
        };
        let asked = &group.lead;
        let run = crew.find(&asked.run);
        let Some(run) = run else {
            return ().into_any();
        };
        let mut draft = Draft::default();
        if let Some((revision, saved)) = crew.drafts.with_value(|all| all.get(asked).cloned())
            && (revision == q.question_id
                || saved.picked.is_none()
                || q.state != QuestionState::Open)
        {
            draft = saved;
        }
        crew.refocus(thing);
        if q.state == QuestionState::Open {
            open(crew, thing, run, group, q, draft)
        } else {
            outcome(crew, thing, run, group, q, draft)
        }
    }
}

fn open(crew: Crew, thing: Thing, run: Run, group: Group, q: RunQuestion, was: Draft) -> AnyView {
    let world = crew.world;
    let who = crew.name(&run);
    let clock = crew.clock();
    let when = clock.stamp(q.asked_ms);
    let waited = clock.now_ms.saturating_sub(q.asked_ms);
    let duration = (waited >= 60_000).then(|| format!(", for {}", length(waited)));
    let began = clock.stamp(run.started_ms);
    let digits = numeric(&q);
    let options = StoredValue::new(answers(&q));
    let count = options.with_value(Vec::len);
    let people = together::others(crew, &group);
    let n = group.count();
    let asked = StoredValue::new(group.lead.clone());
    let group = StoredValue::new(group);
    let revision = StoredValue::new(q.question_id.clone());
    let pending = move || {
        crew.pending
            .with(|busy| group.with_value(|g| g.members().any(|id| busy.contains(&id.run))))
    };
    let draft = RwSignal::new(was);
    let nudge = RwSignal::new("");
    let gap = NodeRef::<html::Input>::new();
    let update = move |new: Draft| {
        nudge.set("");
        crew.drafts.update_value(|drafts| {
            drafts.insert(asked.get_value(), (revision.get_value(), new.clone()));
        });
        draft.set(new);
    };
    let pick = move |i: usize| {
        if !pending()
            && let Some(answer) = options.with_value(|all| all.get(i).cloned())
        {
            update(Draft {
                text: answer.word,
                picked: Some(answer.reply),
            });
            if let Some(gap) = gap.get_untracked() {
                let _ = gap.focus();
            }
        }
    };
    let type_in = move |text: String| {
        let picked = options.with_value(|all| {
            all.iter()
                .find(|c| c.word == text.trim())
                .map(|c| c.reply.clone())
        });
        update(Draft { text, picked });
    };
    let answer = move || {
        let Some(answer) = draft.with_untracked(Draft::reply) else {
            nudge.set("Pick one, or type.");
            return;
        };
        let run = asked.get_value().run;
        let question = revision.get_value();
        if n > 1 {
            group.with_value(|g| g.answer(crew, question, answer));
            return;
        }
        match answer {
            RunReply::Choice { choice } => world.run(Deed::AnswerRun {
                run,
                question,
                choice,
                also: Vec::new(),
            }),
            _ => crew.answer(RunAnswer {
                run_id: run,
                question_id: question,
                answer,
            }),
        }
    };
    let stop = move || crew.toggle_question();
    let selected = Memo::new(move |_| {
        let picked = draft.with(|d| d.picked.clone())?;
        options.with_value(|all| all.iter().position(|c| c.reply == picked))
    });
    let key = move |e: KeyboardEvent| {
        if super::held_enter(&e) || crew.shift_f9(&e) {
            e.prevent_default();
            return;
        }
        if trusted(&e) && keys::pressed("F9", &e) {
            e.prevent_default();
            if !e.repeat() && !pending() {
                stop();
            }
            return;
        }
        if !plain(&e) {
            return;
        }
        let Some(target) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        let input = target.has_attribute("data-field");
        let radio = target
            .get_attribute("data-answer")
            .and_then(|s| s.parse::<usize>().ok());
        let picked = selected.get_untracked();
        let writing = input && picked.is_none() && draft.with_untracked(|d| !d.text.is_empty());
        match e.key().as_str() {
            "Escape" => world.close(thing),
            "Enter" if input && !e.shift_key() && !pending() => answer(),
            "ArrowDown" if (input || radio.is_some()) && !writing && count > 0 => {
                pick(picked.map_or(0, |at| (at + 1).min(count - 1)));
            }
            "ArrowUp" if (input || radio.is_some()) && !writing && count > 0 => {
                pick(picked.map_or(count - 1, |at| at.saturating_sub(1)));
            }
            digit if !digits && !writing && matches!(digit.as_bytes(), [b'1'..=b'9']) => {
                pick(usize::from(digit.as_bytes()[0] - b'1'));
            }
            "Backspace" if !input => {
                update(Draft::default());
                if let Some(gap) = gap.get_untracked() {
                    let _ = gap.focus();
                }
            }
            letter if !input && letter != " " && letter.chars().count() == 1 => {
                if let Some(gap) = gap.get_untracked() {
                    let _ = gap.focus();
                }
                return;
            }
            _ => return,
        }
        e.prevent_default();
    };
    let rows = options.get_value().into_iter().enumerate().map(|(i, choice)| {
        let number = i + 1;
        let id = format!("answer-{}-{i}", thing.key);
        let picked = move || selected.get() == Some(i);
        let text = if choice.reply == RunReply::Agent {
            let label = format!("Let {who} decide");
            view! {
                <strong>{label}</strong>
                <span class="w-agents-cost">"It would take " <q class="w-agents-inline" dir="auto">{choice.word}</q>
                    ": " <q class="w-agents-inline" dir="auto">{choice.effect}</q>
                </span>
            }.into_any()
        } else {
            view! {
                <strong><q dir="auto">{choice.word}</q></strong>
                <q class="w-agents-cost" dir="auto">{choice.effect}</q>
            }.into_any()
        };
        view! {
            <button type="button" class="w-agents-option" role="radio"
                data-answer=i aria-checked=move || picked().to_string()
                tabindex=move || if selected.get().unwrap_or(0) == i { 0 } else { -1 }
                aria-label=format!("Answer {number}") aria-describedby=id.clone()
                disabled=pending on:click=move |_| pick(i)>
                <span>{(!digits).then(|| view! { <kbd aria-hidden="true">{number}</kbd> })}</span>
                <span id=id.clone()>{text}</span>
            </button>
        }
    }).collect_view();
    let instructions = if count == 0 {
        "Type it into the gap."
    } else if digits {
        "Type it into the gap, or take one with ↑ ↓."
    } else {
        "Or just type: your own words."
    };
    let context = lines::show(
        q.clone(),
        &who,
        Signal::derive(move || draft.with(Draft::preview)),
        people,
    );
    let outdated = (!q.outdated.is_empty()).then(|| {
        let files = q.outdated.join(", ");
        view! { <p role="status">"Changed since the agent asked: " <bdi>{files}</bdi> "."</p> }
    });
    let (asks, stop_whom, scope) = if n == 1 {
        (
            if run.by == RunAgent::Practice && crew.sample.is_none() {
                "The practice agent asks".into()
            } else {
                format!("{who} asks")
            },
            who.clone(),
            "It can only change its copy.",
        )
    } else {
        (
            format!("{n} agents ask"),
            format!("all {n}"),
            "They can only change their copies.",
        )
    };
    let shared = n > 1 && crew.sample.is_none();
    view! {
        <section class="w-agents-pair" aria-label="A question" data-keys="own" on:keydown=key>
            <div class="w-agents-roll w-agents-stack">
                <p><strong>{asks}</strong></p>
                {if n == 1 { super::model(&run.by) } else { None }}
                {(!shared).then(|| view! { <p>"At " {began} " you said: " <bdi>{run.task}</bdi></p> })}
                {if n == 1 {
                    view! { <p class="w-agents-said"><q dir="auto">{q.doing.0}</q></p> }.into_any()
                } else if crew.sample.is_some() {
                    view! { <p>"Each of them does one part of it. All need to know this, so you’re asked once."</p> }.into_any()
                } else {
                    view! { <p>"All ask about the same lines and offer the same choices."</p> }.into_any()
                }}
                {outdated}
                <h2 class="w-agents-sentence">
                    <q><bdi>{q.before.0}</bdi>
                        <input class="gap" node_ref=gap data-first data-field="answer"
                            type="text" aria-label="Your answer" spellcheck="false" autocomplete="off"
                            maxlength="4000" readonly=pending prop:value=move || draft.with(|d| d.text.clone())
                            on:input=move |e| type_in(event_target_value(&e)) />
                    <bdi>{q.after.0}</bdi></q>
                </h2>
                <div class="choices" role="radiogroup" aria-label="Answers">{rows}</div>
                <p class="w-agents-quiet">{instructions}</p>
                <p>{if n == 1 { who } else { "The first".into() }} " has waited since " {when} {duration} ". "
                    {(!shared).then(|| view! { <q dir="auto">{q.waiting.0}</q> })}
                </p>
            </div>
            {context}
            <footer class="w-agents-actions">
                <button class="primary" disabled=pending
                    aria-disabled=move || draft.with(|d| d.reply().is_none()).to_string()
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { answer(); }>
                    <Keys of="Enter" attr:class="w-agents-enter" attr:aria-hidden="true" /> {if n == 1 { "Answer".into() } else { format!("Answer all {n}") }}
                </button>
                <button class="secondary" aria-keyshortcuts=keys::spoken("F9") disabled=pending on:click=move |e| if e.is_trusted() { stop(); }>
                    <Keys of="F9" attr:aria-hidden="true" /> "Stop " {stop_whom}
                </button>
                <small>{scope}</small>
                <span role="status">{move || if pending() { "Sending…" } else { nudge.get() }}</span>
                <button class="secondary w-agents-back" on:click=move |_| world.close(thing)>
                    "Back to your line"
                </button>
            </footer>
        </section>
    }.into_any()
}

pub(super) fn trusted(e: &KeyboardEvent) -> bool {
    e.is_trusted() && !e.is_composing() && e.key_code() != 229
}

pub(super) fn plain(e: &KeyboardEvent) -> bool {
    trusted(e) && !e.ctrl_key() && !e.meta_key() && !e.alt_key()
}

fn outcome(
    crew: Crew,
    thing: Thing,
    run: Run,
    group: Group,
    q: RunQuestion,
    draft: Draft,
) -> AnyView {
    let clock = crew.clock();
    let who = crew.name(&run);
    let resume = (run.state == akash_proto::RunState::Stopped).then(|| {
        let who = if group.count() > 1 { "them".into() } else { who.clone() };
        view! {
            <button class="secondary" aria-keyshortcuts=keys::spoken("F9") on:click=move |e| if e.is_trusted() { crew.toggle_question(); }>
                <Keys of="F9" attr:aria-hidden="true" /> "Let " {who} " go on"
            </button>
        }
    });
    let context = lines::show(
        q.clone(),
        &who,
        Signal::stored(None),
        together::others(crew, &group),
    );
    // The answer can be used before the result is ready. Follow that run
    // without replacing the receipt or moving the person's focus.
    let review =
        (group.count() == 1 && matches!(q.state, QuestionState::Answered { .. })).then(|| {
            let id = StoredValue::new(run.run_id);
            let action = Memo::new(move |_| {
                crew.runs.with(|runs| {
                    let run = runs
                        .iter()
                        .find(|run| id.with_value(|id| run.run_id == *id))?;
                    super::review::action(run)
                })
            });
            move || {
                action.get().map(|label| {
                    view! {
                        <button class="secondary" on:click=move |_| {
                            crew.world.close(thing);
                            crew.world.run(Deed::ReviewRun { run: id.get_value() });
                        }>{label}</button>
                    }
                })
            }
        });
    let (text, told) = match q.state {
        QuestionState::Open => unreachable!(),
        QuestionState::LookingAgain { path, .. } => (
            draft.text,
            view! {
                <p role="status"><bdi>{path}</bdi> " changed. " {who} " is looking again."</p>
            }
            .into_any(),
        ),
        QuestionState::Found { answer, place, .. } => (
            answer.0,
            view! {
                <p role="status">
                    {who} " found this itself: " <bdi>{place.path}</bdi> ", line " {place.line} "."
                </p>
            }
            .into_any(),
        ),
        QuestionState::Answered {
            at_ms,
            answer,
            read_ms,
            used,
        } => {
            let word = |choice: u32| {
                q.choices
                    .get(choice as usize)
                    .map(|c| c.answer.0.clone())
                    .unwrap_or_else(|| format!("Answer {}", choice.saturating_add(1)))
            };
            let when = clock.stamp(at_ms);
            let decision = if answer == RunReply::Agent {
                format!("You let {who} decide at {when}.")
            } else {
                format!("You decided this at {when}.")
            };
            let text = match answer {
                RunReply::Words { text } => text,
                RunReply::Choice { choice } => word(choice),
                RunReply::Agent => word(0),
            };
            let status = match (used, read_ms) {
                (Some(place), _) => format!(
                    "It’s in {who}’s copy now: {}, line {}.",
                    place.path, place.line
                ),
                (_, Some(read)) => format!("{who} read it at {}.", clock.stamp(read)),
                _ => format!("{who} hasn’t read it yet."),
            };
            (
                text,
                view! { <p>{decision} " " <span role="status">{status}</span></p> }.into_any(),
            )
        }

        QuestionState::Withdrawn { why, path, .. } => {
            let unsent = draft.reply().map(|_| {
                let action = if draft.picked.is_some() { "picked" } else { "written" };
                view! { <p>"You had " {action} " " <q class="w-agents-inline" dir="auto">{draft.text}</q> ". That was never sent."</p> }
            });
            let path = path.filter(|path| !why.contains(path));
            (String::new(), view! {
                <p role="status"><strong>"You don’t need to answer this any more."</strong><br />{why}</p>
                {path.map(|p| view! { <p><bdi>{p}</bdi></p> })}
                {unsent}
            }.into_any())
        }
    };
    view! {
        <section class="w-agents-pair" aria-label="What became of your answer"
            on:keydown=move |e| if super::held_enter(&e) { e.prevent_default(); }>
            <div class="w-agents-roll w-agents-stack">
                <strong>{run.project}</strong>
                <h2 class="w-agents-sentence">
                    <q><bdi>{q.before.0}</bdi><mark class="gap"><bdi>{text}</bdi></mark><bdi>{q.after.0}</bdi></q>
                </h2>
                {told}
            </div>
            {context}
            <footer class="w-agents-actions">
                <button class="primary" data-first on:click=move |_| crew.world.close(thing)>
                    "Back to your line"
                </button>
                {resume}
                {review}
            </footer>
        </section>
    }.into_any()
}

#[cfg(test)]
mod tests {
    use super::super::Asked;
    use super::*;
    use akash_proto::QuestionId;

    #[test]
    fn a_second_look_keeps_the_draft_but_invalidates_the_old_button() {
        let mut run = sample::kite();
        let asked = Asked::of(&run).unwrap();
        let answer = RunAnswer {
            run_id: run.run_id.clone(),
            question_id: asked.first.clone(),
            answer: RunReply::Choice { choice: 1 },
        };
        let q = run.question.as_mut().unwrap();
        assert!(valid(q, &answer));
        q.state = QuestionState::LookingAgain {
            since_ms: 1,
            path: "swap.ts".into(),
        };
        assert!(!valid(q, &answer));
        q.state = QuestionState::Open;
        q.question_id = QuestionId("second".into());
        assert!(!valid(q, &answer));
        assert!(asked.find(&[run]).is_some());
    }

    #[test]
    fn no_suggestion_no_delegation_and_numeric_words_are_typed() {
        let run = sample::kite();
        let mut q = run.question.unwrap();
        let answer = RunAnswer {
            run_id: run.run_id,
            question_id: q.question_id.clone(),
            answer: RunReply::Agent,
        };
        assert!(valid(&q, &answer));
        assert_eq!(answers(&q).last().unwrap().word, q.choices[0].answer.0);
        assert!(!numeric(&q));
        q.suggestion = None;
        q.choices[1].answer.0 = "13:00".into();
        assert!(!valid(&q, &answer));
        assert!(numeric(&q));
        assert!(
            answers(&q)
                .iter()
                .all(|option| option.reply != RunReply::Agent)
        );
    }
}
