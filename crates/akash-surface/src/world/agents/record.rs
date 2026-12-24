//! One agent, at the step that made a picture or asked for a decision.

use akash_proto::{
    Made, MadeList, MadeQuery, MessageState, Run, RunId, RunMessage, RunState, RunStep, RunStepKind,
};
use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{
    Asked, Body, Crew, New, Thing, World, areas, focus, follow, keys, messages, pictures, question,
    reader, review, tree,
};
use crate::{
    canvas::cards::format::{Clock, typeset},
    live,
    world::work::diff::source_text,
};

pub fn open_agent(world: World, id: RunId, step: Option<u32>) {
    let crew = Crew::of(world);
    let Some(run) = crew.find(&id) else {
        return world.trouble("That agent isn’t here any more.");
    };
    let new = New {
        id: format!("agents/record/{}", id.0),
        title: crew.label(&run),
        line: run.project.clone(),
        body: areas::Body::Agents(Body::Record {
            width: super::panel_width(world),
            id,
            step,
        }),
    };
    let thing = crew.open(crew.project(&run), new);
    if let Some(seq) = step {
        focus::to_field(world, thing, format!("step-{seq}"));
    }
}

// A reflection carries its own heading and, sometimes, a second paragraph.
fn words(step: &RunStep) -> Option<(&str, Option<&str>)> {
    let said = step.said.as_ref()?.0.trim();
    if said.is_empty() {
        return None;
    }
    let (heading, more) = if reflection(step) {
        said.split_once("\n\n").unwrap_or((said, ""))
    } else {
        (step.text.as_str(), said)
    };
    let more = more.trim();
    Some((
        heading,
        (!more.is_empty() && more != heading).then_some(more),
    ))
}

fn reflection(step: &RunStep) -> bool {
    matches!(step.kind, RunStepKind::Thought | RunStepKind::Said) && step.run.is_none()
}

pub(super) fn line(step: &RunStep) -> String {
    if reflection(step)
        && let Some((heading, _)) = words(step)
    {
        return format!("“{}”", typeset(heading));
    }
    match &step.path {
        Some(path) if !step.text.contains(path) => format!("{} {path}", step.text),
        _ => step.text.clone(),
    }
}

// Recording the step and opening its question are separate events. Their clocks needn't agree.
fn question_step(steps: &[RunStep]) -> Option<u32> {
    steps
        .iter()
        .rev()
        .find(|step| step.kind == RunStepKind::Asked)
        .map(|step| step.seq)
}

fn start(run: &Run, steps: &[RunStep]) -> Option<u32> {
    if question::waiting(run).is_some()
        && let Some(seq) = question_step(steps)
    {
        return Some(seq);
    }
    steps
        .iter()
        .find(|s| s.seq == run.last.seq)
        .or_else(|| steps.last())
        .map(|s| s.seq)
}

// The list for a run includes descendants. A step number only means something within its maker.
fn own(made: &Made, run: &RunId, step: u32) -> bool {
    made.step == step && made.by.last().is_some_and(|maker| maker.run_id == *run)
}

fn made_at(run: &RunId, step: u32, made: &[Made]) -> Vec<Made> {
    made.iter().filter(|m| own(m, run, step)).cloned().collect()
}

