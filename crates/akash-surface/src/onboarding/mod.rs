//! First launch and the same connection choices, revisited from the signature.

mod connections;
pub(crate) mod plan;
mod preferences;
mod sign_in;

use akash_proto::{ProviderId, ProviderState, ProviderStatus, Settings};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::{live, shell::Shell};
use connections::{Connection, Providers};
use preferences::Preferences;
pub(crate) use sign_in::sign_in_url;

#[derive(Clone, Copy)]
struct Panel {
    shell: Shell,
    selected: RwSignal<Option<ProviderId>>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
}

impl Panel {
    fn select(self, provider: Option<ProviderId>) {
        self.error.set(None);
        self.selected.set(provider);
    }

    fn status(self) -> Option<ProviderStatus> {
        let id = self.selected.get()?;
        self.shell
            .providers
            .with(|all| all.iter().find(|p| p.id == id).cloned())
    }

    fn change(self, edit: impl FnOnce(&mut Settings)) {
        if self.busy.get_untracked() {
            return;
        }
        let mut next = self.shell.settings.get_untracked();
        let entering = !next.onboarded;
        edit(&mut next);
        self.busy.set(true);
        self.error.set(None);
        spawn_local(async move {
            match live::settings(&next).await {
                Ok(()) => {
                    if entering {
                        self.shell.first_question.set(true);
                    }
                    self.shell.settings.set(next);
                    self.select(None);
                }
                Err(error) => self.error.set(Some(error)),
            }
            self.busy.set(false);
        });
    }

    fn use_provider(self, id: Option<ProviderId>) {
        self.change(|settings| {
            settings.onboarded = true;
            settings.provider = id;
        });
    }

    fn close(self) {
        self.select(None);
        self.shell.preferences.set(false);
    }
}

#[component]
pub fn Onboarding() -> impl IntoView {
    let shell = Shell::expect();
    let panel = Panel {
        shell,
        selected: RwSignal::new(None),
        busy: RwSignal::new(false),
        error: RwSignal::new(None),
    };
    let ready = move || shell.settings.with(|s| s.onboarded);
    panel.follow_sign_in();
    Effect::new(move |_| {
        if plan::first_use(shell) {
            shell.preferences.set(true);
        }
    });

    view! {
        <Show when=move || !shell.booted.get()>
            {move || shell.connection.boot_error.get().map(|error| view! {
                <section class="start-trouble" role="alert">
                    <h1 class="say" data-size="head">"The canvas isn't ready"</h1>
                    <p>{error}</p>
                    <button class="pen-link" on:click=move |_| live::boot(shell)>"Try again"</button>
                </section>
            })}
        </Show>
        <Show when=move || shell.booted.get() && !ready()>
            <Welcome panel />
        </Show>
        <Show when=move || shell.booted.get() && ready()>
            <button class="signature" aria-label="Appearance and connections" title="Appearance and connections"
                on:click=move |_| shell.preferences.set(true)>
                <svg width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor"
                    stroke-width="1.25" stroke-linecap="round" aria-hidden="true">
                    <path d="M2 5.5h3m4 0h7M2 12.5h7m4 0h3" />
                    <circle cx="7" cy="5.5" r="2" /><circle cx="11" cy="12.5" r="2" />
                </svg>
                <span>{move || signature(shell)}</span>
            </button>
            <Show when=move || shell.preferences.get()>
                <Preferences panel />
            </Show>
        </Show>
    }
}

fn signature(shell: Shell) -> String {
    match shell.settings.with(|s| s.provider) {
        None => "Sample data · No model".into(),
        Some(id) => shell.providers.with(|all| {
            all.iter()
                .find(|p| p.id == id && matches!(p.state, ProviderState::Connected { .. }))
                .map(|p| p.label.clone())
                .unwrap_or_else(|| "Model unavailable".into())
        }),
    }
}

#[component]
fn Welcome(panel: Panel) -> impl IntoView {
    let moved = panel.shell.motion.home_changed;
    Effect::new(move |_| {
        panel.selected.track();
        moved.notify();
    });
    view! {
        <section class="arrival" data-testid="onboarding"
            on:scroll=move |_| moved.notify()
            aria-labelledby=move || if panel.selected.get().is_some() { "connection-name" } else { "welcome" }>
            <div class="frontispiece">
                <span data-swarm-home="" aria-hidden="true"></span>
                <div class="first-page" data-testid="provider-step">
                    <Show when=move || panel.selected.get().is_none() fallback=move || view! { <Connection panel /> }>
                        <h1 id="welcome">"Akash"<sup>"OS"</sup></h1>
                        <p class="arrival-story">
                            "You and Noor run Small Hours. In nine days you launch Moth, a paper lamp, in Tokyo."
                        </p>
                        <button class="begin" data-testid="provider-local" disabled=move || panel.busy.get()
                            on:click=move |_| panel.use_provider(None)>
                            "Try the sample studio"
                            <svg width="28" height="14" viewBox="0 0 28 14" fill="none" aria-hidden="true">
                                <path d="M1 7h25m-6-6 6 6-6 6" stroke="currentColor"
                                    stroke-width="1.4" stroke-linejoin="round" stroke-linecap="round" />
                            </svg>
                        </button>
                        <p class="sample-promise">"Sample data, no model. Nothing leaves this computer."</p>
                        <Show when=move || panel.shell.providers.with(|p| !p.is_empty())>
                            <p class="small connect-caption">"Or connect a model"</p>
                            <Providers panel />
                        </Show>
                    </Show>
                    <Feedback panel />
                </div>
            </div>
        </section>
    }
}

#[component]
fn Feedback(panel: Panel) -> impl IntoView {
    view! {
        <div class="connection-feedback" aria-live="polite">
            <Show when=move || panel.busy.get()>
                <span class="small">"One moment…"</span>
            </Show>
            {move || panel.error.get().map(|text| view! { <p role="alert">{text}</p> })}
        </div>
    }
}
