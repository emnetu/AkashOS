//! A line of type on the wall. Glances stay local; only a submission starts an ask.

mod glance;

use akash_proto::{Ask, DrillTarget, Glance, Stage};
use leptos::{ev, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{AbortController, KeyboardEvent};

use crate::{
    live,
    motion::Rect,
    onboarding::plan,
    shell::{Phase, Shell},
};
use glance::Results;

const FIRST: &str = "What needs a reply?";

#[derive(Clone, Copy)]
struct LauncherState {
    shell: Shell,
    input: NodeRef<leptos::html::Input>,
    text: RwSignal<String>,
    answer: RwSignal<Option<Glance>>,
    pending: RwSignal<bool>,
    problem: RwSignal<Option<String>>,
    selected: RwSignal<Option<usize>>,
    seq: StoredValue<u32>,
    request: StoredValue<Option<AbortController>, LocalStorage>,
}

impl LauncherState {
    fn open(self, text: String) {
        if !self.shell.launcher.get_untracked() {
            if !matches!(self.shell.phase.get_untracked(), Phase::Thinking(_)) {
                self.shell.phase.set(Phase::Listening);
            }
            self.shell.launcher.set(true);
            self.edit(text);
        } else if let Some(input) = self.input.get_untracked() {
            let _ = input.focus();
            input.select();
        }
    }

    fn close(self) {
        self.edit(String::new());
        self.shell.launcher.set(false);
        if self.shell.phase.get_untracked() == Phase::Listening {
            self.shell.phase.set(Phase::Resting);
        }
    }

    fn submit(self, related: bool) {
        if let Some(i) = self.selected.get_untracked() {
            self.drill(i, related);
            return;
        }
        let request = self.text.with_untracked(|s| s.trim().to_owned());
        if !request.is_empty() {
            self.close();
            live::ask(self.shell, Ask::Request { request }, None);
        }
    }

    fn drill(self, i: usize, related: bool) {
        if self.pending.get_untracked() {
            return;
        }
        let id = self
            .answer
            .with_untracked(|g| g.as_ref()?.hits.get(i).map(|h| h.item.id.clone()));
        if let Some(id) = id {
            let from = document()
                .get_element_by_id(&format!("glance-{i}"))
                .as_ref()
                .map(Rect::of);
            let target = if related {
                DrillTarget::Related { id }
            } else {
                DrillTarget::Item { id }
            };
            self.close();
            live::ask(self.shell, Ask::Drill { target }, from);
        }
    }

    fn choose(self, suggestion: String) {
        self.edit(suggestion);
        if let Some(input) = self.input.get_untracked() {
            let _ = input.focus();
        }
    }

    fn global_key(self, event: KeyboardEvent) {
        if event.default_prevented()
            || event.is_composing()
            || event.alt_key()
            || !self.shell.booted.get_untracked()
            || !self.shell.settings.with_untracked(|s| s.onboarded)
            || self.shell.preferences.get_untracked()
        {
            return;
        }
        let key = event.key();
        if event.ctrl_key() || event.meta_key() {
            if !event.shift_key() && (key == " " || key.eq_ignore_ascii_case("k")) {
                event.prevent_default();
                self.open(String::new());
            }
            return;
        }
        if key == "Escape" && self.shell.launcher.get_untracked() {
            event.prevent_default();
            self.close();
            return;
        }
        let editing = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| {
                el.closest("input,textarea,select,[contenteditable]:not([contenteditable=false])")
                    .ok()
                    .flatten()
                    .is_some()
            });
        if editing || self.shell.launcher.get_untracked() {
            return;
        }
        if key == "Escape" && matches!(self.shell.phase.get_untracked(), Phase::Thinking(_)) {
            event.prevent_default();
            live::cancel(self.shell);
        } else if key.chars().count() == 1 && !key.trim().is_empty() {
            event.prevent_default();
            self.open(key);
        }
    }

    fn input_key(self, event: KeyboardEvent) {
        if event.is_composing() {
            return;
        }
        match event.key().as_str() {
            "Enter" => {
                event.prevent_default();
                self.submit(event.shift_key());
            }
            "ArrowDown" | "ArrowUp" if !self.pending.get_untracked() => {
                let count = self
                    .answer
                    .with_untracked(|g| g.as_ref().map_or(0, |g| g.hits.len().min(3)));
                if count > 0 {
                    event.prevent_default();
                    let down = event.key() == "ArrowDown";
                    self.selected.update(|selected| {
                        *selected = match (*selected, down) {
                            (None, true) => Some(0),
                            (None, false) => Some(count - 1),
                            (Some(i), true) => (i + 1 < count).then_some(i + 1),
                            (Some(i), false) => i.checked_sub(1),
                        };
                    });
                }
            }
            _ => {}
        }
    }
}

#[component]
pub fn Launcher() -> impl IntoView {
    let shell = Shell::expect();
    let state = LauncherState {
        shell,
        input: NodeRef::new(),
        text: RwSignal::new(String::new()),
        answer: RwSignal::new(None),
        pending: RwSignal::new(false),
        problem: RwSignal::new(None),
        selected: RwSignal::new(None),
        seq: StoredValue::new(0),
        request: StoredValue::new_local(None),
    };
    let key = window_event_listener(ev::keydown, move |event| state.global_key(event));
    on_cleanup(move || key.remove());
    let ready = move || shell.booted.get() && shell.settings.with(|s| s.onboarded);
    view! {
        <Show when=move || ready() && !shell.launcher.get()>
            <Invitation state />
        </Show>
        <Show when=ready>
            <Sheet state />
        </Show>
    }
}

