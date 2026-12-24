//! One addressed line, one service request, and one receipt on the shared stream.

mod address;
mod field;
mod order;
mod receipt;

use std::time::Duration;

use akash_proto::{MessageId, Run, RunAudience, RunId, RunSaid, RunUnsay, RunUpdates};
use futures_util::future::join;
use leptos::{html, leptos_dom::helpers::TimeoutHandle, prelude::*};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, FocusOptions, KeyboardEvent};

use super::{Crew, World, focus, keys, question};
use crate::live;
pub(super) use address::waiting;
use address::{Address, members, one};
pub use field::Messages;
pub(super) use order::head;
use order::{Action, Last};
pub(super) use receipt::Delivery;
use receipt::Receipt;

#[derive(Clone)]
struct Target {
    address: Address,
    /// A private note opened by another area never grows into a group message.
    accepted: Option<WriteSignal<Option<RunSaid>>>,
}

impl Target {
    fn fixed(&self) -> bool {
        self.address.pull.is_some()
    }
}

struct Draft {
    address: Address,
    words: String,
    selection: Option<Selection>,
    problem: Option<String>,
}

struct Selection {
    start: u32,
    end: u32,
    direction: String,
    top: i32,
}

#[derive(Clone)]
pub(crate) struct Interrupted {
    target: Target,
    in_field: bool,
    store: u64,
}

impl Interrupted {
    pub(crate) fn pause(world: World) -> Option<Self> {
        let mail = Crew::of(world).mail;
        let target = mail.target.get_untracked()?;
        let in_field = mail.at_field();
        mail.leave();
        (!mail.busy.get_untracked()).then_some(Self {
            target,
            in_field,
            store: mail.store.get_value(),
        })
    }

