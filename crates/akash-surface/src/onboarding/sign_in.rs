use akash_proto::{Connect, ConnectMethod, ProviderId};
use leptos::prelude::*;

use super::Panel;
use crate::live;

pub(crate) fn sign_in_url(id: ProviderId, value: &str) -> Option<String> {
    let host = match id {
        ProviderId::Gpt => "auth.openai.com",
        ProviderId::Copilot => "github.com",
        ProviderId::Claude => return None,
    };
    let url = web_sys::Url::new(value).ok()?;
    (url.protocol() == "https:"
        && url.host() == host
        && url.username().is_empty()
        && url.password().is_empty())
    .then(|| url.href())
}

pub(super) fn open_sign_in(id: ProviderId, value: &str) {
    // The waiting page keeps an ordinary link for browsers that block a new tab.
    if let Some(url) = sign_in_url(id, value)
        && window()
            .open_with_url_and_target_and_features(&url, "_blank", "noopener,noreferrer")
            .is_err()
    {
        leptos::logging::warn!("Couldn't open the provider page. Use the sign-in link.");
    }
}

#[component]
pub(super) fn Methods(panel: Panel, id: ProviderId, methods: Vec<ConnectMethod>) -> impl IntoView {
    let sign_in = id != ProviderId::Claude && methods.contains(&ConnectMethod::SignIn);
    let key = id != ProviderId::Copilot && methods.contains(&ConnectMethod::ApiKey);
    let preview = live::preview();
    let by_key = RwSignal::new(!sign_in);
    let start = move |_| panel.connect(id, Connect::SignIn);
    let disabled = move || preview || panel.busy.get();
    view! {
        <Show when=move || preview>
            <p class="small">"Connections are off in this preview. Open AkashOS without the preview to connect."</p>
        </Show>
        <Show when=move || sign_in && id == ProviderId::Gpt>
            <p>"Use your ChatGPT plan or credits for eligible requests in AkashOS."</p>
            <button class="chatgpt-sign-in" data-oai-siwc-button="" disabled=disabled on:click=start>
                "Continue with ChatGPT"
            </button>
        </Show>
        <Show when=move || sign_in && id == ProviderId::Copilot>
            <p>"GitHub will ask for a short code. We'll show it here."</p>
            <button class="begin" disabled=disabled on:click=start>"Continue with GitHub"</button>
        </Show>
        <Show when=move || key && sign_in>
            <button class="pen-link small" aria-expanded=move || by_key.get().to_string()
                disabled=disabled on:click=move |_| by_key.update(|show| *show = !*show)>
                "Use an OpenAI API key instead"
            </button>
        </Show>
        <Show when=move || key && by_key.get() && !preview>
            <KeyEntry panel id />
        </Show>
        <Show when=move || !sign_in && !key>
            <p>"This connection isn't available on this device."</p>
        </Show>
    }
}

#[component]
pub(super) fn Waiting(
    panel: Panel,
    id: ProviderId,
    url: String,
    code: Option<String>,
    expires_ms: i64,
) -> impl IntoView {
    let link = sign_in_url(id, &url);
    view! {
        <Show when=move || panel.shell.now_ms.get() < expires_ms fallback=move || view! {
            <p role="alert">"This sign-in expired."</p>
            <button class="begin" disabled=move || panel.busy.get()
                on:click=move |_| panel.connect(id, Connect::SignIn)>"Start again"</button>
        }>
            {match code.clone() {
                Some(code) => view! {
                    <p>"Enter this code on the provider's sign-in page."</p>
                    <p class="sign-in-code">{code}</p>
                }.into_any(),
                None => view! {
                    <p>"Finish signing in with OpenAI in the other tab. We'll pick up here when you're done."</p>
                }.into_any(),
            }}
            {match link.clone() {
                Some(url) => view! {
                    <a class="pen-link" href=url target="_blank" rel="noopener noreferrer">"Open sign-in page"</a>
                }.into_any(),
                None => view! { <p role="alert">"The sign-in address isn't valid."</p> }.into_any(),
            }}
            <Show when=move || panel.error.with(Option::is_some)
                fallback=move || view! { <p role="status" class="small">"Waiting for confirmation…"</p> }>
                <button class="pen-link" on:click=move |_| panel.error.set(None)>"Check again"</button>
            </Show>
        </Show>
        <button class="connection-action pen-link" disabled=move || panel.busy.get()
            on:click=move |_| panel.disconnect(id)>"Cancel sign-in"</button>
    }
}

#[component]
fn KeyEntry(panel: Panel, id: ProviderId) -> impl IntoView {
    let field = NodeRef::<leptos::html::Input>::new();
    let submit = move |event: web_sys::SubmitEvent| {
        event.prevent_default();
        if let Some(field) = field.get_untracked() {
            let key = field.value().trim().to_owned();
            field.set_value("");
            if key.is_empty() {
                panel.error.set(Some("Enter an API key to connect.".into()));
            } else {
                panel.connect(id, Connect::ApiKey { key });
            }
        }
    };
    let (label, url) = match id {
        ProviderId::Claude => (
            "Anthropic Console",
            "https://platform.claude.com/settings/keys",
        ),
        _ => ("OpenAI Platform", "https://platform.openai.com/api-keys"),
    };
    view! {
        <form class="key-entry" autocomplete="off" on:submit=submit>
            <p>"You can create a key in the "
                <a class="pen-link" href=url target="_blank" rel="noopener noreferrer">{label}</a>
                ". API usage is billed separately."
            </p>
            <label>
                "API key"
                <input node_ref=field type="password" autocomplete="off" spellcheck="false"
                    autocapitalize="none" required disabled=move || panel.busy.get() />
            </label>
            <p class="small">"Sent only to your AkashOS service. Not saved in this browser."</p>
            <button class="begin" type="submit" disabled=move || panel.busy.get()>"Connect"</button>
        </form>
    }
}
