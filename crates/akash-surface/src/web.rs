//! A web placement and its `#lab/web` host. The camera belongs to the host.

use std::time::Duration;

use akash_proto::{DevServer, Live, WebAddress, WebFrame, WebPlayer};
use leptos::{ev, html, prelude::*};
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, ReferrerPolicy, RequestCache, RequestCredentials, RequestInit, RequestMode,
};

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
                <p class="small">"For a local server, enter http://localhost:3000 or http://127.0.0.1:3000 with your port."</p>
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
    Unavailable,
    External,
    OwnPort,
    Answered,
    Retrying,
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

    fn time_out(&mut self) -> bool {
        if *self != Self::Loading {
            return false;
        }
        *self = Self::Unavailable;
        true
    }

    fn server_start(self, server: DevServer, origin: &str) -> Self {
        if !server.can_preview_on(origin) {
            Self::OwnPort
        } else if self == Self::Loading {
            Self::Loading
        } else {
            Self::Waiting
        }
    }

    fn checking_server(self) -> bool {
        matches!(self, Self::Loading | Self::Answered | Self::Retrying)
    }

    fn server_reply(&mut self, answered: bool) -> bool {
        let next = if answered {
            Self::Answered
        } else {
            Self::Retrying
        };
        if !self.checking_server() || *self == next {
            return false;
        }
        *self = next;
        true
    }

    fn message(self, server: bool) -> &'static str {
        match self {
            Self::Waiting if server => "Open the preview to contact this port.",
            Self::Loading if server => "Checking the local server...",
            Self::Unavailable if server => "This browser couldn't start the preview.",
            Self::External if server => {
                "This browser can't isolate a local preview. Open it in your browser instead."
            }
            Self::OwnPort => "AkashOS can't preview its own port. Choose another port.",
            Self::Answered => "The server answered. If it blocks previews, use Open in browser.",
            Self::Retrying => "No answer on this port. Trying again automatically.",
            Self::Waiting => "Open this player to contact the site.",
            Self::Loading => "Loading the player...",
            Self::Ready => "",
            Self::Offline => "You're offline. Reconnect to open the player.",
            Self::Unavailable => "This player isn't available here.",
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
    let live = address.live();
    let frame = live.as_ref().and_then(Live::web_frame);
    let server = match live {
        Some(Live::DevServer(server)) => Some(server),
        _ => None,
    };
    let link = NodeRef::<html::A>::new();
    let opened = state.get_untracked() == WebState::Loading;
    if let Some(server) = server {
        // Loopback works without an Internet connection.
        state.update(|s| *s = s.server_start(server, &window().origin()));
    } else if frame.is_none() {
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
    let site = server.map_or_else(|| address.site().to_owned(), DevServer::url);
    let own_port = state.get_untracked() == WebState::OwnPort;
    let server = server.filter(|_| !own_port);
    view! {
        <section style="display:flex;flex-direction:column;overflow:clip"
            style:width=move || format!("{}px", size.get().0)
            style:height=move || format!("{}px", size.get().1)>
            <header style="display:flex;align-items:center;justify-content:space-between">
                <h2 style="overflow-wrap:anywhere">{site}</h2>
                <Show when=move || server.is_some() && state.get().checking_server()>
                    <button type="button" class="pen-link" on:click=move |_| state.set(WebState::Waiting)>
                        "Stop preview"
                    </button>
                </Show>
                {(!own_port).then(|| view! {
                    <a class="pen-link" node_ref=link href=address.href().to_owned()
                        target="_blank" rel="noopener noreferrer"
                        on:click=move |e| if !e.is_trusted() { e.prevent_default(); }
                        on:keydown=move |e| if e.key() == "Enter" && e.repeat() { e.prevent_default(); }>
                        "Open in browser"
                    </a>
                })}
            </header>
            <div style="position:relative;display:flex;flex-direction:column;align-items:start;flex:1;min-height:0">
                {frame.map(|frame| view! {
                    <Show when=move || state.get().mounted()>
                        <Player frame=frame.clone() state />
                    </Show>
                })}
                <p role="status">{move || state.get().message(server.is_some())}</p>
                {server.map(|server| view! {
                    <Show when=move || state.get().checking_server()>
                        <ServerPreview server state />
                    </Show>
                })}
                <Show when=move || matches!(state.get(), WebState::Waiting | WebState::Unavailable)>
                    <button type="button" class="pen-link" on:click=move |e| {
                        if e.is_trusted() {
                            state.set(if server.is_some() {
                                WebState::Loading
                            } else {
                                WebState::Loading.connection(window().navigator().on_line())
                            });
                        }
                    }>
                        {move || match (state.get(), server) {
                            (WebState::Waiting, Some(_)) => "Open preview",
                            (WebState::Waiting, None) => "Open player",
                            _ => "Try again",
                        }}
                    </button>
                </Show>
            </div>
        </section>
    }
}

#[component]
fn ServerPreview(server: DevServer, state: RwSignal<WebState>) -> impl IntoView {
    view! {
        <ServerCheck server state />
        <Show when=move || state.get() == WebState::Answered>
            <iframe title="Local development server" sandbox="allow-scripts allow-same-origin"
                prop:credentialless=true referrerpolicy="no-referrer"
                style="flex:1;min-height:0;border:0;width:100%" src=server.url()></iframe>
        </Show>
    }
}

/// Check just the loopback port the person opened. The caller owns the visible frame.
#[component]
pub(crate) fn ServerCheck(server: DevServer, state: RwSignal<WebState>) -> impl IntoView {
    // A frame fires load even on connection refusal. A no-CORS HEAD needs no
    // cooperation from the server, but must follow redirects. Give the check a
    // scriptless document whose CSP restricts even redirects to the chosen port.
    let policy = format!(
        r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; connect-src {}">"#,
        server.url()
    );
    let probe = NodeRef::<html::Iframe>::new();
    let loaded = RwSignal::new(false);
    Effect::new(move |_| {
        if !loaded.get() {
            return;
        }
        // Don't share ambient cookies across ports in a browser that can't
        // give the frame fresh storage.
        let Some(scope) = probe
            .get_untracked()
            .filter(|frame| frame.has_attribute("credentialless"))
            .and_then(|frame| frame.content_document())
            .filter(|doc| doc.url().as_deref() == Ok("about:srcdoc"))
            .and_then(|doc| doc.default_view())
        else {
            state.set(WebState::External);
            return;
        };
        let request = RequestInit::new();
        request.set_method("HEAD");
        request.set_mode(RequestMode::NoCors);
        request.set_credentials(RequestCredentials::Omit);
        request.set_referrer_policy(ReferrerPolicy::NoReferrer);
        request.set_cache(RequestCache::NoStore);
        let pending = StoredValue::new_local(None::<AbortController>);
        on_cleanup(move || {
            if let Some(request) = pending.get_value() {
                request.abort();
            }
        });
        let check = move || {
            if let Some(previous) = pending.get_value() {
                previous.abort();
                state.maybe_update(|s| s.server_reply(false));
            }
            let Ok(controller) = AbortController::new() else {
                state.set(WebState::Unavailable);
                return;
            };
            let signal = controller.signal();
            pending.set_value(Some(controller));
            request.set_signal(Some(&signal));
            let reply = scope.fetch_with_str_and_init(&server.url(), &request);
            spawn_local(async move {
                // Opaque success means HTTP answered, not that framing is permitted.
                let answered = JsFuture::from(reply).await.is_ok();
                if !signal.aborted() {
                    pending.set_value(None);
                    state.maybe_update(|s| s.server_reply(answered));
                }
            });
        };
        check();
        match set_interval_with_handle(check, Duration::from_secs(2)) {
            Ok(timer) => on_cleanup(move || timer.clear()),
            Err(_) => state.set(WebState::Unavailable),
        }
    });
    view! {
        <iframe hidden title="Local server check" node_ref=probe sandbox="allow-same-origin"
            prop:credentialless=true referrerpolicy="no-referrer" srcdoc=policy
            on:load=move |_| loaded.set(true)></iframe>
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
        if !e.is_trusted() || !state.get_untracked().mounted() {
            return;
        }
        let Some(child) = node.get_untracked().and_then(|f| f.content_window()) else {
            return;
        };
        let from_child = e
            .source()
            .is_some_and(|from| js_sys::Object::is(&from, &child));
        let Some(key) = message_key(player, &e.origin(), from_child) else {
            return;
        };
        if let Some(status) = read_message(player, key, e.data()) {
            state.set(status);
        }
    });
    on_cleanup(move || messages.remove());

    // A cross-origin iframe fires `load` even for a failed navigation. Only
    // the player's own ready event can replace the loading notice.
    let timer = set_timeout_with_handle(
        move || state.maybe_update(WebState::time_out),
        Duration::from_secs(10),
    );
    match timer {
        Ok(timer) => on_cleanup(move || timer.clear()),
        Err(_) => state.set(WebState::Unavailable),
    }
    view! {
        <iframe node_ref=node title=frame.title sandbox=frame.sandbox referrerpolicy=frame.referrer_policy
            style="position:absolute;inset:0;border:0;width:100%;height:100%"
            style:visibility=move || if state.get() == WebState::Ready { "visible" } else { "hidden" }
            on:load=move |_| {
                if let Some(child) = node.get_untracked().and_then(|f| f.content_window())
                    && listen(player, &child).is_err()
                {
                    state.set(WebState::Unavailable);
                }
            }
            on:error=move |_| state.set(WebState::Unavailable)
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

fn message_key(player: WebPlayer, origin: &str, from_child: bool) -> Option<&'static str> {
    if !from_child || origin != player.origin() {
        return None;
    }
    Some(match player {
        WebPlayer::YouTube | WebPlayer::Vimeo => "event",
        WebPlayer::Spotify => "type",
    })
}

// js_sys::JSON::parse takes &str. Keep the provider's packet in JS instead
// of copying it into Wasm and back just to inspect a signal.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = JSON, js_name = parse)]
    fn parse_packet(text: &JsValue) -> Result<JsValue, JsValue>;
}

