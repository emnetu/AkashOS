//! A web placement and its `#lab/web` host. The camera belongs to the host.

use std::time::Duration;

use akash_proto::{WebAddress, WebFrame, WebPlayer};
use leptos::{ev, html, prelude::*};
use wasm_bindgen::JsValue;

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
        <main class="lab" style="gap:1rem">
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
                    <LabWorld address />
                    <button type="button" class="pen-link" on:click=move |_| opened.set(None)>"Close"</button>
                }.into_any(),
                Err(message) => view! { <p role="alert">{message}</p> }.into_any(),
            })}
        </main>
    }
}

#[component]
fn LabWorld(address: WebAddress) -> impl IntoView {
    let scale = RwSignal::new(1.0);
    let away = RwSignal::new(false);
    let state = RwSignal::new(WebState::Loading);
    view! {
        <div>
            {[(0.2, "20%"), (0.42, "42%"), (1.0, "100%"), (2.0, "200%")].into_iter()
                .map(|(level, label)| view! {
                    <button type="button" class="pen-link" on:click=move |_| scale.set(level)
                        aria-pressed=move || (scale.get() == level).to_string()>{label}</button>
                    " "
                }).collect_view()}
            <button type="button" class="pen-link" on:click=move |_| away.update(|v| *v = !*v)>
                {move || if away.get() { "Return" } else { "Pan away" }}
            </button>
        </div>
        <div style="width:100%;overflow:auto;min-height:660px">
            <div style="width:fit-content;transform-origin:top left" inert=move || away.get()
                style:transform=move || {
                    let x = if away.get() { "-300%" } else { "31px" };
                    format!("translate({x},17px) scale({})", scale.get())
                }>
                <Web address size=(480.0, 316.0) state />
            </div>
        </div>
    }
}

/// Local to one placement. Restore pins as `Waiting`. Only a person's explicit
/// Open action should create a placement in `Loading`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WebState {
    #[default]
    Waiting,
    Loading,
    Ready,
    Offline,
    Refused,
    Failed,
    External,
}

impl WebState {
    fn mounted(self) -> bool {
        matches!(self, Self::Loading | Self::Ready)
    }

    fn connection(self, online: bool) -> Self {
        match (self, online) {
            // A player that is running copes with a short gap by itself. Taking it away
            // would lose the person's place in the video.
            (Self::Waiting | Self::Loading, false) => Self::Offline,
            (Self::Offline, true) => Self::Waiting,
            _ => self,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Waiting => "Open this player to contact the site.",
            Self::Loading => "Loading the player...",
            Self::Ready => "",
            Self::Offline => "You're offline. Reconnect to open the player.",
            Self::Refused => "This video can't be embedded here.",
            Self::Failed => "The player couldn't load here.",
            Self::External => "This site can't be shown here.",
        }
    }
}

/// Size is in world pixels. Keep this component keyed by placement and transform
/// an ancestor: moving the iframe to another parent or resetting `src` reloads it.
#[component]
pub fn Web(
    address: WebAddress,
    #[prop(into)] size: Signal<(f64, f64)>,
    state: RwSignal<WebState>,
) -> impl IntoView {
    let frame = address.live().and_then(|live| live.web_frame());
    let link = NodeRef::<html::A>::new();
    let opened = state.get_untracked() == WebState::Loading;
    if frame.is_none() {
        state.set(WebState::External);
    } else {
        let connection = move |online| state.update(|s| *s = s.connection(online));
        connection(window().navigator().on_line());
        let offline = window_event_listener(ev::offline, move |_| connection(false));
        let online = window_event_listener(ev::online, move |_| connection(true));
        on_cleanup(move || {
            offline.remove();
            online.remove();
        });
    }
    // Put the browser exit one Enter away on Open, not on a late refusal
    // that could steal focus after the person has moved elsewhere.
    Effect::new(move |_| {
        let status = state.get();
        if (status == WebState::Loading || (opened && status == WebState::External))
            && let Some(link) = link.get()
        {
            let focus = web_sys::FocusOptions::new();
            focus.set_prevent_scroll(true);
            let _ = link.focus_with_options(&focus);
        }
    });
    view! {
        <section style="display:flex;flex-direction:column;overflow:clip"
            style:width=move || format!("{}px", size.get().0)
            style:height=move || format!("{}px", size.get().1)>
            <header style="display:flex;align-items:center;justify-content:space-between">
                <h2 style="overflow-wrap:anywhere">{address.site().to_owned()}</h2>
                <a class="pen-link" node_ref=link href=address.href().to_owned()
                    target="_blank" rel="noopener noreferrer"
                    on:click=move |e| if !e.is_trusted() { e.prevent_default(); }
                    on:keydown=move |e| if e.key() == "Enter" && e.repeat() { e.prevent_default(); }>
                    "Open in browser"
                </a>
            </header>
            <div style="position:relative;flex:1;min-height:0">
                {frame.map(|frame| view! {
                    <Show when=move || state.get().mounted()>
                        <Player frame=frame.clone() state />
                    </Show>
                })}
                <p role="status">{move || state.get().message()}</p>
                <Show when=move || matches!(state.get(), WebState::Waiting | WebState::Failed | WebState::Refused)>
                    <button type="button" class="pen-link" on:click=move |e| {
                        if e.is_trusted() {
                            state.set(WebState::Loading.connection(window().navigator().on_line()));
                        }
                    }>
                        {move || if state.get() == WebState::Waiting { "Open player" } else { "Try again" }}
                    </button>
                </Show>
            </div>
        </section>
    }
}

