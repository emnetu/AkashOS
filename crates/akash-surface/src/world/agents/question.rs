use akash_proto::{Deed, QuestionOutcome, Run, RunAnswer, RunPlace, RunQuestion, RunReply};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{HtmlInputElement, KeyboardEvent};

use super::{Asked, Crew, Thing, sample};

#[derive(Clone, Default)]
pub(super) struct Draft {
    text: String,
    pick: Option<u32>,
}

impl Draft {
    fn reply(&self) -> Option<RunReply> {
        if let Some(choice) = self.pick {
            Some(RunReply::Choice { choice })
        } else {
            let text = self.text.trim();
            (!text.is_empty()).then(|| RunReply::Words { text: text.into() })
        }
    }
}

pub(super) fn valid(question: &RunQuestion, reply: &RunReply) -> bool {
    match reply {
        RunReply::Choice { choice } => question.choices.get(*choice as usize).is_some(),
        RunReply::Words { text } => !text.trim().is_empty(),
    }
}

fn numeric(question: &RunQuestion) -> bool {
    question
        .choices
        .iter()
        .any(|c| c.answer.0.starts_with(|c: char| c.is_ascii_digit()))
}

fn sentence(text: &str) -> (String, String) {
    match text.split_once("‹›") {
        Some((before, after)) => (before.into(), after.into()),
        None => (format!("{text} "), String::new()),
    }
}

#[component]
pub(super) fn Question(crew: Crew, thing: Thing) -> impl IntoView {
    // A new word in another agent's report mustn't replace the input or move its caret.
    let shown = Memo::new(move |_| {
        let asked = crew.current.get()?;
        let question = crew.runs.with(|runs| asked.find(runs).cloned())?;
        Some((asked, question))
    });
    move || {
        let Some((asked, q)) = shown.get() else {
            return view! {
                <p class="w-agents-roll" role="status" tabindex="-1" data-first>
                    "That question isn’t here any more."
                </p>
            }
            .into_any();
        };
        let run = crew
            .runs
            .with_untracked(|runs| runs.iter().find(|r| r.run_id == asked.run).cloned());
        let Some(run) = run else {
            return ().into_any();
        };
        let draft = crew
            .drafts
            .with_value(|drafts| drafts.get(&asked).cloned().unwrap_or_default());
        match q.outcome.clone() {
            Some(outcome) => closed(crew, thing, run, q, outcome, draft),
            None => open(crew, thing, run, asked, q, draft),
        }
    }
}