    pub(crate) fn restore(self, world: World) {
        let crew = Crew::of(world);
        if self.store != crew.mail.store.get_value() {
            return world.trouble("The store changed. Check the recipients before writing again.");
        }
        if self.in_field {
            world.trail.taken();
        }
        crew.mail
            .write(crew, self.target, String::new(), self.in_field);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Mail {
    target: RwSignal<Option<Target>>,
    words: RwSignal<String>,
    field: NodeRef<html::Textarea>,
    drafts: StoredValue<Vec<Draft>>,
    busy: RwSignal<bool>,
    problem: RwSignal<Option<String>>,
    receipts: RwSignal<Vec<Receipt>>,
    shown: RwSignal<Option<MessageId>>,
    dismissal: StoredValue<Option<TimeoutHandle>>,
    order: StoredValue<Vec<Last>>,
    expanded: RwSignal<bool>,
    store: StoredValue<u64>,
}

impl Mail {
    pub(super) fn is_writing(self) -> bool {
        self.target.with(Option::is_some)
    }

    pub(super) fn new() -> Self {
        Self {
            target: RwSignal::new(None),
            words: RwSignal::new(String::new()),
            field: NodeRef::new(),
            drafts: StoredValue::default(),
            busy: RwSignal::new(false),
            problem: RwSignal::new(None),
            receipts: RwSignal::new(Vec::new()),
            shown: RwSignal::new(None),
            dismissal: StoredValue::new(None),
            order: StoredValue::new(Vec::new()),
            expanded: RwSignal::new(false),
            store: StoredValue::new(0),
        }
    }

    pub(super) fn hear(self, updates: &RunUpdates, after: u64) {
        if updates.cursor < after {
            self.store.update_value(|n| *n += 1);
            self.target.set(None);
            self.words.set(String::new());
            self.drafts.update_value(Vec::clear);
            self.receipts.set(Vec::new());
            self.order.update_value(Vec::clear);
            self.shown.set(None);
            self.busy.set(false);
            self.problem.set(None);
            return;
        }
        self.receipts.maybe_update(|all| {
            let mut changed = false;
            for receipt in all {
                changed |= receipt.hear(&updates.runs);
            }
            changed
        });
    }

    fn show(self, id: MessageId, expanded: bool) {
        // Ctrl Z can reopen the same message before its previous timeout fires.
        if let Some(timer) = self.dismissal.try_update_value(Option::take).flatten() {
            timer.clear();
        }
        self.shown.set(Some(id.clone()));
        self.expanded.set(expanded);
        if !expanded {
            let store = self.store.get_value();
            let timer = set_timeout_with_handle(
                move || {
                    if self.store.try_get_value() == Some(store)
                        && !self.expanded.get_untracked()
                        && self
                            .shown
                            .with_untracked(|shown| shown.as_ref() == Some(&id))
                    {
                        self.shown.set(None);
                    }
                },
                Duration::from_secs(10),
            );
            self.dismissal.set_value(timer.ok());
        }
    }

    fn current<T>(self, find: impl FnOnce(&Receipt) -> Option<T>) -> Option<T> {
        let id = self.shown.get()?;
        self.receipts
            .with(|all| find(all.iter().find(|entry| entry.id == id)?))
    }

    fn focus(self, selection: Option<Selection>) {
        spawn_local(async move {
            leptos::task::tick().await;
            if self.target.with_untracked(Option::is_some)
                && let Some(field) = self.field.get_untracked()
                && field.is_connected()
            {
                let options = FocusOptions::new();
                options.set_prevent_scroll(true);
                let _ = field.focus_with_options(&options);
                if let Some(Selection {
                    start,
                    end,
                    direction,
                    top,
                }) = selection
                {
                    let _ = field.set_selection_range_with_direction(start, end, &direction);
                    field.set_scroll_top(top);
                }
            }
        });
    }

    // A private note, a named group and a project can all start with the same agent.
    fn take_draft(self, address: &Address) -> Option<Draft> {
        self.drafts
            .try_update_value(|drafts| {
                let at = drafts.iter().position(|d| d.address.same_as(address))?;
                Some(drafts.swap_remove(at))
            })
            .flatten()
    }

    fn leave(self) {
        let Some(target) = self.target.get_untracked() else {
            return;
        };
        let words = self.words.get_untracked();
        let selection = self.field.get_untracked().and_then(|field| {
            Some(Selection {
                start: field.selection_start().ok()??,
                end: field.selection_end().ok()??,
                direction: field.selection_direction().ok()??,
                top: field.scroll_top(),
            })
        });
        if !words.is_empty() {
            let problem = self.problem.get_untracked();
            self.take_draft(&target.address);
            self.drafts.update_value(|drafts| {
                drafts.push(Draft {
                    address: target.address,
                    words,
                    selection,
                    problem,
                });
            });
        }
        self.target.set(None);
    }

    fn write(self, crew: Crew, target: Target, initial: String, focus_field: bool) {
        if crew.world.sample {
            return crew
                .world
                .trouble("These sample agents cannot receive messages.");
        }
        if self.busy.get_untracked() {
            return crew.world.trouble("Still waiting for the message receipt.");
        }
        self.leave();
        self.shown.set(None);
        self.expanded.set(false);
        self.address(target, initial, focus_field);
    }

    fn address(self, mut target: Target, initial: String, focus_field: bool) {
        let draft = self.take_draft(&target.address);
        let (words, selection, problem) = match draft {
            Some(draft) => {
                target.address = draft.address;
                (draft.words, draft.selection, draft.problem)
            }
            None => (initial, None, None),
        };
        self.problem.set(problem);
        self.words.set(words);
        self.target.set(Some(target));
        if focus_field {
            self.focus(selection);
        }
    }

    fn change_to(self, target: Target, focus_field: bool) {
        // Space and Ctrl K edit this message's audience. Never overwrite a different saved draft.
        if self.words.with_untracked(String::is_empty)
            || self
                .drafts
                .with_value(|drafts| drafts.iter().any(|d| d.address.same_as(&target.address)))
        {
            self.leave();
            return self.address(target, String::new(), focus_field);
        }
        self.target.set(Some(target));
        if focus_field {
            self.focus(None);
        }
    }

    fn widen(self, crew: Crew) {
        let Some(mut target) = self.target.get_untracked() else {
            return;
        };
        if self.busy.get_untracked() || target.fixed() {
            return;
        }
        if let Some(next) = target.address.next(crew) {
            target.address = next;
            self.change_to(target, true);
        } else {
            let words = self.words.get_untracked();
            self.leave();
            // The asking line can receive focus once the addressed line has left the foot.
            spawn_local(async move {
                leptos::task::tick().await;
                if words.is_empty() {
                    crew.world.asking.begin_again(crew.world);
                } else {
                    crew.world.asking.begin_with(crew.world, &words);
                }
            });
        }
    }

    fn send(self, crew: Crew) {
        if self.busy.get_untracked() {
            return;
        }
        let Some(target) = self.target.get_untracked() else {
            return;
        };
        let text = self.words.get_untracked();
        let request = crew
            .runs
            .with_untracked(|runs| target.address.request(runs, &text));
        let request = match request {
            Ok(request) => request,
            Err(why) => return self.problem.set(Some(why.into())),
        };
        self.busy.set(true);
        self.problem.set(None);
        let store = self.store.get_value();
        let turn = crew.world.key();
        let revision = crew.restored.get_untracked();
        let before = crew.world.said.get_untracked();
        spawn_local(async move {
            let (head, reply) = join(
                head(),
                live::post::<RunSaid>("/api/run/say", &request, None),
            )
            .await;
            if self.store.get_value() != store {
                return;
            }
            self.busy.set(false);
            if revision != crew.restored.get_untracked() {
                return self.failed(
                    crew,
                    "The day changed. Check who received the message.".into(),
                );
            }
            let said = match reply {
                Ok(said) if receipt::confirmed(&target.address, &request.text, &said) => said,
                Ok(said) => {
                    let why = said.missed.first().map(|m| m.why.clone())
                        .unwrap_or_else(|| "Delivery wasn’t confirmed. Check the agents’ steps before sending again.".into());
                    return self.failed(crew, why);
                }
                Err(e) => {
                    let why = if e.status.is_none() {
                        "Delivery wasn’t confirmed. Check the agents’ steps before sending again."
                            .into()
                    } else {
                        e.message
                    };
                    return self.failed(crew, why);
                }
            };
            self.take_draft(&target.address);
            let receipt = Receipt::new(crew, target.address, request.text, &said);
            for run in &said.runs {
                super::reader::heard(crew.world, run);
            }
            if self.target.with_untracked(Option::is_some) {
                let writing = self.at_field();
                self.target.set(None);
                if writing {
                    focus::go_on(crew.world);
                }
            }
            self.words.set(String::new());
            if crew.world.said.get_untracked() == before {
                crew.world.said.set(None);
            }
            self.remember(Last {
                turn,
                head: Some(head),
                action: Action::Words(receipt.id.clone()),
            });
            self.receipts.update(|all| all.push(receipt));
            self.show(said.message_id.clone(), !said.missed.is_empty());
            if let Some(accepted) = target.accepted {
                accepted.try_set(Some(said));
            }
        });
    }

    pub(super) fn at_field(self) -> bool {
        document()
            .active_element()
            .is_some_and(|at| at.closest("[data-agent-message]").ok().flatten().is_some())
    }

    fn failed(self, crew: Crew, why: String) {
        if self.target.with_untracked(Option::is_some) {
            self.problem.set(Some(why));
        } else {
            crew.world.trouble(why);
        }
    }

    fn withdraw(self, crew: Crew, message_id: MessageId) {
        if self.busy.get_untracked() {
            return;
        }
        let waiting = self.receipts.with_untracked(|all| {
            all.iter()
                .find(|r| r.id == message_id)
                .map(Receipt::waiting)
        });
        let Some(waiting) = waiting else {
            return crew
                .world
                .trouble("That message receipt isn’t here any more.");
        };
        if waiting == 0 {
            // Reading ends the chance to withdraw, but the send still precedes
            // any newer change and must keep an older Undo out of reach.
            self.show(message_id, false);
            return;
        }
        self.busy.set(true);
        self.problem.set(None);
        let store = self.store.get_value();
        let revision = crew.restored.get_untracked();
        spawn_local(async move {
            let request = RunUnsay { message_id };
            let result = live::post::<RunSaid>("/api/run/unsay", &request, None).await;
            if store != self.store.get_value() {
                return;
            }
            self.busy.set(false);
            if revision != crew.restored.get_untracked() {
                return crew
                    .world
                    .trouble("The day changed. Check the message receipt.");
            }
            match result {
                Ok(said) if said.message_id == request.message_id => {
                    self.record_withdrawal(&said);
                    for run in &said.runs {
                        super::reader::heard(crew.world, run);
                    }
                    self.show(said.message_id, false);
                }
                Ok(_) => crew
                    .world
                    .trouble("The receipt was for a different message."),
                Err(e) => crew.world.trouble(e.message),
            }
        });
    }

    fn record_withdrawal(self, said: &RunSaid) {
        self.receipts.update(|all| {
            if let Some(receipt) = all.iter_mut().find(|r| r.id == said.message_id)
                && receipt.withdrew(said)
            {
                self.forget(&Action::Words(said.message_id.clone()));
            }
        });
    }
}

/// Work opens a private note and hears once if the service accepts it.
pub fn say_to(world: World, run: RunId, pull: u64) -> ReadSignal<Option<RunSaid>> {
    let crew = Crew::of(world);
    let (read, accepted) = signal(None);
    let address = Address::new(crew, run.clone(), one(run), Some(pull));
    crew.mail.write(
        crew,
        Target {
            address,
            accepted: Some(accepted),
        },
        String::new(),
        true,
    );
    read
}

pub fn receipt_for(world: World, run: &RunId, pull: u64) -> Option<String> {
    let crew = Crew::of(world);
    crew.mail.receipts.with(|all| {
        let person = all
            .iter()
            .rev()
            .filter(|r| r.pull == Some(pull))
            .find_map(|r| r.for_run(run))?;
        Some(format!(
            "{}: {}",
            person.name,
            person.delivery.line(crew.clock())
        ))
    })
}

pub(super) fn tell(crew: Crew, to: RunAudience, text: String) {
    let anchor = crew
        .runs
        .with_untracked(|all| members(all, &to).first().map(|run| run.run_id.clone()));
    let Some(anchor) = anchor else {
        return crew
            .world
            .trouble("None of those agents is here to receive a message.");
    };
    let address = Address::new(crew, anchor, to, None);
    crew.mail.write(
        crew,
        Target {
            address,
            accepted: None,
        },
        text,
        true,
    );
}

/// Only an agent in the row with the focus gets the first letter or Ctrl K.
fn at(event: &KeyboardEvent) -> Option<RunId> {
    let element = event.target()?.dyn_into::<Element>().ok()?;
    if element
        .closest("input, textarea, select, [contenteditable], [data-terminal], [data-keys='own']")
        .ok()?
        .is_some()
    {
        return None;
    }
    let row = element.closest("[data-message-run]").ok()??;
    Some(RunId(row.get_attribute("data-message-run")?))
}

pub fn address_key(world: World, event: &KeyboardEvent) -> bool {
    if world.sample || world.asking.is_open() || !question::trusted(event) {
        return false;
    }
    let crew = Crew::of(world);
    if crew.mail.target.with_untracked(Option::is_some)
        && (crew.mail.at_field() || at(event).is_some())
    {
        if !event.repeat() {
            crew.mail.widen(crew);
        }
        return true;
    }
    let Some(id) = at(event) else { return false };
    if !event.repeat() {
        tell(crew, one(id), String::new());
    }
    true
}

pub(super) fn type_here(crew: Crew, event: &KeyboardEvent) -> bool {
    let key = event.key();
    if crew.world.sample
        || !question::plain(event)
        || event.default_prevented()
        || key.chars().count() != 1
        || !key.starts_with(char::is_alphabetic)
    {
        return false;
    }
    let Some(id) = at(event) else { return false };
    event.prevent_default();
    if crew.mail.target.with_untracked(Option::is_none) {
        direct(crew, id);
    } else if !untrack(|| selected(crew, &id)).unwrap_or(false) {
        crew.mail.problem.set(Some(
            "Choose this agent first, or go back to your message.".into(),
        ));
        return true;
    }
    if !crew.mail.busy.get_untracked() && crew.mail.target.with_untracked(Option::is_some) {
        crew.mail.words.update(|text| text.push_str(&key));
        let end = crew
            .mail
            .words
            .with_untracked(|text| text.encode_utf16().count() as u32);
        crew.mail.problem.set(None);
        crew.mail.focus(Some(Selection {
            start: end,
            end,
            direction: "none".into(),
            top: i32::MAX,
        }));
    }
    true
}

pub(super) fn row_key(crew: Crew, event: &KeyboardEvent, id: &RunId) -> bool {
    if type_here(crew, event) {
        return true;
    }
    if crew.world.sample || !question::plain(event) {
        return false;
    }
    match event.key().as_str() {
        " " if event_target::<Element>(event).has_attribute("data-agent-name") => {
            if !event.repeat() {
                select(crew, id.clone());
            }
        }
        "Enter"
            if event_target::<Element>(event).has_attribute("data-agent-name")
                && crew.mail.target.with_untracked(Option::is_some) =>
        {
            if !event.repeat() {
                crew.mail.focus(None);
            }
        }
        "Escape" if crew.mail.target.with_untracked(Option::is_some) => crew.mail.leave(),
        _ => return false,
    }
    event.prevent_default();
    true
}

pub(super) fn direct(crew: Crew, id: RunId) {
    tell(crew, one(id), String::new());
}

pub(super) fn select(crew: Crew, id: RunId) {
    let mail = crew.mail;
    if mail.busy.get_untracked() {
        return;
    }
    if let Some(mut target) = mail.target.get_untracked() {
        if target.fixed() {
            return mail
                .problem
                .set(Some("This note is for one agent only.".into()));
        }
        target.address = target.address.toggled(crew, id);
        mail.change_to(target, false);
    } else {
        // Keep the row under the arrow keys for the next Space. Enter goes to the line.
        let address = Address::new(crew, id.clone(), one(id), None);
        mail.write(
            crew,
            Target {
                address,
                accepted: None,
            },
            String::new(),
            false,
        );
    }
}

pub fn take_back(world: World) -> bool {
    let crew = Crew::of(world);
    crew.mail.take_back(crew, |_| false)
}

pub(super) fn selected(crew: Crew, id: &RunId) -> Option<bool> {
    crew.mail
        .target
        .with(|target| Some(target.as_ref()?.address.ids.contains(id)))
}

pub(super) fn delivery(crew: Crew, id: &RunId) -> Option<Delivery> {
    crew.mail.current(|r| Some(r.for_run(id)?.delivery.clone()))
}

pub(super) fn later(crew: Crew, run: &Run) -> Option<&'static str> {
    crew.mail.target.with(|target| {
        let to = &target.as_ref()?.address;
        let named = matches!(to.to, RunAudience::Runs { .. });
        (to.ids.contains(&run.run_id)
            && to.ids.len() > 1
            && run.state != akash_proto::RunState::Working)
            .then(|| address::when(run, named))
    })
}
