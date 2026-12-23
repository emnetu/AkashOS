//! The provider's own page, or a key that leaves the field as soon as it is submitted.

use akash_proto::{Connect, ConnectMethod, ProviderId};
use leptos::{html, prelude::*, task::spawn_local};
use wasm_bindgen_futures::JsFuture;

use super::flow::Flow;
use crate::onboarding::sign_in_url;

#[component]
pub(super) fn Methods(flow: Flow, id: ProviderId, methods: Vec<ConnectMethod>) -> impl IntoView {
    let sign_in = id != ProviderId::Claude && methods.contains(&ConnectMethod::SignIn);
    let key = id != ProviderId::Copilot && methods.contains(&ConnectMethod::ApiKey);
    let by_key = RwSignal::new(!sign_in);
    let busy = move || flow.busy.with(Option::is_some);
    let begin = move |event: web_sys::MouseEvent| {
        if event.is_trusted() {
            flow.change(id, Some(Connect::SignIn));
        }
    };
    view! {
        {(sign_in && id == ProviderId::Copilot).then(|| view! {
            <p>"Sign in once to use Copilot throughout AkashOS. GitHub will ask for a short code."</p>
            <button class="primary" data-first data-field="github" disabled=busy on:click=begin>
                "Continue with GitHub"
            </button>
        })}
        {(sign_in && id == ProviderId::Gpt).then(|| view! {
            <p>"Eligible requests use your ChatGPT plan or credits."</p>
            <button class="primary" data-oai-siwc-button="" data-first data-field="chatgpt"
                disabled=busy on:click=begin>"Continue with ChatGPT"</button>
        })}
        {(key && sign_in).then(|| view! {
            <button class="link" disabled=busy aria-expanded=move || by_key.get().to_string()
                on:click=move |_| by_key.update(|show| *show = !*show)>
                "Use an OpenAI API key instead"
            </button>
        })}
        <Show when=move || key && by_key.get()>
            <Key flow id first=!sign_in />
        </Show>
        {(!sign_in && !key).then(|| view! {
            <p role="status">"This connection isn't available here."</p>
        })}
    }
}

#[component]
fn Key(flow: Flow, id: ProviderId, first: bool) -> impl IntoView {
    let field = NodeRef::<html::Input>::new();
    let busy = move || flow.busy.with(Option::is_some);
    let submit = move |event: web_sys::SubmitEvent| {
        event.prevent_default();
        if !event.is_trusted() || flow.busy.get_untracked().is_some() {
            return;
        }
        let Some(field) = field.get_untracked() else {
            return;
        };
        let key = field.value().trim().to_owned();
        field.set_value("");
        if key.is_empty() {
            flow.problem
                .set(Some((id, "Enter an API key to connect.".into())));
            return;
        }
        flow.change(id, Some(Connect::ApiKey { key }));
    };
    let (name, url) = match id {
        ProviderId::Claude => (
            "Anthropic Console",
            "https://platform.claude.com/settings/keys",
        ),
        _ => ("OpenAI Platform", "https://platform.openai.com/api-keys"),
    };
    view! {
        <p>"Get a key from "
            <a class="link" href=url target="_blank" rel="noopener noreferrer">{name}</a>
            ". API usage is billed separately."
        </p>
        <form class="line" autocomplete="off" on:submit=submit>
            <input class="field" type="password" node_ref=field data-field="api-key"
                data-first=first.then_some("") aria-label="API key" placeholder="API key"
                required autocomplete="off" autocapitalize="none" spellcheck="false" disabled=busy />
            <button type="submit" class="primary" disabled=busy>"Connect"</button>
        </form>
        <small>"Your key goes to the AkashOS service, not into browser storage."</small>
    }
}

#[component]
pub(super) fn Waiting(
    flow: Flow,
    id: ProviderId,
    url: String,
    code: Option<String>,
    expires_ms: i64,
) -> impl IntoView {
    let valid = sign_in_url(id, &url);
    let busy = move || flow.busy.with(Option::is_some);
    let (label, waiting) = match id {
        ProviderId::Copilot => ("github.com/login/device", "Waiting for GitHub"),
        _ => ("auth.openai.com", "Waiting for OpenAI"),
    };
    view! {
        <Show when=move || flow.world.shell.now_ms.get() < expires_ms fallback=move || view! {
            <p role="alert">"This sign-in expired."</p>
            <button class="primary" data-first disabled=busy
                on:click=move |_| flow.change(id, Some(Connect::SignIn))>"Start again"</button>
        }>
            {match (valid.clone(), code.clone()) {
                (Some(link), code) if (id == ProviderId::Copilot) == code.is_some() => view! {
                    {code.map(|code| view! { <Code code /> })}
                    <p>"Finish signing in at "
                        <a class="link" data-field="sign-in" data-first href=link
                            target="_blank" rel="noopener noreferrer">{label}</a>
                        ", then come back here."
                    </p>
                    {move || match flow.paused.get() {
                        Some(error) => view! {
                            <p role="alert">{error}</p>
                            <button class="link" on:click=move |_| flow.paused.set(None)>
                                "Check again"
                            </button>
                        }.into_any(),
                        None => view! { <p role="status">{waiting}</p> }.into_any(),
                    }}
                }.into_any(),
                _ => view! { <p role="alert">"The sign-in details aren't valid. Cancel and try again."</p> }.into_any(),
            }}
        </Show>
        <button class="link" disabled=busy on:click=move |_| flow.change(id, None)>
            "Cancel sign-in"
        </button>
    }
}

#[component]
fn Code(code: String) -> impl IntoView {
    let field = NodeRef::<html::Input>::new();
    let note = RwSignal::new("");
    let select = move || {
        if let Some(field) = field.get_untracked() {
            field.select();
        }
    };
    // On a second click Chrome can clear the selection after the click handler runs.
    let keep_selection = |event: web_sys::MouseEvent| {
        if event.button() == 0 {
            event.prevent_default();
        }
    };
    let copy = move |event: web_sys::MouseEvent| {
        if !event.is_trusted() {
            return;
        }
        let Some(field) = field.get_untracked() else {
            return;
        };
        select();
        let board = window().navigator().clipboard();
        let fallback = "Press Ctrl+C or Command+C to copy the selection.";
        if board.is_undefined() {
            return note.set(fallback);
        }
        let copied = board.write_text(&field.value());
        spawn_local(async move {
            let text = match JsFuture::from(copied).await {
                Ok(_) => "Copied",
                Err(_) => fallback,
            };
            note.try_set(text);
        });
    };
    view! {
        <div class="line" style="flex-wrap:wrap">
            <input class="field" aria-label="GitHub code" data-field="code" node_ref=field
                readonly prop:value=code on:mouseup=keep_selection on:click=move |_| select()
                style="font-family:var(--code);font-size:var(--size-clock);width:100%" />
            <button class="secondary" on:click=copy>"Copy code"</button>
            <small role="status">{move || note.get()}</small>
        </div>
    }
}