fn open(crew: Crew, thing: Thing, run: Run, asked: Asked, q: RunQuestion, was: Draft) -> AnyView {
    let world = crew.world;
    let who = crew.name(&run);
    let clock = crew.clock();
    let when = clock.stamp(q.asked_ms);
    let began = clock.stamp(run.started_ms);
    let digits = numeric(&q);
    let count = q.choices.len() as u32;
    let (before, after) = sentence(&q.question.0);
    let asked = StoredValue::new(asked);
    let draft = RwSignal::new(was);
    let nudge = RwSignal::new("");
    let gap = NodeRef::<html::Input>::new();
    let update = move |new: Draft| {
        nudge.set("");
        crew.drafts.update_value(|drafts| {
            drafts.insert(asked.get_value(), new.clone());
        });
        draft.set(new);
    };
    let choices = StoredValue::new(q.choices);
    let pick = move |i: u32| {
        let word =
            choices.with_value(|choices| choices.get(i as usize).map(|c| c.answer.0.clone()));
        if let Some(text) = word {
            update(Draft {
                pick: Some(i),
                text,
            });
            if let Some(gap) = gap.get_untracked() {
                let _ = gap.focus();
            }
        }
    };
    let type_in = move |text: String| {
        let pick = choices.with_value(|choices| {
            choices
                .iter()
                .position(|c| c.answer.0 == text.trim())
                .map(|i| i as u32)
        });
        update(Draft { text, pick });
    };
    let answer = move || {
        let Some(answer) = draft.with_untracked(Draft::reply) else {
            nudge.set("Pick one, or type.");
            return;
        };
        let Asked { run, question } = asked.get_value();
        match answer {
            RunReply::Choice { choice } => world.run(Deed::AnswerRun {
                run,
                question,
                choice,
            }),
            RunReply::Words { .. } => crew.answer(RunAnswer {
                run_id: run,
                question_id: question,
                answer,
            }),
        }
    };
    let stop = move || {
        world.run(Deed::StopRun {
            run: asked.get_value().run,
        })
    };
    let key = move |e: KeyboardEvent| {
        if !e.is_trusted()
            || e.is_composing()
            || e.key_code() == 229
            || e.ctrl_key()
            || e.meta_key()
            || e.alt_key()
        {
            return;
        }
        let input = e
            .target()
            .is_some_and(|t| t.is_instance_of::<HtmlInputElement>());
        let (picked, writing) =
            draft.with_untracked(|d| (d.pick, d.pick.is_none() && !d.text.is_empty()));
        match e.key().as_str() {
            "Escape" => world.close(thing),
            "F9" => {
                if !e.repeat() {
                    stop();
                }
            }
            "Enter" if input => {
                if !e.repeat() {
                    answer();
                }
            }
            "ArrowDown" if input && !writing && count > 0 => {
                pick(picked.map_or(0, |at| (at + 1).min(count - 1)));
            }
            "ArrowUp" if input && !writing && count > 0 => {
                pick(picked.map_or(count - 1, |at| at.saturating_sub(1)));
            }
            digit if !digits && !writing && matches!(digit.as_bytes(), [b'1'..=b'9']) => {
                pick(u32::from(digit.as_bytes()[0] - b'1'));
            }
            _ => return,
        }
        e.prevent_default();
    };
    let rows = choices
        .get_value()
        .into_iter()
        .enumerate()
        .map(|(i, choice)| {
            let id = format!("answer-{}-{i}", thing.key);
            let i = i as u32;
            let number = i + 1;
            let picked = move || draft.with(|d| d.pick == Some(i));
            view! {
                <div class="w-agents-option" data-picked=picked>
                    <label>
                        <input
                            type="radio"
                            name=format!("answers-{}", thing.key)
                            aria-label=format!("Answer {number}")
                            aria-describedby=id.clone()
                            prop:checked=picked
                            on:change=move |_| pick(i)
                        />
                        {(!digits).then(|| view! { <kbd aria-hidden="true">{number}</kbd> })}
                    </label>
                    <span id=id>
                        <strong><q dir="auto">{choice.answer.0}</q></strong>
                        <q class="w-agents-cost" dir="auto">{choice.effect.0}</q>
                    </span>
                </div>
            }
        })
        .collect_view();
    let instructions = if count == 0 {
        "Type it into the gap."
    } else if digits {
        "Type it into the gap, or take one with ↑ ↓."
    } else {
        "Or just type: your own words."
    };
    let lines = lines(
        q.place,
        crew.sample,
        Signal::derive(move || draft.with(|d| d.pick)),
    );
    view! {
        <section class="w-agents-pair" aria-label="A question" data-keys="own" on:keydown=key>
            <div class="w-agents-roll w-agents-stack">
                <p><strong>{run.project}</strong> " " {who.clone()} " asks"</p>
                <p>"At " {began} " you said: " <q dir="auto">{run.task}</q></p>
                <p class="w-agents-said"><q dir="auto">{q.doing.0}</q></p>
                <h2 class="w-agents-sentence">
                    <q><bdi>{before}</bdi>
                        <input
                            class="w-agents-gap"
                            node_ref=gap
                            data-first
                            data-field="answer"
                            type="text"
                            aria-label="Your answer"
                            spellcheck="false"
                            autocomplete="off"
                            prop:value=move || draft.with(|d| d.text.clone())
                            on:input=move |e| type_in(event_target_value(&e))
                        />
                    <bdi>{after}</bdi></q>
                </h2>
                <div role="radiogroup" aria-label="Answers">{rows}</div>
                <p class="w-agents-quiet">{instructions}</p>
                <p>{who.clone()} " has waited since " {when} ". " <q dir="auto">{q.waiting.0}</q></p>
            </div>
            {lines}
            <footer class="w-agents-actions">
                <button
                    class="w-agents-go"
                    aria-keyshortcuts="Enter"
                    aria-disabled=move || draft.with(|d| d.reply().is_none()).to_string()
                    on:click=move |e| if e.is_trusted() { answer(); }
                >
                    <kbd aria-hidden="true">"Enter"</kbd> "Answer"
                </button>
                <button aria-keyshortcuts="F9" on:click=move |e| if e.is_trusted() { stop(); }>
                    <kbd aria-hidden="true">"F9"</kbd> "Stop " {who}
                </button>
                <span role="status">{nudge}</span>
                <button class="w-agents-back" on:click=move |_| world.close(thing)>
                    <kbd aria-hidden="true">"Esc"</kbd> "Back to your line"
                </button>
            </footer>
        </section>
    }.into_any()
}

