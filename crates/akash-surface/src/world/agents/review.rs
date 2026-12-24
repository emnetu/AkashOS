//! Review a snapshot. Only an explicit decision sends its revision back.

mod decision;
mod evidence;
mod more;

use std::{collections::BTreeSet, sync::Arc};

use akash_proto::{
    FileOutcome, Run, RunAgent, RunApply, RunId, RunRef, RunResult, RunResume, RunReview, RunState,
    RunStepKind, in_short,
};
use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::KeyboardEvent;

use super::{Crew, Decision, Thing, areas, question, sample};
use crate::{
    live,
    world::keys::{self, Keys},
};
use decision::{Reading, Take};
use more::More;

/// How wide a receipt is, as wide as preparing an agent.
const RECEIPT: f64 = 534.0;

/// There `Ctrl Z` takes back what was typed.
fn in_text(event: &KeyboardEvent) -> bool {
    let tag = event_target::<web_sys::Element>(event).tag_name();
    matches!(tag.as_str(), "TEXTAREA" | "INPUT")
}

pub(super) fn available(run: &Run) -> bool {
    match run.state {
        RunState::Ready | RunState::Reported | RunState::Applied => true,
        RunState::Stopped | RunState::Failed => run.changed > 0,
        _ => false,
    }
}

pub(super) fn waiting(run: &Run) -> bool {
    run.under.is_none()
        && run.state == RunState::Ready
        && run.changed > 0
        && run.last.kind != RunStepKind::Undone
}

pub(super) fn action(run: &Run) -> Option<&'static str> {
    available(run).then_some(if waiting(run) {
        "Review the result"
    } else {
        "See what it did"
    })
}

pub(super) fn open(crew: Crew, id: &RunId) {
    let Some(run) = crew.find(id) else {
        crew.world.trouble("That agent isn’t here any more.");
        return;
    };
    // A row about past work can lead here while the agent is still working.
    if run.state == RunState::NeedsYou
        && let Some(asked) = super::Asked::of(&run)
    {
        return crew.show(asked);
    }
    if super::reader::only_reads(&run) || !available(&run) {
        return crew.follow(id);
    }
    let title = format!(
        "{} · {}",
        super::task_words(&run, &in_short(&run.task)),
        crew.label(&run)
    );
    crew.decide(&run, title, Decision::Review(id.clone()));
}

enum Page {
    Loading,
    Unavailable(String),
    Reading(Box<Run>, Arc<Reading>),
    Receipt(Box<RunResult>, Option<Take>),
}

enum Action {
    Decide(Take, RunApply),
    SendBack(String),
    Undo,
}