#[component]
fn Invitation(state: LauncherState) -> impl IntoView {
    let shell = state.shell;
    let progress = move || match shell.phase.get() {
        Phase::Thinking(stage) => Some(match stage {
            Stage::Listening => "Listening",
            Stage::Gathering => "Finding the pieces",
            Stage::Composing => "Laying them out",
            Stage::Checking => "Checking the view",
        }),
        _ => None,
    };
    view! {
        <Show when=move || progress().is_none() fallback=move || view! {
            <div class="ask-progress">
                <span role="status">{progress}</span>
                <button on:click=move |_| live::cancel(shell)>"Cancel"</button>
            </div>
        }>
            <div class="invitation">
                <button class="ask-door" aria-label="Open launcher"
                    aria-keyshortcuts="Control+Space Meta+Space Control+k Meta+k"
                    on:click=move |_| state.open(String::new())>
                    <span data-swarm-home="" aria-hidden="true"></span>
                    <span class="ask-door-words">"Type to ask"</span>
                </button>
                <Show when=move || shell.first_question.get()>
                    <button class="first-question" on:click=move |_| state.open(FIRST.into())>
                        "Or try "<span>{FIRST}</span>
                    </button>
                </Show>
            </div>
        </Show>
    }
}

#[component]
fn Sheet(state: LauncherState) -> impl IntoView {
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    let open = state.shell.launcher;
    let answered = Memo::new(move |_| {
        state
            .answer
            .with(|a| a.as_ref().is_some_and(glance::actual))
    });
    let moved = state.shell.motion.home_changed;
    Effect::new(move |_| {
        if open.get() {
            answered.track();
            moved.notify();
        }
    });
    // Make the actual launcher once at boot. The first keystroke only has to show it.
    Effect::new(move |_| {
        if let (Some(dialog), Some(input)) = (dialog.get(), state.input.get()) {
            if !open.get() {
                if dialog.open() {
                    dialog.close();
                }
                return;
            }
            if !dialog.open() && dialog.show_modal().is_err() {
                state.close();
                state.shell.canvas.decline(unavailable(), None);
                return;
            }
            let _ = input.focus();
        }
    });
    view! {
        <Show when=move || open.get()>
            <div class="ask-wash" aria-hidden="true"></div>
        </Show>
        <dialog class="ask-layer" node_ref=dialog aria-label="Ask Akash"
            on:scroll=move |_| moved.notify()
            on:click=move |e| {
                if event_target::<web_sys::Element>(&e).class_list().contains("ask-layer") {
                    state.close();
                }
            }
            on:cancel=move |e: web_sys::Event| { e.prevent_default(); state.close(); }>
            <section data-testid=move || open.get().then_some("launcher")
                class="ask-sheet" class:answered=move || answered.get()>
                <span data-swarm-home=move || open.get().then_some("") aria-hidden="true"></span>
                <div class="ask-line">
                    <input node_ref=state.input type="text" data-testid=move || open.get().then_some("launcher-input")
                        role="combobox" aria-label="Ask for a view" aria-autocomplete="list"
                        aria-controls=move || state.answer.with(|g| g.is_some().then_some("glance-items"))
                        aria-expanded=move || (!state.pending.get() && state.answer.with(|g| g.as_ref().is_some_and(|g| !g.hits.is_empty()))).to_string()
                        aria-activedescendant=move || state.selected.get().map(|i| format!("glance-{i}"))
                        placeholder="Ask about your day" autocomplete="off" spellcheck="false"
                        maxlength=akash_cards::MAX_REQUEST
                        prop:value=move || state.text.get()
                        on:input=move |e| state.edit(event_target_value(&e))
                        on:keydown=move |e| state.input_key(e) />
                    <button class="ask-submit" aria-label="Show the full view"
                        title="Show the full view (Enter)" disabled=move || state.text.with(|s| s.trim().is_empty())
                        on:click=move |_| { state.selected.set(None); state.submit(false); }>
                        <ReturnMark />
                    </button>
                </div>
                <plan::InUse />
                <Results state />
                <button class="ask-close" aria-label="Close launcher" on:click=move |_| state.close()>
                    <span>"Esc"</span><span>"Close"</span>
                </button>
            </section>
        </dialog>
    }
}

#[component]
fn ReturnMark() -> impl IntoView {
    view! {
        <svg width="26" height="22" viewBox="0 0 26 22" fill="none" aria-hidden="true">
            <path d="M23 2v8a4 4 0 0 1-4 4H3m6-6-6 6 6 6" stroke="currentColor"
                stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
    }
}

fn unavailable() -> akash_proto::Notice {
    akash_proto::Notice {
        reason: akash_proto::NoticeReason::Internal,
        title: "The launcher couldn't open".into(),
        detail: "Close any open dialog and try again.".into(),
        can_compose_locally: false,
        next: None,
    }
}
