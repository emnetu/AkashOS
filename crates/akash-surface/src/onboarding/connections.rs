use std::time::Duration;

use akash_proto::{Connect, ProviderId, ProviderState, ProviderStatus};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Panel,
    sign_in::{Methods, Waiting, open_sign_in},
};
use crate::live;

impl Panel {
    pub(super) fn connect(self, id: ProviderId, how: Connect) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.error.set(None);
        let starting_sign_in = matches!(how, Connect::SignIn);
        spawn_local(async move {
            let result = live::connect(id, how).await;
            self.busy.set(false);
            match result {
                Ok(status) if status.id == id => {
                    let connected = matches!(status.state, ProviderState::Connected { .. });
                    if starting_sign_in
                        && self.selected.get_untracked() == Some(id)
                        && let ProviderState::AwaitingSignIn { url, .. } = &status.state
                    {
                        open_sign_in(id, url);
                    }
                    self.replace(status);
                    if connected && self.selected.get_untracked() == Some(id) {
                        self.use_provider(Some(id));
                    }
                }
                Ok(_) => self
                    .error
                    .set(Some("The reply was for a different provider.".into())),
                Err(error) => self.error.set(Some(error)),
            }
        });
    }

    fn replace(self, status: ProviderStatus) {
        self.shell.providers.update(|all| {
            if let Some(existing) = all.iter_mut().find(|p| p.id == status.id) {
                *existing = status;
            }
        });
    }

    pub(super) fn disconnect(self, id: ProviderId) {
        self.busy.set(true);
        self.error.set(None);
        spawn_local(async move {
            let result = live::disconnect(id).await;
            self.busy.set(false);
            match result {
                Ok(status) if status.id == id && status.state == ProviderState::Disconnected => {
                    self.replace(status);
                    self.select(None);
                    // DELETE already cleared the active provider in the service.
                    self.shell.settings.update(|settings| {
                        if settings.provider == Some(id) {
                            settings.provider = None;
                        }
                    });
                }
                Ok(_) => self
                    .error
                    .set(Some("The provider didn't confirm disconnection.".into())),
                Err(error) => self.error.set(Some(error)),
            }
        });
    }

    pub(super) fn follow_sign_in(self) {
        Effect::new(move |_| {
            let Some(ProviderStatus {
                id,
                state: ProviderState::AwaitingSignIn { expires_ms, .. },
                ..
            }) = self.status()
            else {
                return;
            };
            if self.busy.get()
                || self.error.with(Option::is_some)
                || self.shell.now_ms.get() >= expires_ms
            {
                return;
            }
            let timer = set_timeout_with_handle(
                move || {
                    spawn_local(async move {
                        let result = live::providers().await;
                        let pending = self.shell.providers.with_untracked(|all| {
                            all.iter().any(|p| p.id == id && matches!(p.state,
                                ProviderState::AwaitingSignIn { expires_ms: end, .. } if end == expires_ms))
                        });
                        if !pending
                            || self.selected.get_untracked() != Some(id)
                            || self.busy.get_untracked()
                        {
                            return;
                        }
                        match result {
                            Ok(statuses) => {
                                let status = statuses.iter().find(|p| p.id == id);
                                let connected = status.is_some_and(|p| {
                                    matches!(p.state, ProviderState::Connected { .. })
                                });
                                if status.is_none() {
                                    self.error
                                        .set(Some("This provider is no longer available.".into()));
                                    return;
                                }
                                self.shell.providers.set(statuses);
                                if connected {
                                    self.use_provider(Some(id));
                                }
                            }
                            Err(error) => self.error.set(Some(error)),
                        }
                    });
                },
                Duration::from_millis(2500),
            );
            match timer {
                Ok(timer) => on_cleanup(move || timer.clear()),
                Err(_) => self
                    .error
                    .set(Some("Could not check the sign-in. Try again.".into())),
            }
        });
    }
}

#[component]
pub(super) fn Providers(panel: Panel) -> impl IntoView {
    view! {
        <div class="provider-choices">
            {move || panel.shell.providers.get().into_iter().map(|provider| {
                let id = provider.id;
                let active = move || panel.shell.settings.with(|s| s.provider == Some(id));
                let available = !provider.methods.is_empty() || matches!(provider.state, ProviderState::Connected { .. });
                view! {
                    <button class="pen-link" disabled=move || !available || panel.busy.get()
                        title=provider.maker class:connected=active on:click=move |_| panel.select(Some(id))>
                        {provider.label}
                    </button>
                }
            }).collect_view()}
        </div>
    }
}

#[component]
pub(super) fn Connection(panel: Panel) -> impl IntoView {
    // A status poll with no change mustn't replace the focused link or selected code.
    let current = Memo::new(move |_| panel.status());
    view! {
        <button class="small pen-link" disabled=move || panel.busy.get() on:click=move |_| panel.select(None)>"Back"</button>
        {move || current.get().map(|status| {
            let id = status.id;
            let maker = match id {
                ProviderId::Claude => "Anthropic",
                ProviderId::Gpt => "OpenAI",
                ProviderId::Copilot => "GitHub",
            };
            let explain = !matches!(status.state, ProviderState::AwaitingSignIn { .. });
            let state = match status.state {
                ProviderState::Connected { model, account, .. } => {
                    let confirm = RwSignal::new(false);
                    view! {
                        <p>{model}</p>
                        {account.map(|name| view! { <p class="small">{name}</p> })}
                        {(id == ProviderId::Gpt).then(|| view! { <super::plan::InUse /> })}
                        <Show when=move || panel.shell.settings.with(|s| !s.onboarded || s.provider != Some(id))>
                            <button class="begin" disabled=move || panel.busy.get()
                                on:click=move |_| panel.use_provider(Some(id))>"Use this model"</button>
                        </Show>
                        <Show when=move || confirm.get() fallback=move || view! {
                            <button class="connection-action pen-link" on:click=move |_| confirm.set(true)>"Disconnect"</button>
                        }>
                            <p class="small">"Remove this connection from the device?"</p>
                            <button class="connection-action pen-link" disabled=move || panel.busy.get()
                                on:click=move |_| panel.disconnect(id)>"Remove connection"</button>
                        </Show>
                    }.into_any()
                }
                ProviderState::AwaitingSignIn { url, code, expires_ms } => view! {
                    <Waiting panel id url code expires_ms />
                }.into_any(),
                other => view! {
                    {if let ProviderState::Failed { message } = other {
                        Some(view! { <p role="alert">{message}</p> })
                    } else { None }}
                    <Methods panel id methods=status.methods />
                }.into_any(),
            };
            view! {
                <h2 class="say" data-size="head" id="connection-name">{status.label}</h2>
                {explain.then(|| view! {
                    <p class="sharing">
                        "When you ask, "{maker}" gets your question, names, titles and short extracts from matching items. "
                        "AkashOS never sends your whole collection or email addresses."
                    </p>
                    <p class="sharing">"Without a model, nothing leaves this computer."</p>
                })}
                <div class="connection-body">{state}</div>
            }
        })}
    }
}