pub(super) async fn undo(run_id: RunId) -> Result<RunResult, live::Refused> {
    live::post("/api/run/undo", &RunRef { run_id }, None).await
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
    fn current(self) -> bool {
        !self.page.is_disposed()
            && self.crew.world.thing(self.thing.key).is_some()
            && self.crew.current.with_untracked(|open| {
                matches!(open, Some(Decision::Review(id)) if self.id.with_value(|own| own == id))
            })
    }

    fn pending(self) -> bool {
        self.crew
            .pending
            .with(|busy| self.id.with_value(|id| busy.contains(id)))
    }

    fn show(self, page: Page) {
        if !self.current() {
            return;
        }
        // A receipt beside a file gives the file its place back.
        let width = match page {
            Page::Receipt(..) => RECEIPT,
            _ => self.thing.body.with_value(areas::Body::size).w,
        };
        if self.page.try_set(page).is_none() {
            self.crew.world.becomes(self.thing, width);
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
        let decision = match &action {
            Action::Decide(take, _) => Some(*take),
            _ => None,
        };
        let turn = crew.world.key();
        let said = crew.world.said.get_untracked();
        spawn_local(async move {
            let run_id = id.clone();
            let mut before = None;
            let result = match action {
                Action::Decide(_, request) => {
                    let (head, result) = futures_util::future::join(
                        super::messages::head(),
                        live::post("/api/run/apply", &request, None),
                    )
                    .await;
                    before = Some(head);
                    result
                }
                Action::Undo => undo(run_id).await,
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
            let here = self.current();
            match result {
                Ok(reply) => {
                    if decision.is_some() && crew.world.said.get_untracked() == said {
                        crew.world.said.set(None);
                    }
                    crew.mail.applied(&reply.run, turn, before);
                    crew.send_back.update_value(|drafts| {
                        drafts.remove(&id);
                    });
                    if here && decision != Some(Take::Nothing) {
                        self.refusal.set(None);
                        self.show(Page::Receipt(Box::new(reply), decision));
                    } else if here {
                        crew.back(self.thing);
                    } else {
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
            self.id.with_value(|id| {
                runs.iter()
                    .any(|run| run.run_id == *id && run.under.is_none() && run.can_undo)
            })
        })
    }

    fn back(self, class: &'static str) -> impl IntoView {
        view! {
            <button class=class class:w-agents-back=true aria-keyshortcuts=keys::spoken("Esc")
                on:click=move |_| self.crew.back(self.thing)>
                <Keys of="Esc" attr:aria-hidden="true" /> "Back to your line"
            </button>
        }
    }

    fn again(self) -> impl IntoView {
        view! {
            <button class="secondary" disabled=move || self.pending()
                on:click=move |e| if e.detail() < 2 { self.load(); }>
                "Review again"
            </button>
        }
    }

    fn undo(self, class: &'static str) -> impl IntoView {
        view! {
            <Show when=move || self.can_undo()>
                <button class=class aria-keyshortcuts=keys::spoken("Ctrl Z") aria-label="Undo: Take it out again"
                    disabled=move || self.pending()
                    on:click=move |e| if e.is_trusted() && e.detail() < 2 { self.send(Action::Undo); }>
                    <Keys of="Ctrl Z" /> "Undo: Take it out again"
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
        if super::held_enter(&event) || crew.shift_f9(&event) {
            event.prevent_default();
        } else if question::trusted(&event) && keys::pressed("Esc", &event) {
            event.prevent_default();
            crew.back(thing);
        } else if keys::pressed("Ctrl Z", &event) && !in_text(&event) {
            event.prevent_default();
            if question::trusted(&event) && !event.repeat() && !untrack(|| desk.pending()) {
                let here = move |run: &RunId| {
                    if !desk.current() || !desk.id.with_value(|id| id == run) {
                        return false;
                    }
                    desk.send(Action::Undo);
                    true
                };
                if !crew.mail.take_back(crew, here) {
                    if crew
                        .world
                        .said
                        .with_untracked(|said| said.as_ref().is_some_and(|s| s.undo.is_some()))
                    {
                        crew.world.undo();
                    } else if untrack(|| desk.can_undo()) {
                        desk.send(Action::Undo);
                    }
                }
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
            Page::Receipt(result, decision) => receipt(desk, result, *decision),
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
        <footer class="w-agents-actions">{desk.again()} {desk.back("secondary")}</footer>
    }
    .into_any()
}

fn receipt(desk: Desk, result: &RunResult, decision: Option<Take>) -> AnyView {
    let applied = result
        .files
        .iter()
        .any(|file| file.result == FileOutcome::Applied)
        && result.files.iter().all(|file| {
            matches!(
                file.result,
                FileOutcome::Applied | FileOutcome::AlreadyThere | FileOutcome::LeftOut
            )
        });
    let message = match decision {
        Some(Take::Asked) if applied => "Selected changes applied. Additional changes excluded.",
        Some(Take::All)
            if applied
                && result
                    .files
                    .iter()
                    .any(|f| f.result == FileOutcome::LeftOut) =>
        {
            "You put in the selected changes. The other files stayed out."
        }
        Some(Take::All) if applied => "You put it all in. Nothing was left out.",
        _ => &result.run.because,
    }
    .to_owned();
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
        <div class="w-agents-roll w-agents-stack w-agents-receipt" tabindex="0" data-first>
            <div class="w-agents-confirmed">
                <p role="status"><strong>{message}</strong></p>
                {desk.undo("secondary")}
            </div>
            {sent}
            {(!result.files.is_empty()).then(|| view! { <ul aria-label="What changed">{rows}</ul> })}
        </div>
        <footer class="w-agents-actions">
            <Show when=move || desk.refusal.with(Option::is_none)>
                {desk.again()}
            </Show>
            {desk.error()} {desk.back("primary")}
        </footer>
    }
    .into_any()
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
    ) && run.under.is_none()
        && desk.crew.sample.is_none();
    let reason = read.review.why_not.clone();
    let writing = NodeRef::new();
    let more = More::new(read.clone());
    let (sentences, proof) = evidence::show(desk, run, &read, writing, more);
    let practice = run.by == RunAgent::Practice;
    let project = run.project.clone();
    view! {
        {sentences}
        {proof}
        <footer class="w-agents-actions">
            {reason.map(|message| view! { <p class="w-agents-reason" role="status">{message}</p> })}
            <Show when=move || choose && !changed.get() && desk.refusal.with(Option::is_none)>
                {decisions(desk, writing, read.clone(), changed, practice, project.clone(), more)}
            </Show>
            <Show when=move || changed.get() && !desk.pending() && desk.refusal.with(Option::is_none)>
                <p role="status">"The run changed. Look again."</p> {desk.again()}
            </Show>
            <Show when=move || desk.pending()><span role="status">"Waiting for the service…"</span></Show>
            {run.can_undo.then(|| desk.undo("primary"))} {desk.error()} {desk.back("secondary")}
        </footer>
    }.into_any()
}

fn decisions(
    desk: Desk,
    writing: NodeRef<html::Input>,
    read: Arc<Reading>,
    changed: Memo<bool>,
    practice: bool,
    project: String,
    more: More,
) -> impl IntoView {
    let initial = read.initial();
    let take = RwSignal::new(initial);
    let replace = RwSignal::new(false);
    let accept = read.review.why_not.is_none() && !read.review.blocks.is_empty();
    let permissions = more.permissions;
    let selection = Memo::new({
        let read = read.clone();
        move |_| permissions.with(|p| read.select(take.get(), p))
    });
    let nothing = StoredValue::new(read.select(Take::Nothing, &Default::default()).request);
    let decide = move |choice| {
        if changed.get_untracked() || desk.pending() || desk.refusal.with_untracked(Option::is_some)
        {
            return;
        }
        if choice == Take::Nothing {
            desk.send(Action::Decide(choice, nothing.get_value()));
        } else if let Some(request) =
            selection.with_untracked(|s| s.decision(replace.get_untracked()))
        {
            desk.send(Action::Decide(choice, request));
        }
    };
    let decide = Callback::new(decide);
    let apply = accept.then(|| {
        let extra = (!read.unasked.is_empty()).then(|| {
            let paths = read.unasked.iter()
                .map(|&at| read.review.blocks[at as usize].path.as_str())
                .collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ");
            let reason = if read.together {
                Some("These changes depend on each other and must be applied together.")
            } else if initial == Take::Nothing {
                Some("All changes require explicit approval.")
            } else {
                None
            };
            view! {
                {reason.map(|text| view! { <p class="w-agents-reason">{text}</p> })}
                <label class="w-agents-reason">
                    <input type="checkbox" autocomplete="off" disabled=move || desk.pending()
                        prop:checked=move || take.get() == Take::All
                        on:change=move |e| {
                            replace.set(false);
                            take.set(if event_target_checked(&e) { Take::All } else { initial });
                        } />
                    " Include additional changes: " <bdi>{paths}</bdi>
                </label>
            }
        });
        let later = (!read.later.is_empty()).then(|| {
            let choices = read.later.iter().map(|(path, why)| {
                let name = path.clone();
                let allowed = name.clone();
                view! {
                    <label class="w-agents-reason">
                        <input type="checkbox" autocomplete="off" disabled=move || desk.pending()
                            prop:checked=move || permissions.with(|p| p.allowed.contains(&allowed))
                            on:change=move |e| {
                                replace.set(false);
                                permissions.update(|p| {
                                    if event_target_checked(&e) {
                                        p.allowed.insert(name.clone());
                                    } else {
                                        p.allowed.remove(&name);
                                    }
                                });
                            } />
                        " Include " <bdi>{path.clone()}</bdi> ". " {why.clone()}
                    </label>
                }
            }).collect_view();
            view! { <div class="w-agents-permissions">{choices}</div> }
        });
        let label = Memo::new(move |_| {
            if take.get() == Take::Asked || selection.with(|s| s.withheld) {
                let count = selection.with(|s| s.request.blocks.len());
                let unit = if count == 1 { "change" } else { "changes" };
                format!("Apply {count} {unit} to {project}")
            } else {
                format!("Apply all to {project}")
            }
        });
        view! {
            {extra}
            {later}
            <Show when=move || selection.with(|s| !s.request.replace.is_empty())>
                <label class="w-agents-reason">
                    <input type="checkbox" autocomplete="off" disabled=move || desk.pending() prop:checked=replace
                        on:change=move |e| replace.set(event_target_checked(&e)) />
                    " Replace the project’s lines where both changed the same place."
                </label>
            </Show>
            {move || selection.with(|s| s.blocked.clone()).map(|why| view! {
                <p class="w-agents-reason" role="status">{why}</p>
            })}
            {move || selection.with(|s| s.first_unshown.map(|at| view! {
                <button class="link" disabled=move || desk.pending()
                    on:click=move |_| more.reveal(at)>{more::notice(s.unshown)}</button>
            }))}
            <button class=move || if selection.with(|s| s.request.blocks.is_empty()) { "secondary" } else { "primary" }
                disabled=move || desk.pending() || take.get() == Take::Nothing
                    || !selection.with(|s| s.ready(replace.get()))
                on:click=move |e| if e.is_trusted() && e.detail() < 2 && take.get_untracked() != Take::Nothing {
                    decide.run(take.get_untracked());
                }>
                {label}
            </button>
            <Show when=move || selection.with(|s| s.blocked.is_some() && !s.request.blocks.is_empty())>
                {desk.again()}
            </Show>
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
        if question::trusted(&e) && keys::pressed("Enter", &e) {
            e.prevent_default();
            if !e.repeat() && !desk.pending() {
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
                <Keys of="Enter" attr:class="w-agents-enter" attr:aria-hidden="true" /> "Send it back"
            </button>
            {practice.then(|| view! { <small>"Practice run · Scripted responses only."</small> })}
            <span role="status">{ask}</span>
        </div>
        {apply}
        <button class=move || if selection.with(|s| s.request.blocks.is_empty()) { "primary" } else { "secondary" }
            disabled=move || desk.pending()
            on:click=move |e| if e.is_trusted() && e.detail() < 2 { decide.run(Take::Nothing); }>
            "Reject changes"
        </button>
        {(!accept && !read.review.blocks.is_empty()).then(|| desk.again())}
    }
}