fn read_message(player: WebPlayer, key: &str, data: JsValue) -> Option<WebState> {
    let message = if data.is_string() {
        parse_packet(&data).ok()?
    } else {
        data
    };
    let field = |key: &str| js_sys::Reflect::get(&message, &key.into()).ok();
    player_event(player, field(key)?, || field("info")?.as_f64())
}

fn player_event(
    player: WebPlayer,
    event: impl PartialEq<&'static str>,
    error_code: impl FnOnce() -> Option<f64>,
) -> Option<WebState> {
    let (ready, error) = match player {
        WebPlayer::YouTube => ("onReady", "onError"),
        WebPlayer::Vimeo | WebPlayer::Spotify => ("ready", "error"),
    };
    if event == ready {
        return Some(WebState::Ready);
    }
    if event != error {
        return None;
    }
    if player == WebPlayer::YouTube
        && !matches!(error_code()?, 2.0 | 5.0 | 100.0 | 101.0 | 150.0 | 153.0)
    {
        return None;
    }
    Some(WebState::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_code() -> Option<f64> {
        panic!("Only a YouTube onError signal may read an error code")
    }

    #[test]
    fn only_an_explicit_open_can_start_checking_a_different_port() {
        let server = DevServer {
            host: akash_proto::DevHost::Localhost,
            port: 3000.try_into().unwrap(),
        };
        let origin = "http://127.0.0.1:7777";
        for restored in [WebState::default(), WebState::Answered, WebState::Retrying] {
            assert_eq!(restored.server_start(server, origin), WebState::Waiting);
        }
        let mut own = WebState::Loading.server_start(server, "http://127.0.0.1:3000");
        assert_eq!(own, WebState::OwnPort);
        assert!(!own.checking_server());
        assert!(!own.server_reply(true));
        assert!(
            WebState::Loading
                .server_start(server, origin)
                .checking_server()
        );
    }

    #[test]
    fn checks_recover_without_reloading_a_running_page_or_reviving_a_stopped_one() {
        let mut state = WebState::Loading;
        assert!(state.server_reply(false));
        assert_eq!(state, WebState::Retrying);
        assert!(state.server_reply(true));
        assert_eq!(state, WebState::Answered);
        assert!(!state.server_reply(true));
        assert!(state.server_reply(false));
        assert!(state.checking_server());
        assert!(state.server_reply(true));
        state = WebState::Waiting;
        assert!(!state.server_reply(true));
        assert!(!state.checking_server());
    }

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
        assert_eq!(
            WebState::Unavailable.connection(false),
            WebState::Unavailable
        );
    }

    #[test]
    fn a_silent_player_and_a_refused_video_offer_the_same_exit() {
        let mut silent = WebState::Loading;
        assert!(silent.time_out());
        assert_eq!(silent, WebState::Unavailable);
        assert!(!silent.mounted());
        let mut ready = player_event(WebPlayer::YouTube, "onReady", no_code).unwrap();
        assert!(!ready.time_out());
        assert_eq!(ready, WebState::Ready);
        for code in [101.0, 150.0] {
            assert_eq!(
                player_event(WebPlayer::YouTube, "onError", || Some(code)),
                Some(silent)
            );
        }
        assert_eq!(
            player_event(WebPlayer::Vimeo, "error", no_code),
            Some(silent)
        );
    }

    #[test]
    fn signals_require_both_the_frame_window_and_the_exact_provider_origin() {
        for player in [WebPlayer::YouTube, WebPlayer::Vimeo, WebPlayer::Spotify] {
            let origin = player.origin();
            assert_eq!(message_key(player, origin, false), None);
            assert_eq!(message_key(player, "null", true), None);
            assert_eq!(
                message_key(player, &format!("{origin}.example.org"), true),
                None
            );
            assert_eq!(message_key(player, &format!("{origin}:8443"), true), None);
        }
        let spotify = WebPlayer::Spotify;
        assert_eq!(message_key(spotify, WebPlayer::Vimeo.origin(), true), None);
        assert_eq!(message_key(spotify, spotify.origin(), true), Some("type"));
        let vimeo = WebPlayer::Vimeo;
        assert_eq!(message_key(vimeo, vimeo.origin(), true), Some("event"));
    }

    #[test]
    fn unrelated_events_and_error_text_are_not_player_state() {
        for code in [None, Some(150.5), Some(999.0)] {
            assert_eq!(player_event(WebPlayer::YouTube, "onError", || code), None);
        }
        assert_eq!(player_event(WebPlayer::YouTube, "ready", no_code), None);
        assert_eq!(
            player_event(WebPlayer::YouTube, "onStateChange", no_code),
            None
        );
        assert_eq!(
            player_event(WebPlayer::Vimeo, "PrivacyError", no_code),
            None
        );
        assert_eq!(player_event(WebPlayer::Spotify, "onReady", no_code), None);
        assert_eq!(
            player_event(WebPlayer::Spotify, "ready", no_code),
            Some(WebState::Ready)
        );
    }
}
