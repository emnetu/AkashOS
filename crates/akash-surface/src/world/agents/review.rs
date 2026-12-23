//! Review a snapshot. Only the two explicit decisions send its revision back.

mod decision;
mod evidence;

use std::sync::Arc;

use akash_proto::{
    FileOutcome, Run, RunAgent, RunApply, RunId, RunRef, RunResult, RunResume, RunReview, RunState,
    RunStepKind,
};
use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{Body, Crew, New, Thing, areas, question, sample};
use crate::live;
use decision::Reading;

pub(super) fn available(run: &Run) -> bool {
    match run.state {
        RunState::Ready | RunState::Applied => true,
        RunState::Stopped | RunState::Failed => run.changed > 0,
        _ => false,
    }
}

pub(super) fn open(crew: Crew, id: &RunId) {
    let Some(run) = crew.find(id) else {
        crew.world.trouble("That agent isn’t here any more.");
        return;
    };
    crew.world.open(
        New {
            id: format!("agents/review/{}", id.0),
            title: crew.label(&run),
            line: format!("{} · Result", run.project),
            body: areas::Body::Agents(Body::Review(id.clone())),
        },
        None,
    );
}

enum Page {
    Loading,
    Unavailable(String),
    Reading(Box<Run>, Arc<Reading>),
    Receipt(Box<RunResult>),
}

enum Action {
    Decide(RunApply),
    SendBack(String),
    Undo,
}

#[derive(Clone, Copy)]
struct Desk {
    crew: Crew,
    thing: Thing,
    id: StoredValue<RunId>,
    page: RwSignal<Page>,
    refusal: RwSignal<Option<String>>,
}

impl Desk {
    fn pending(self) -> bool {
        self.crew
            .pending
            .with(|busy| self.id.with_value(|id| busy.contains(id)))
    }

    fn show(self, page: Page) {
        if self.page.try_set(page).is_none() {
            self.crew.refocus(self.thing);
        }
    }

    fn load(self) {
        let run_id = self.id.get_value();
        self.refusal.set(None);
        let Some(run) = self.crew.find(&run_id) else {
            self.show(Page::Unavailable("That agent isn’t here any more.".into()));
            return;
        };
        self.page.set(Page::Loading);
        spawn_local(async move {
            let result = if self.crew.sample.is_some() {
                Ok(sample::review(&run))
            } else {
                let request = RunRef {
                    run_id: run_id.clone(),
                };
                live::post::<RunReview>("/api/run/review", &request, None)
                    .await
                    .map_err(|e| e.message)
            };
            self.show(
                match result.and_then(|review| Reading::new(&run_id, review)) {
                    Ok(read) => Page::Reading(Box::new(run), Arc::new(read)),
                    Err(message) => Page::Unavailable(message),
                },
            );
        });
    }

    fn send(self, action: Action) {
        let crew = self.crew;
        let id = self.id.get_value();
        if crew.sample.is_some() || !crew.begin(&id) {
            return;
        }
        let close = matches!(&action, Action::Decide(request) if request.blocks.is_empty());
        spawn_local(async move {
            let run_id = id.clone();
            let result = match action {
                Action::Decide(request) => live::post("/api/run/apply", &request, None).await,
                Action::Undo => live::post("/api/run/undo", &RunRef { run_id }, None).await,
                Action::SendBack(words) => {
                    let request = RunResume {
                        run_id,
                        words: Some(words),
                        may_change: None,
                    };
                    live::post("/api/run/resume", &request, None)
                        .await
                        .map(|run| RunResult { run, files: vec![] })
                }
            };
            crew.pending.update(|busy| {
                busy.remove(&id);
            });
            let result = result.map_err(|e| e.message).and_then(|reply| {
                crew.received(&id, &reply.run)?;
                Ok(reply)
            });
            let here = crew.world.thing(self.thing.key).is_some();
            match result {
                Ok(reply) => {
                    crew.send_back.update_value(|drafts| {
                        drafts.remove(&id);
                    });
                    if here && !close {
                        self.refusal.set(None);
                        self.show(Page::Receipt(Box::new(reply)));
                    } else {
                        if here {
                            crew.world.close(self.thing);
                        }
                        crew.world.say(reply.run.because, None);
                    }
                }
                Err(message) if here => {
                    self.refusal.set(Some(message));
                    self.crew.refocus(self.thing);
                }
                Err(message) => crew.world.trouble(message),
            }
        });
    }

    fn can_undo(self) -> bool {
        self.crew.runs.with(|runs| {
            self.id
                .with_value(|id| runs.iter().any(|run| run.run_id == *id && run.can_undo))
        })
    }

    fn back(self) -> impl IntoView {
        view! {
            <button class="secondary w-agents-back" on:click=move |_| self.crew.world.close(self.thing)>
                <kbd aria-hidden="true">"Esc"</kbd> "Back to your line"
            </button>
        }
    }