#[component]
pub(super) fn Record(crew: Crew, thing: Thing, id: RunId, step: Option<u32>) -> impl IntoView {
    let world = crew.world;
    super::fit_panel(world, thing);
    let id = StoredValue::new(id);
    let current = Memo::new(move |_| reader::one(world, &id.get_value()));
    let Some(run) = current.get_untracked() else {
        return view! { <p role="status">"That agent isn’t here any more."</p> }.into_any();
    };
    let count = Memo::new(move |_| current.with(|r| r.as_ref().map(|r| r.steps)));
    let again = RwSignal::new(0_u32);
    let detail = follow::details(crew, id, count, again);
    let steps = Memo::new(move |_| {
        detail.with(|d| {
            d.as_ref()
                .and_then(|d| d.as_ref().ok())
                .map(|d| d.steps.clone())
                .unwrap_or_default()
        })
    });
    let at = RwSignal::new(step);
    let near = RwSignal::new(false);
    let list = NodeRef::<html::Ol>::new();
    let first = StoredValue::new(true);
    Effect::new(move |_| {
        let here = steps.with(|all| current.with_untracked(|r| start(r.as_ref()?, all)));
        let Some(here) = here else { return };
        if !first.get_value() {
            if at
                .get_untracked()
                .is_some_and(|seq| !steps.with_untracked(|all| all.iter().any(|s| s.seq == seq)))
            {
                at.set(Some(here));
            }
            return;
        }
        first.set_value(false);
        let requested = at.get_untracked().unwrap_or(here);
        let valid = steps.with_untracked(|all| all.iter().any(|s| s.seq == requested));
        let selected = if valid { requested } else { here };
        if !valid {
            world.trouble("That step isn’t here any more. Showing where the agent is now.");
        }
        at.set(Some(selected));
        if world.at.get_untracked().thing == Some(thing.key)
            && !world.asking.is_open()
            && !crew.mail.at_field()
        {
            focus::to_field(world, thing, format!("step-{selected}"));
        }
    });
    tree::keep_in_view(list, move || {
        at.track();
        near.track();
    });
    // The project can finish moving after the first focus attempt. Only recover a
    // missing focus, never take it from a draft, a preview or another decision.
    Effect::new(move |_| {
        if world.view.moving.get() || world.at.get().thing != Some(thing.key) {
            return;
        }
        let Some(seq) = at.get() else { return };
        request_animation_frame(move || {
            if at.try_get_untracked() == Some(Some(seq))
                && world.at.get_untracked().thing == Some(thing.key)
                && !world.asking.is_open()
                && !crew.mail.at_field()
                && document()
                    .active_element()
                    .is_some_and(|el| el.tag_name() == "BODY")
            {
                focus::to_field(world, thing, format!("step-{seq}"));
            }
        });
    });
    let selected = Memo::new(move |_| {
        let seq = at.get()?;
        // Output from a running step changes without a new step number.
        if let Some(step) = current.with(|r| {
            let last = &r.as_ref()?.last;
            (last.seq == seq).then(|| last.clone())
        }) {
            return Some(step);
        }
        steps.with(|all| all.iter().find(|s| s.seq == seq).cloned())
    });
    // A restored question has a fresh revision but still belongs to the same Asked step.
    // Keep its pictures mounted while the replacement step list arrives.
    let asked = Memo::new(
        move |was: Option<&Option<(u32, akash_proto::QuestionId)>>| {
            detail.with(|result| match result {
                Some(Ok(detail)) => Some((
                    question_step(&detail.steps)?,
                    detail.run.question.as_ref()?.first.clone(),
                )),
                None => was.cloned().flatten(),
                Some(Err(_)) => None,
            })
        },
    );
    let on_question = Memo::new(move |_| {
        current.with(|run| {
            let Some(run) = run else { return false };
            let Some(seq) = at.get() else {
                // The stream already has the choices, even before the steps arrive.
                return question::waiting(run).is_some();
            };
            asked.with(|asked| {
                asked.as_ref().is_some_and(|(step, first)| {
                    *step == seq
                        && run
                            .question
                            .as_ref()
                            .is_some_and(|live| live.first == *first)
                })
            })
        })
    });
    let key = move |e: KeyboardEvent| {
        if !question::trusted(&e) || e.default_prevented() {
            return;
        }
        if super::held_enter(&e) || super::picture_key(world, &e) {
            e.prevent_default();
            return;
        }
        if messages::type_here(crew, &e) || !question::plain(&e) {
            return;
        }
        match e.key().as_str() {
            "ArrowDown" | "ArrowUp" => {
                if let Some(list) = list.get_untracked() {
                    tree::move_by(&list, e.key() == "ArrowDown");
                }
            }
            "ArrowRight" => near.set(true),
            "ArrowLeft" if near.get_untracked() => near.set(false),
            "ArrowLeft" | "Escape" if !e.repeat() => crew.back(thing),
            _ => return,
        }
        e.prevent_default();
    };
    let clock = crew.clock();
    let scope = follow::reach(&run);
    let sheet = thing.id.with_value(|id| id == super::ATTENTION);
    let behind = move || !sheet && reader::deciding(world);
    let status = move || {
        current.with(|run| {
            let run = run.as_ref()?;
            Some(tree::now(crew, run).unwrap_or_else(|| run.because.clone()))
        })
    };
    let action = Memo::new(move |_| {
        current.with(|r| {
            let run = r.as_ref()?;
            follow::can_toggle(run).then(|| match run.state {
                RunState::Working | RunState::NeedsYou => format!("Stop {}", run.name),
                _ => format!("Let {} go on", run.name),
            })
        })
    });
    let pending = move || {
        crew.pending
            .with(|busy| id.with_value(|id| busy.contains(id)))
    };
    let waiting = move || current.with(|run| run.as_ref().is_some_and(review::waiting));
    let error = move || {
        detail.with(|d| match d {
        None => Some(view! { <p role="status">"Getting the steps…"</p> }.into_any()),
        Some(Err(why)) => Some(view! {
            <p role="alert">{why.clone()}</p>
            <button class="link" on:click=move |_| again.update(|n| *n += 1)>"Try again"</button>
        }.into_any()),
        Some(Ok(detail)) if detail.steps.is_empty() => Some(view! { <p role="status">"No steps yet."</p> }.into_any()),
        Some(Ok(_)) => None,
    })
    };
    let letters = Memo::new(move |_| {
        current.with(|r| r.as_ref().map(|r| r.messages.clone()).unwrap_or_default())
    });
    view! {
        <section class="w-agents-pair w-agents-record" data-testid="agent-record"
            data-message-run=id.get_value().0 inert=behind
            data-closer=near on:keydown=key>
            <div class="w-agents-roll w-agents-stack">
                <p class="w-agents-now" role="status">{status}</p>
                {crew.task(&run)}
                <small>{clock.stamp(run.started_ms)} " · " {scope}</small>
                {error}
                <ol class="w-agents-steps" node_ref=list aria-label="Steps">
                    <For each=move || steps.get() key=|step| step.seq children=move |step| {
                        let seq = step.seq;
                        let active = move || at.get() == Some(seq);
                        let more = words(&step).and_then(|(_, more)| more).filter(|_| reflection(&step)).map(str::to_owned);
                        view! {
                            <li data-current=active>
                                <time>{clock.stamp(step.at_ms)}</time>
                                <div>
                                    <button class="link" data-field=format!("step-{seq}")
                                        data-first=active aria-current=move || active().to_string()
                                        tabindex=move || if active() { 0 } else { -1 }
                                        on:focus=move |_| at.set(Some(seq)) on:click=move |_| at.set(Some(seq))>
                                        <bdi>{line(&step)}</bdi>
                                    </button>
                                    {more.map(|more| view! { <q class="w-agents-inline" dir="auto" hidden=move || !near.get()>{more}</q> })}
                                </div>
                            </li>
                        }
                    } />
                </ol>
                {move || (!letters.with(Vec::is_empty)).then(|| view! {
                    <section aria-label="Messages" class="w-agents-stack">
                        <strong>"Messages"</strong>
                        {letters.get().into_iter().map(|m| letter(crew, m, clock)).collect_view()}
                    </section>
                })}
            </div>
            <div class="w-agents-roll w-agents-stack w-agents-result" data-picture-keys>
                <ResultOf crew id current selected on_question />
            </div>
            <footer class="w-agents-actions" hidden=behind>
                <button class="link" on:click=move |_| near.update(|more| *more = !*more)>
                    {move || if near.get() { "Less of each ←" } else { "More of each →" }}
                </button>
                <button class="link" on:click=move |_| messages::direct(crew, id.get_value())>
                    "Write to " {crew.name(&run)} <keys::Keys of="Ctrl K" />
                </button>
                {move || action.get().map(|label| view! {
                    <button class="secondary" disabled=pending aria-keyshortcuts=keys::spoken("F9")
                        on:click=move |e| if e.is_trusted() && e.detail() < 2 { crew.toggle(id.get_value()); }>
                        {label} <keys::Keys of="F9" />
                    </button>
                })}
                <Show when=waiting>
                    <button class="primary" on:click=move |_| review::open(crew, &id.get_value())>"Review the result"</button>
                </Show>
                <button class="link w-agents-back" on:click=move |_| crew.back(thing)>
                    <keys::Keys of="Esc" /> "Back"
                </button>
            </footer>
        </section>
    }.into_any()
}

