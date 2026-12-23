use akash_proto::{ConnectMethod, ProviderId, ProviderState, ProviderStatus};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::Panel;
use crate::{live, shell::Shell};

fn signed_in(providers: &[ProviderStatus]) -> bool {
    providers.iter().any(|p| {
        p.id == ProviderId::Gpt
            && matches!(
                p.state,
                ProviderState::Connected {
                    method: ConnectMethod::SignIn,
                    ..
                }
            )
    })
}

pub fn using(shell: Shell) -> bool {
    shell.settings.with(|s| s.provider == Some(ProviderId::Gpt))
        && shell.providers.with(|all| signed_in(all))
}

pub(super) fn first_use(shell: Shell) -> bool {
    shell.settings.with(|s| s.onboarded && !s.chatgpt_plan_seen) && using(shell)
}

impl Panel {
    pub(super) fn acknowledge(self) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.close();
        self.shell.settings.update(|s| s.chatgpt_plan_seen = true);
        let settings = self.shell.settings.get_untracked();
        spawn_local(async move {
            if let Err(error) = live::settings(&settings).await {
                self.shell
                    .canvas
                    .trouble("Couldn't remember this choice", error);
            }
            self.busy.set(false);
        });
    }
}

pub(super) fn confirmation(panel: Panel) -> impl IntoView {
    view! {
        <h2 class="say" data-size="head">"You're using your ChatGPT plan"</h2>
        <p class="sharing">
            "Eligible requests in AkashOS use your ChatGPT plan or credits. "
            "You can manage usage in ChatGPT settings."
        </p>
        <div class="plan-actions">
            <button type="button" class="begin" autofocus on:click=move |_| panel.acknowledge()>"Got it"</button>
            <ManageUsage />
        </div>
    }
}

#[component]
pub fn InUse() -> impl IntoView {
    let shell = Shell::expect();
    view! {
        <Show when=move || using(shell)>
            <p class="plan-use small">"Using ChatGPT plan" <ManageUsage /></p>
        </Show>
    }
}

#[component]
pub fn ReturnPage(connected: bool) -> impl IntoView {
    let shell = Shell::expect();
    // The fragment is only a routing hint. It cannot establish a connection.
    let message = move || {
        if !connected {
            (
                "Sign-in didn't finish",
                "Go back to AkashOS and try again. You can close this tab.",
            )
        } else if shell.connection.boot_error.with(Option::is_some) {
            (
                "Couldn't check the connection",
                "Go back to AkashOS to check your connection.",
            )
        } else if !shell.booted.get() {
            ("Checking your connection", "One moment…")
        } else if shell.providers.with(|all| signed_in(all)) {
            (
                "You're connected",
                "You can close this tab and return to AkashOS.",
            )
        } else {
            (
                "Not connected",
                "Go back to AkashOS and sign in again. You can close this tab.",
            )
        }
    };
    view! {
        <main class="arrival">
            <div class="frontispiece sign-in-return">
                <span data-swarm-home="" aria-hidden="true"></span>
                <div role="status">
                    <h1 class="say">{move || message().0}</h1>
                    <p class="arrival-story">{move || message().1}</p>
                </div>
            </div>
        </main>
    }
}

#[component]
pub fn ManageUsage() -> impl IntoView {
    view! {
        <a class="pen-link" href="https://chatgpt.com/settings/usage"
            target="_blank" rel="noopener noreferrer">"Manage usage"</a>
    }
}