    fn again(self) -> impl IntoView {
        view! {
            <button class="secondary" disabled=move || self.pending() on:click=move |_| self.load()>
                "Review again"
            </button>
        }
    }

    fn undo(self) -> impl IntoView {
        view! {
            <Show when=move || self.can_undo()>
                <button class="primary" aria-keyshortcuts="Alt+Z" aria-label="Undo: Take it out again"
                    disabled=move || self.pending()
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { self.send(Action::Undo); }>
                    <kbd aria-hidden="true">"Alt Z"</kbd> "Take it out again"
                </button>
            </Show>
        }
    }

    fn error(self) -> impl IntoView {
        move || {
            self.refusal.get().map(|message| {
                view! {
                    <p role="alert">{message}</p>
                    {self.again()}
                }
            })
        }
    }
}

#[component]
pub(super) fn Review(crew: Crew, thing: Thing, id: RunId) -> impl IntoView {
    let desk = Desk {
        crew,
        thing,
        id: StoredValue::new(id),
        page: RwSignal::new(Page::Loading),
        refusal: RwSignal::new(None),
    };
    desk.load();
    let key = move |event: KeyboardEvent| {
        if crew.shift_f9(&event) {
            event.prevent_default();
        } else if question::plain(&event) && event.key() == "Escape" {
            event.prevent_default();
            crew.world.close(thing);
        } else if event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.shift_key()
            && event.key().eq_ignore_ascii_case("z")
            && untrack(|| desk.can_undo())
        {
            event.prevent_default();
            if event.is_trusted() && !event.repeat() && !event.is_composing() {
                desk.send(Action::Undo);
            }
        }
    };
    let body = move || {
        desk.page.with(|page| match page {
            Page::Loading => view! {
                <p role="status" class="w-agents-roll" tabindex="-1" data-first>"Getting the result…"</p>
            }.into_any(),
            Page::Unavailable(message) => unavailable(desk, message.clone()),
            Page::Reading(run, read) => ready(desk, run, read.clone()),
            Page::Receipt(result) => receipt(desk, result),
        })
    };
    view! {
        <section class="w-agents-pair w-agents-review" aria-label="Review the result" data-keys="own" on:keydown=key>
            {body}
        </section>
    }
}

fn unavailable(desk: Desk, message: String) -> AnyView {
    view! {
        <p role="alert" class="w-agents-roll" tabindex="-1" data-first>{message}</p>
        <footer class="w-agents-actions">{desk.again()} {desk.back()}</footer>
    }
    .into_any()
}

fn receipt(desk: Desk, result: &RunResult) -> AnyView {
    let sent = (result.run.last.kind == RunStepKind::Resumed).then(|| {
        view! { <p>{result.run.last.text.clone()}</p> }
    });
    let rows = result
        .files
        .iter()
        .map(|file| {
            let line = match &file.result {
                FileOutcome::Applied => "Put in.",
                FileOutcome::Restored => "Taken out.",
                FileOutcome::KeptYours => "Kept your version.",
                FileOutcome::AlreadyThere => "Already there.",
                FileOutcome::LeftOut => "Left out.",
                FileOutcome::Blocked { why } => why,
            };
            view! { <li><bdi>{file.path.clone()}</bdi> " " {line.to_owned()}</li> }
        })
        .collect_view();
    view! {
        <div class="w-agents-roll w-agents-stack" tabindex="0" data-first>
            <p role="status"><strong>{result.run.because.clone()}</strong></p>
            {sent}
            {(!result.files.is_empty()).then(|| view! { <ul aria-label="What changed">{rows}</ul> })}
        </div>
        <footer class="w-agents-actions">
            {desk.undo()}
            <Show when=move || desk.refusal.with(Option::is_none)>
                {desk.again()}
            </Show>
            {desk.error()} {desk.back()}
        </footer>
    }
    .into_any()
}

#[derive(Clone, Copy)]
struct Controls {
    writing: NodeRef<html::Input>,
    accept: bool,
    all: RwSignal<bool>,
    replace: RwSignal<bool>,
    decide: Callback<bool>,
}