fn letter(crew: Crew, message: RunMessage, clock: Clock) -> impl IntoView {
    let who = match message.from {
        None => "You".into(),
        Some(id) => crew
            .find(&id)
            .map_or_else(|| "Another agent".into(), |run| crew.name(&run)),
    };
    let reply = match &message.state {
        MessageState::Answered { answer, .. } => Some(answer.0.clone()),
        _ => None,
    };
    view! {
        <p>
            <small>{who} " · " {clock.stamp(message.at_ms)} " · " {messages::Delivery::Known(message.state).line(clock)}</small>
            <br /><q class="w-agents-inline" dir="auto">{message.text}</q>
            {reply.map(|reply| view! { <br /> "Reply: " <q class="w-agents-inline" dir="auto">{reply}</q> })}
        </p>
    }
}

#[component]
fn ResultOf(
    crew: Crew,
    id: StoredValue<RunId>,
    current: Memo<Option<Run>>,
    selected: Memo<Option<RunStep>>,
    on_question: Memo<bool>,
) -> impl IntoView {
    let made = Memo::new(move |_| {
        current.with(|r| {
            let run = r.as_ref()?;
            Some((run.made, run.newest.clone()))
        })
    });
    let older = RwSignal::new(Ok::<Vec<Made>, String>(Vec::new()));
    Effect::new(move |_| {
        let revision = crew.restored.get();
        older.set(Ok(Vec::new()));
        let Some((count, latest)) = made.get() else {
            return;
        };
        if count <= 1 {
            return;
        }
        let request = MadeQuery {
            run_id: Some(id.get_value()),
            limit: Some(200),
            ..Default::default()
        };
        spawn_local(async move {
            let result = live::post::<MadeList>("/api/run/made", &request, None).await;
            if crew.restored.try_get_untracked() == Some(revision)
                && made.try_get_untracked() == Some(Some((count, latest)))
            {
                older.set(result.map(|list| list.made).map_err(|e| e.message));
            }
        });
    });
    let question = Memo::new(move |_| {
        if !on_question.get() {
            return None;
        }
        current.with(|r| {
            let run = r.as_ref()?;
            let q = run.question.as_ref()?;
            Some((
                q.sentence(),
                q.suggestion.clone(),
                q.waiting.clone(),
                Asked::of(run)?,
                pictures::choices(run),
            ))
        })
    });
    let asking = move || current.with(|r| r.as_ref().and_then(question::waiting).is_some());
    let pictures = Memo::new(move |_| {
        let seq = selected.with(|s| Some(s.as_ref()?.seq))?;
        let id = id.get_value();
        let (_, latest) = made.get()?;
        let mut matches = older
            .with(|older| older.as_ref().ok().map(|all| made_at(&id, seq, all)))
            .unwrap_or_default();
        if let Some(made) = latest.filter(|m| own(m, &id, seq))
            && !matches.iter().any(|m| m.made_id == made.made_id)
        {
            matches.insert(0, made);
        }
        Some(matches)
    });
    let current_words = Memo::new(move |_| {
        current.with(|r| {
            let run = r.as_ref()?;
            let step = selected.get();
            if let Some(step) = &step
                && step.seq != run.last.seq
            {
                return None;
            }
            let said = run
                .saying
                .as_ref()
                .or(run.report.as_ref())
                .or(run.summary.as_ref())?;
            (step.as_ref().and_then(|s| s.said.as_ref()) != Some(said)).then(|| said.clone())
        })
    });
    view! {
        {move || question.get().map(|(sentence, suggestion, waiting, asked, pair)| {
            view! {
                <h2 class="w-agents-sentence"><q class="w-agents-inline" dir="auto">{typeset(&sentence)}</q></h2>
                {suggestion.filter(|_| pair.is_none()).map(|why| view! {
                    <p>{move || if asking() {
                        view! { <q class="w-agents-inline" dir="auto">{why.0.clone()}</q> }.into_any()
                    } else {
                        current.with(|r| r.as_ref().map(|run| run.because.clone())).into_any()
                    }}</p>
                })}
                {if let Some(pictures) = pair {
                    view! { <pictures::Pair run=id.get_value() pictures /> }.into_any()
                } else {
                    view! {
                        <button class="link" on:click=move |_| crew.show(asked.clone())>
                            {move || if asking() { "Answer the question" } else { "See the question" }}
                        </button>
                    }.into_any()
                }}
                {move || asking().then(|| view! {
                    <p class="w-agents-quiet"><q class="w-agents-inline" dir="auto">{waiting.0.clone()}</q></p>
                })}
            }
        })}
        {move || selected.get().map(|step| {
            let more = words(&step).and_then(|(_, more)| more).filter(|_| !reflection(&step)).map(str::to_owned);
            let other = step.run.and_then(|who| crew.find(&who));
            view! {
                {other.map(|other| {
                    let name = crew.name(&other);
                    view! {
                        <button class="link" on:click=move |_| open_agent(crew.world, other.run_id.clone(), None)>
                            "Follow " {name}
                        </button>
                    }
                })}
                {step.shows.map(|output| view! { <pre dir="ltr"><code>{source_text(&output)}</code></pre> })}
                {more.map(|more| view! {
                    <p class="w-agents-said"><q class="w-agents-inline" dir="auto">{more}</q></p>
                })}
            }
        })}
        {move || pictures.get().map(|pictures| pictures.into_iter().map(|made| {
            let title = pictures::title(&made);
            let why = made.says.clone();
            view! {
                <figure>
                    <pictures::Thumbnail made />
                    <figcaption><bdi>{title}</bdi> {why.map(|why| view! { <q class="w-agents-inline" dir="auto">{why.0}</q> })}</figcaption>
                </figure>
            }
        }).collect_view())}
        {move || older.with(|list| list.as_ref().err().map(|why| view! { <p role="alert">{why.clone()}</p> }))}
        {move || current_words.get().filter(|_| question.with(Option::is_none)).map(|said| view! {
            <q class="w-agents-inline" dir="auto">{said.0}</q>
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::sample;
    use akash_proto::Said;

    #[test]
    fn a_reflection_keeps_its_heading_and_grows_only_the_distinct_paragraph() {
        let mut step = sample::kite().last;
        step.kind = RunStepKind::Thought;
        step.run = None;
        step.said = Some(Said("The tide\n\nIt comes in slowly.".into()));
        assert_eq!(
            words(&step),
            Some(("The tide", Some("It comes in slowly.")))
        );
        step.said = Some(Said("The tide\n\nThe tide".into()));
        assert_eq!(words(&step), Some(("The tide", None)));
    }

    #[test]
    fn opens_at_the_question_not_a_later_message_or_an_earlier_question() {
        let mut run = sample::kite();
        let mut asked = run.last.clone();
        asked.at_ms = run.question.as_ref().unwrap().asked_ms - 3;
        asked.kind = RunStepKind::Asked;
        asked.seq = 2;
        let old = RunStep {
            seq: 1,
            at_ms: asked.at_ms - 1,
            ..asked.clone()
        };
        run.last = RunStep {
            seq: 3,
            kind: RunStepKind::Told,
            ..asked.clone()
        };
        let steps = [old, asked, run.last.clone()];
        assert_eq!(start(&run, &steps), Some(2));
        run.state = RunState::Working;
        assert_eq!(start(&run, &steps), Some(3));
    }
}