#[component]
fn Player(frame: WebFrame, state: RwSignal<WebState>) -> impl IntoView {
    let node = NodeRef::<html::Iframe>::new();
    let player = frame.player;
    let mut src = frame.src;
    if player == WebPlayer::YouTube {
        src.push_str("?enablejsapi=1&origin=");
        src.push_str(&String::from(js_sys::encode_uri_component(
            &window().origin(),
        )));
    }

    let messages = window_event_listener(ev::message, move |e| {
        let Some(child) = node.get_untracked().and_then(|f| f.content_window()) else {
            return;
        };
        if !e.is_trusted()
            || !e
                .source()
                .is_some_and(|from| js_sys::Object::is(&from, &child))
            || !state.get_untracked().mounted()
        {
            return;
        }
        let data = e.data();
        let json = data
            .as_string()
            .or_else(|| js_sys::JSON::stringify(&data).ok().map(String::from));
        if let Some(status) = json.and_then(|json| player_event(player, &e.origin(), &json)) {
            state.set(status);
        }
    });
    on_cleanup(move || messages.remove());

    // A cross-origin iframe fires `load` even for a failed navigation. Only
    // the player's own ready event can replace the loading notice.
    let timer = set_timeout_with_handle(
        move || {
            if state.get_untracked() == WebState::Loading {
                state.set(WebState::Failed);
            }
        },
        Duration::from_secs(12),
    );
    match timer {
        Ok(timer) => on_cleanup(move || timer.clear()),
        Err(_) => state.set(WebState::Failed),
    }
    view! {
        <iframe node_ref=node title=frame.title sandbox=frame.sandbox referrerpolicy=frame.referrer_policy
            style="position:absolute;inset:0;border:0;width:100%;height:100%"
            style:visibility=move || if state.get() == WebState::Ready { "visible" } else { "hidden" }
            on:load=move |_| {
                if let Some(child) = node.get_untracked().and_then(|f| f.content_window())
                    && listen(player, &child).is_err()
                {
                    state.set(WebState::Failed);
                }
            }
            on:error=move |_| state.set(WebState::Failed)
            src=src></iframe>
    }
}

fn listen(player: WebPlayer, child: &web_sys::Window) -> Result<(), JsValue> {
    let send = |message: &str| child.post_message(&message.into(), player.origin());
    match player {
        WebPlayer::YouTube => {
            send(r#"{"event":"listening","id":1}"#)?;
            send(r#"{"event":"command","func":"addEventListener","args":["onError"]}"#)
        }
        WebPlayer::Vimeo => send(r#"{"method":"addEventListener","value":"error"}"#),
        WebPlayer::Spotify => Ok(()),
    }
}

fn player_event(player: WebPlayer, origin: &str, json: &str) -> Option<WebState> {
    if origin != player.origin() {
        return None;
    }
    let message: serde_json::Value = serde_json::from_str(json).ok()?;
    let key = if player == WebPlayer::Spotify {
        "type"
    } else {
        "event"
    };
    match (player, message[key].as_str()?) {
        (WebPlayer::YouTube, "onReady") | (WebPlayer::Vimeo | WebPlayer::Spotify, "ready") => {
            Some(WebState::Ready)
        }
        (WebPlayer::YouTube, "onError") if matches!(message["info"].as_u64(), Some(101 | 150)) => {
            Some(WebState::Refused)
        }
        (WebPlayer::Vimeo, "error")
            if matches!(
                message["data"]["name"].as_str(),
                Some("PrivacyError" | "PasswordError")
            ) =>
        {
            Some(WebState::Refused)
        }
        (WebPlayer::YouTube, "onError") | (WebPlayer::Vimeo | WebPlayer::Spotify, "error") => {
            Some(WebState::Failed)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnecting_never_reopens_a_player() {
        for state in [WebState::Waiting, WebState::Loading] {
            let disconnected = state.connection(false);
            assert_eq!(disconnected, WebState::Offline);
            assert!(!disconnected.mounted());
            assert_eq!(disconnected.connection(true), WebState::Waiting);
        }
        assert!(!WebState::default().connection(true).mounted());
        assert_eq!(WebState::Ready.connection(false), WebState::Ready);
        assert_eq!(WebState::Refused.connection(false), WebState::Refused);
    }

    #[test]
    fn a_ready_player_can_still_refuse_a_video() {
        let youtube =
            |json: &str| player_event(WebPlayer::YouTube, WebPlayer::YouTube.origin(), json);
        assert_eq!(youtube(r#"{"event":"onReady"}"#), Some(WebState::Ready));
        for code in [101, 150] {
            assert_eq!(
                youtube(&format!(r#"{{"event":"onError","info":{code}}}"#)),
                Some(WebState::Refused)
            );
        }
        assert_eq!(
            youtube(r#"{"event":"onError","info":100}"#),
            Some(WebState::Failed)
        );
        assert_eq!(
            player_event(
                WebPlayer::Vimeo,
                WebPlayer::Vimeo.origin(),
                r#"{"event":"error","data":{"name":"PrivacyError"}}"#
            ),
            Some(WebState::Refused)
        );
    }

    #[test]
    fn ready_requires_the_expected_origin_and_player_protocol() {
        let ready = r#"{"type":"ready"}"#;
        assert_eq!(
            player_event(WebPlayer::Spotify, WebPlayer::Spotify.origin(), ready),
            Some(WebState::Ready)
        );
        assert_eq!(player_event(WebPlayer::Spotify, "null", ready), None);
        assert_eq!(
            player_event(WebPlayer::Vimeo, WebPlayer::Vimeo.origin(), ready),
            None
        );
        for origin in ["null", "https://www.youtube-nocookie.com.example.org"] {
            assert_eq!(
                player_event(WebPlayer::YouTube, origin, r#"{"event":"onReady"}"#),
                None
            );
        }
    }
}
