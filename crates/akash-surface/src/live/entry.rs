use akash_proto::{WindowProof, WindowTicket};
use leptos::prelude::*;
use wasm_bindgen::JsValue;
use web_sys::Storage;

const KEY: &str = "akash.window";
const REOPEN: &str = "Run AkashOS again to open its window.";

thread_local! {
    static CLOSED: ArcRwSignal<bool> = ArcRwSignal::new(false);
}

pub fn window_open() -> bool {
    CLOSED.with(|closed| !closed.get())
}

#[component]
pub fn Reopen() -> impl IntoView {
    view! {
        <main class="start-trouble" role="status">
            <h1 class="say" data-size="head">"AkashOS"</h1>
            <p>{REOPEN}</p>
        </main>
    }
}

pub(super) fn close() -> String {
    CLOSED.with(|closed| closed.set(true));
    if let Ok(Some(storage)) = window().session_storage()
        && storage.remove_item(KEY).is_err()
    {
        leptos::logging::warn!("Could not clear this window's session.");
    }
    REOPEN.into()
}

/// Strip the fragment synchronously, before starting any request or storing anything.
pub(super) fn take_ticket() -> Result<Option<WindowTicket>, String> {
    let location = window().location();
    let hash = location.hash().map_err(|_| close())?;
    let Some(ticket) = hash.strip_prefix("#enter=") else {
        return Ok(None);
    };
    let url = web_sys::Url::new(&location.href().map_err(|_| close())?).map_err(|_| close())?;
    url.set_hash("");
    window()
        .history()
        .and_then(|history| history.replace_state_with_url(&JsValue::NULL, "", Some(&url.href())))
        .map_err(|_| close())?;
    Ok(Some(WindowTicket {
        ticket: ticket.into(),
    }))
}

fn storage() -> Result<Storage, String> {
    window()
        .session_storage()
        .map_err(|_| close())?
        .ok_or_else(close)
}

pub(super) fn remember(window: WindowProof) -> Result<(), String> {
    storage()?.set_item(KEY, &window.proof).map_err(|_| close())
}

pub(super) fn proof() -> Result<String, String> {
    storage()?
        .get_item(KEY)
        .map_err(|_| close())?
        .ok_or_else(close)
}