fn closed(
    crew: Crew,
    thing: Thing,
    run: Run,
    q: RunQuestion,
    outcome: QuestionOutcome,
    draft: Draft,
) -> AnyView {
    let (before, after) = sentence(&q.question.0);
    let clock = crew.clock();
    let (text, pick, told) = match outcome {
        QuestionOutcome::Answered { at_ms, answer } => {
            let (text, pick) = match answer {
                RunReply::Words { text } => (text, None),
                RunReply::Choice { choice } => {
                    let word = q
                        .choices
                        .get(choice as usize)
                        .map(|c| c.answer.0.clone())
                        .unwrap_or_else(|| format!("Answer {}", choice.saturating_add(1)));
                    (word, Some(choice))
                }
            };
            let when = clock.stamp(at_ms);
            let status = move || {
                crew.runs.with(|runs| {
                    runs.iter()
                        .find(|r| r.run_id == run.run_id)
                        .map(|r| r.because.clone())
                })
            };
            (
                text,
                pick,
                view! { <p role="status">"You decided this at " {when} ". " {status}</p> }
                    .into_any(),
            )
        }
        QuestionOutcome::Withdrawn { why, .. } => {
            let unsent = draft.reply().map(|_| {
                let action = if draft.pick.is_some() { "picked" } else { "written" };
                view! { <p>"You had " {action} " " <q dir="auto">{draft.text}</q> ". That was never sent."</p> }
            });
            (String::new(), None, view! {
                <p role="status"><strong>"You don’t need to answer this any more."</strong><br />{why}</p>
                {unsent}
            }.into_any())
        }
    };
    let lines = lines(q.place, crew.sample, Signal::stored(pick));
    crew.refocus(thing);
    view! {
        <section class="w-agents-pair" aria-label="What became of your answer">
            <div class="w-agents-roll w-agents-stack">
                <strong>{run.project}</strong>
                <h2 class="w-agents-sentence">
                    <q><bdi>{before}</bdi><mark><bdi>{text}</bdi></mark><bdi>{after}</bdi></q>
                </h2>
                {told}
            </div>
            {lines}
            <footer class="w-agents-actions">
                <button class="w-agents-go" data-first on:click=move |_| crew.world.close(thing)>
                    <kbd aria-hidden="true">"Esc"</kbd> "Back to your line"
                </button>
            </footer>
        </section>
    }
    .into_any()
}

fn lines(
    place: Option<RunPlace>,
    sample: Option<sample::Moment>,
    pick: Signal<Option<u32>>,
) -> AnyView {
    let Some(place) = place else {
        return view! {
            <p class="w-agents-roll w-agents-quiet">"The agent didn’t point to a line."</p>
        }
        .into_any();
    };
    let rows = place
        .lines
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            let n = place.first_line.saturating_add(i as u32);
            let here = n == place.line;
            let text = move || {
                if sample.is_some() && here {
                    sample::preview(&line, pick.get())
                } else {
                    line.clone()
                }
            };
            view! {
                <li data-here=here><span>{n}</span><code dir="ltr">{text}</code></li>
            }
        })
        .collect_view();
    view! {
        <div class="w-agents-roll w-agents-lines" tabindex="0" role="region" aria-label="The lines">
            <p><strong><bdi>{place.path}</bdi></strong> ", line " {place.line} " in the agent’s copy"</p>
            <ol>{rows}</ol>
        </div>
    }.into_any()
}