fn ready(desk: Desk, run: &Run, read: Arc<Reading>) -> AnyView {
    let steps = run.steps;
    let changed = Memo::new(move |_| {
        desk.crew.runs.with(|runs| {
            !runs
                .iter()
                .any(|run| desk.id.with_value(|id| run.run_id == *id) && run.steps == steps)
        })
    });
    let choose = matches!(
        run.state,
        RunState::Ready | RunState::Stopped | RunState::Failed
    ) && desk.crew.sample.is_none();
    let reason = read.why_not().map(str::to_owned);
    let replace = RwSignal::new(false);
    let controls = Controls {
        writing: NodeRef::new(),
        accept: choose && reason.is_none() && !read.review.blocks.is_empty(),
        all: RwSignal::new(true),
        replace,
        decide: Callback::new({
            let read = read.clone();
            move |all| {
                if choose
                    && !changed.get_untracked()
                    && desk.refusal.with_untracked(Option::is_none)
                    && let Some(request) = read.decision(all, replace.get_untracked())
                {
                    desk.send(Action::Decide(request));
                }
            }
        }),
    };
    let (sentences, proof) = evidence::show(desk, run, &read, controls);
    let practice = run.by == RunAgent::Practice;
    let label = format!("Put it all into {}", run.project);
    view! {
        {sentences}
        {proof}
        <footer class="w-agents-actions">
            {reason.map(|message| view! { <p class="w-agents-reason" role="status">{message}</p> })}
            <Show when=move || choose && !changed.get() && desk.refusal.with(Option::is_none)>
                {decisions(desk, controls, &read, practice, label.clone())}
            </Show>
            <Show when=move || changed.get() && !desk.pending() && desk.refusal.with(Option::is_none)>
                <p role="status">"The run changed. Look again."</p> {desk.again()}
            </Show>
            <Show when=move || desk.pending()><span role="status">"Waiting for the service…"</span></Show>
            {desk.undo()} {desk.error()} {desk.back()}
        </footer>
    }.into_any()
}

fn decisions(
    desk: Desk,
    controls: Controls,
    read: &Reading,
    practice: bool,
    label: String,
) -> impl IntoView + use<> {
    let Controls {
        writing,
        accept,
        all,
        replace,
        decide,
    } = controls;
    let conflicts = !read.conflicts().is_empty();
    let unasked = read
        .parts
        .iter()
        .any(|part| part.sentence.as_ref().is_none_or(|s| s.unasked.is_some()));
    let apply = accept.then(|| {
        let accessible = format!("Apply: {label}");
        view! {
            {unasked.then(|| view! {
                <p class="w-agents-reason"><strong>"Putting it all in includes what you didn’t ask for."</strong></p>
            })}
            {conflicts.then(|| view! {
                <label class="w-agents-reason">
                    <input type="checkbox" disabled=move || desk.pending()
                        on:change=move |e| replace.set(event_target_checked(&e)) />
                    " Replace the project’s lines where both changed the same place."
                </label>
            })}
            <button class=move || if all.get() { "primary" } else { "secondary" }
                aria-label=accessible
                disabled=move || desk.pending() || (conflicts && !replace.get())
                on:click=move |e| if e.is_trusted() && e.detail() < 2 { decide.run(true); }>
                <kbd aria-hidden="true">{move || if all.get() { "Enter" } else { "Space" }}</kbd>{label}
            </button>
        }
    });
    let words = RwSignal::new(
        desk.crew
            .send_back
            .with_value(|all| all.get(&read.review.run_id).cloned().unwrap_or_default()),
    );
    let ask = RwSignal::new("");
    let send = move || {
        let words = words.get_untracked().trim().to_owned();
        if words.is_empty() {
            ask.set("Say what should be different.");
        } else if words.ends_with('?') {
            ask.set("That’s a question. Nothing was sent back.");
        } else {
            desk.send(Action::SendBack(words));
        }
    };
    let key = move |e: KeyboardEvent| {
        if question::plain(&e) && e.key() == "Enter" {
            e.prevent_default();
            if !e.repeat() {
                send();
            }
        }
    };
    view! {
        <div class="w-agents-return">
            <input class="field" type="text" node_ref=writing data-field="send-back"
                aria-label="What should be different?" placeholder="What should be different?"
                maxlength="4000" readonly=move || desk.pending() prop:value=words on:keydown=key
                on:input=move |e| {
                    ask.set("");
                    let text = event_target_value(&e);
                    desk.crew.send_back.update_value(|all| { all.insert(desk.id.get_value(), text.clone()); });
                    words.set(text);
                } />
            <button class="secondary" disabled=move || desk.pending() || words.with(|s| s.trim().is_empty())
                on:click=move |e| if e.is_trusted() && e.detail() < 2 { send(); }>
                <kbd aria-hidden="true">"Enter"</kbd> "Send it back"
            </button>
            {practice.then(|| view! { <small>"Practice only. It follows its script, not your words."</small> })}
            <span role="status">{ask}</span>
        </div>
        {apply}
        <button class=move || if all.get() { "secondary" } else { "primary" }
            disabled=move || desk.pending()
            on:click=move |e| if e.is_trusted() && e.detail() < 2 { decide.run(false); }>
            {accept.then(|| view! {
                <kbd aria-hidden="true">{move || if all.get() { "Space" } else { "Enter" }}</kbd>
            })}
            "Put nothing in, and close it"
        </button>
        {(!accept && !read.review.blocks.is_empty()).then(|| desk.again())}
    }
}
