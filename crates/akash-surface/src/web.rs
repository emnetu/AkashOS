//! `#lab/web`: a person opens one address. No boot, item, generated view,
//! location parameter or restored placement can initiate a request.

use akash_proto::{WebAddress, WebFrame};
use leptos::{html, prelude::*};

#[component]
pub fn Lab() -> impl IntoView {
    let field = NodeRef::<html::Input>::new();
    let opened = RwSignal::new(None);
    let open = move || {
        if let Some(field) = field.get_untracked() {
            opened.set(Some(WebAddress::parse(&field.value())));
        }
    };

    view! {
        <main class="lab">
            <div>
                <label>"Web address "
                    <input type="url" node_ref=field autocomplete="off" spellcheck="false"
                        autocapitalize="none" placeholder="https://" size="32"
                        on:keydown=move |e| {
                            if e.is_trusted() && e.key() == "Enter" && !e.is_composing() && !e.repeat() {
                                e.prevent_default();
                                open();
                            }
                        } />
                </label>
                <button type="button" class="pen-link" on:click=move |e| {
                    if e.is_trusted() {
                        open();
                    }
                }>"Open"</button>
                <p class="small">"Opening a player contacts YouTube, Vimeo or Spotify."</p>
            </div>
            {move || opened.get().map(|result| match result {
                Ok(address) => view! {
                    <Page address />
                    <button type="button" class="pen-link" on:click=move |_| opened.set(None)>"Close"</button>
                }.into_any(),
                Err(message) => view! { <p role="alert">{message}</p> }.into_any(),
            })}
        </main>
    }
}

#[component]
fn Page(address: WebAddress) -> impl IntoView {
    let frame = address.live().and_then(|live| live.web_frame());
    let link = NodeRef::<html::A>::new();
    if frame.is_none() {
        Effect::new(move |_| {
            if let Some(link) = link.get() {
                let _ = link.focus();
            }
        });
    }
    view! {
        <section class="lab-entry">
            <h1>{address.site().to_owned()}</h1>
            {match frame {
                Some(frame) => view! { <Player frame /> }.into_any(),
                None => view! { <p role="status">"This site can't be shown here."</p> }.into_any(),
            }}
            <a class="pen-link" node_ref=link href=address.href().to_owned() target="_blank" rel="noopener noreferrer"
                on:click=move |e| if !e.is_trusted() { e.prevent_default(); }
                on:keydown=move |e| if e.key() == "Enter" && e.repeat() { e.prevent_default(); }>
                "Open in browser"
            </a>
        </section>
    }
}

/// On the canvas keep this iframe mounted, keyed by placement. Only the
/// wrapper moves: removing, reparenting or rewriting `src` restarts playback.
#[component]
fn Player(frame: WebFrame) -> impl IntoView {
    let far = RwSignal::new(false);
    let away = RwSignal::new(false);
    view! {
        <div>
            <button type="button" class="pen-link" on:click=move |_| far.update(|v| *v = !*v)>
                {move || if far.get() { "Actual size" } else { "Zoom out" }}
            </button>
            " / "
            <button type="button" class="pen-link" on:click=move |_| away.update(|v| *v = !*v)>
                {move || if away.get() { "Return" } else { "Pan away" }}
            </button>
        </div>
        <div style="width:min(100%,48rem);overflow:clip">
            <div style="transform-origin:top left" inert=move || away.get()
                style:transform=move || match (away.get(), far.get()) {
                    (true, _) => "translateX(-120vw)",
                    (false, true) => "scale(0.42)",
                    _ => "none",
                }>
                <iframe title=frame.title sandbox=frame.sandbox referrerpolicy=frame.referrer_policy
                    style="display:block;border:0;width:100%;aspect-ratio:16/9;min-height:12rem"
                    src=frame.src></iframe>
            </div>
        </div>
    }
}
