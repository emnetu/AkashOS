//! The page beside the code. Only opening an address starts looking for its server.

use akash_proto::{Deed, DevServer, Live, Offer, WebAddress};
use akash_space::Size;
use leptos::{html, prelude::*};

use super::{
    super::{
        areas::{self, Words},
        focus::{self, Why},
        layout::{GAP, READABLE},
        state::{New, Thing, World},
    },
    Body,
    head::stay,
    state::{Area, Work},
};
use crate::web::{ServerCheck, WebState};

pub const SIZE: Size = Size { w: 556.0, h: 360.0 };
const PAGE: &str = "page";
const ADDRESS: &str = "Enter a port or an address like localhost:4173 or 127.0.0.1:4173.";
const OWN_PORT: &str = "AkashOS can't preview its own port. Choose another port.";

#[derive(Clone, Copy)]
pub struct Page {
    entering: RwSignal<bool>,
    server: RwSignal<Option<DevServer>>,
    state: RwSignal<WebState>,
}

impl Page {
    pub(super) fn new() -> Self {
        Self {
            entering: RwSignal::new(false),
            server: RwSignal::new(None),
            state: RwSignal::new(WebState::Waiting),
        }
    }

    fn watch(self, server: Option<DevServer>) {
        self.entering.set(false);
        if self.server.get_untracked() != server {
            self.state.set(match server {
                Some(_) => WebState::Loading,
                None => WebState::Waiting,
            });
            self.server.set(server);
        }
    }

    fn preview(self) -> Option<New> {
        let server = self
            .server
            .get()
            .filter(|_| self.state.get() == WebState::Answered)?;
        Some(New {
            id: PAGE.into(),
            title: "Page".into(),
            line: server.url(),
            body: areas::Body::Work(Body::Page(self)),
        })
    }
}

fn address(text: &str, origin: &str) -> Result<DevServer, &'static str> {
    let text = text.trim();
    let url = if text.bytes().all(|b| b.is_ascii_digit()) {
        format!("http://127.0.0.1:{text}")
    } else if !text.contains("://") {
        format!("http://{text}")
    } else {
        text.to_owned()
    };
    let Some(Live::DevServer(server)) = WebAddress::parse(&url).ok().and_then(|url| url.live())
    else {
        return Err(ADDRESS);
    };
    server
        .can_preview_on(origin)
        .then_some(server)
        .ok_or(OWN_PORT)
}

pub fn offer(words: &Words) -> Option<Offer> {
    let rest = words.after(&["open page", "open server", "page", "server"]);
    if rest == *words || !rest.text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port = rest.text.parse::<u16>().ok().filter(|port| *port != 0)?;
    Some(Offer {
        label: format!("Open page on port {port}"),
        effect: format!("Shows http://127.0.0.1:{port}/ beside the code."),
        way_back: true,
        deed: Deed::OpenServer { port },
    })
}

pub fn run(world: World, deed: Deed) -> Option<Deed> {
    let Deed::OpenServer { port } = deed else {
        return Some(deed);
    };
    let server = match address(&port.to_string(), &window().origin()) {
        Ok(server) => server,
        Err(message) => {
            world.trouble(message);
            return None;
        }
    };
    if let Some(work) = Area::of(world).searched() {
        open(work, server);
    } else {
        world.trouble("Open a project to see its page.");
    }
    None
}

fn open(work: Work, server: DevServer) {
    let world = work.area.world;
    if let Some(thing) = work.place.named(PAGE) {
        if work.page.server.get_untracked() == Some(server) {
            if world.at.get_untracked().thing != Some(thing.key) {
                world.trail.interrupt(world, Why::Opened(thing.key));
            }
            world.approach(thing);
            return;
        }
        world.close(thing);
    }
    world.draw_place(work.place);
    work.go_in();
    work.page.watch(Some(server));
}

#[component]
pub(super) fn Way(work: Work) -> impl IntoView {
    let enter = move |event: web_sys::MouseEvent| {
        if event.is_trusted()
            && event.detail() < 2
            && let Some(code) = work.thing()
        {
            work.page.entering.set(true);
            work.go_in();
            focus::to_field(work.area.world, code, "address".into());
        }
    };
    let available = move || !work.page.entering.get() && work.page.server.get().is_none();
    view! {
        <Show when=available>
            <button class="link" on:mousedown=stay on:click=enter>"Show a page"</button>
        </Show>
    }
}

#[component]
pub(super) fn Address(work: Work) -> impl IntoView {
    let page = work.page;
    let world = work.area.world;
    // The check stays with the code, even when the page first appears or its server stops.
    Effect::new(move |_| {
        let Some(new) = page.preview() else { return };
        if work.place.named(PAGE).is_some() {
            return;
        }
        let thing = world.beside(work.place, new);
        if world.is_in(work.place)
            && !world.asking.is_open()
            && let Some(code) = work.thing()
            && world.at.get_untracked().thing == Some(code.key)
        {
            world.trail.interrupt(world, Why::Opened(thing.key));
            world.travel(world.view.goal().making_room(
                world.rect(thing),
                Some(world.rect(code)),
                world.view.screen(),
                GAP,
                READABLE,
            ));
        }
    });
    let waiting = move || {
        work.place.things.track();
        work.place.named(PAGE).is_none()
    };
    view! {
        <Show when=move || page.entering.get()>
            <Entry work />
        </Show>
        <For each=move || page.server.get() key=|server| server.url() let:server>
            <ServerCheck server state=page.state />
            <Show when=waiting>
                <div class="line w-work-address" style="flex:none;flex-wrap:wrap;padding:var(--space-2) var(--space-4)">
                    <span class="notice" role="status">
                        {server.url()} " " {move || status(page.state.get())}
                    </span>
                    <Outside server />
                    <button class="link" on:click=move |_| {
                        page.watch(None);
                        work.go_in();
                    }>"Cancel"</button>
                </div>
            </Show>
        </For>
    }
}

#[component]
fn Entry(work: Work) -> impl IntoView {
    let field = NodeRef::<html::Input>::new();
    let problem = RwSignal::new(None);
    let submit = move || {
        let Some(field) = field.get_untracked() else {
            return;
        };
        match address(&field.value(), &window().origin()) {
            Ok(server) => open(work, server),
            Err(message) => problem.set(Some(message)),
        }
    };
    let cancel = move || {
        work.page.entering.set(false);
        work.go_in();
    };
    view! {
        <div class="w-work-address" style="flex:none;padding:var(--space-2) var(--space-4)"
            on:keydown=move |event| {
                if event.key() == "Escape" && !event.is_composing() {
                    event.prevent_default();
                    cancel();
                }
            }>
            <div class="line">
                <input class="field" node_ref=field data-field="address"
                    aria-label="Local address or port" autocomplete="off" spellcheck="false"
                    autocapitalize="none" placeholder="localhost:4173"
                    on:input=move |_| problem.set(None)
                    on:keydown=move |event| {
                        if event.key() == "Enter" && !event.is_composing() {
                            event.prevent_default();
                            if event.is_trusted() && !event.repeat() {
                                submit();
                            }
                        }
                    } />
                <button class="secondary" on:click=move |event| {
                    if event.is_trusted() {
                        submit();
                    }
                }>"Open page"</button>
                <button class="link" on:click=move |_| cancel()>"Cancel"</button>
            </div>
            <p class="notice" role="status" style="margin-top:var(--space-1)">
                {move || problem.get().unwrap_or("Enter a port or local address. The page will appear when the server starts.")}
            </p>
        </div>
    }
}

pub fn draw(page: Page, thing: Thing) -> AnyView {
    view! {
        <section class="w-work-page" aria-label="Local page"
            style="display:flex;flex-direction:column;height:100%;gap:var(--space-2);padding:var(--space-2) var(--space-3) var(--space-3)">
            <For each=move || page.server.get() key=|server| server.url() let:server>
                <Preview server page thing />
            </For>
        </section>
    }.into_any()
}

fn status(state: WebState) -> &'static str {
    match state {
        WebState::Retrying => "The server isn't answering. The page will appear when it starts.",
        WebState::External => {
            "This browser can't isolate the preview. Open the page outside instead."
        }
        WebState::Unavailable => "This browser couldn't check the server. Try opening it again.",
        _ => "Checking the local server...",
    }
}

#[component]
fn Outside(server: DevServer) -> impl IntoView {
    view! {
        <a class="link" data-first data-field="outside" href=server.url() target="_blank" rel="noopener noreferrer"
            on:click=move |event| if !event.is_trusted() { event.prevent_default(); }
            on:keydown=move |event| if event.key() == "Enter" && event.repeat() { event.prevent_default(); }>
            "Open outside"
        </a>
    }
}

#[component]
fn Preview(server: DevServer, page: Page, thing: Thing) -> impl IntoView {
    let world = World::expect();
    let state = page.state;
    let frame = NodeRef::<html::Iframe>::new();
    let reload = move |_| {
        if let Some(frame) = frame.get_untracked() {
            frame.set_src(&server.url());
        }
    };
    view! {
        <div class="line" style="flex-wrap:wrap">
            <button class="link" on:click=reload disabled=move || state.get() != WebState::Answered>
                "Reload"
            </button>
            <Outside server />
            <button class="link tail" on:click=move |_| {
                page.watch(None);
                world.close(thing);
            }>"Close preview"</button>
            <button class="link" hidden=move || state.get() != WebState::Answered
                on:click=move |_| focus::to_thing(world, thing)>
                "Back to AkashOS"
            </button>
        </div>
        <Show when=move || state.get() == WebState::Answered fallback=move || view! {
            <p class="notice" role="status">{move || status(state.get())}</p>
        }>
            <iframe title="Local development server" node_ref=frame sandbox="allow-scripts"
                prop:credentialless=true referrerpolicy="no-referrer"
                style="border:0;flex:1;min-height:0;width:100%;border-radius:var(--inner)"
                src=server.url()></iframe>
            <small>"From the first control on the page, " <kbd>"Shift Tab"</kbd> " returns to the bar above."</small>
            <small>"If this page needs storage or blocks previews, open it outside."</small>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_needs_an_answer_again_after_closing() {
        let owner = Owner::new();
        owner.set();
        let page = Page::new();
        let server = address("4173", "http://127.0.0.1:7777").unwrap();
        let preview = || untrack(|| page.preview());
        page.watch(Some(server));
        page.state.set(WebState::Retrying);
        assert!(preview().is_none());
        page.state.set(WebState::Answered);
        assert_eq!(preview().unwrap().line, server.url());
        page.watch(None);
        assert!(preview().is_none());
        page.watch(Some(server));
        assert!(preview().is_none());
        page.state.set(WebState::Answered);
        assert_eq!(preview().unwrap().line, server.url());
    }

    #[test]
    fn a_reply_only_counts_for_the_server_still_open() {
        let owner = Owner::new();
        owner.set();
        let page = Page::new();
        let server = |port| address(port, "http://127.0.0.1:7777").unwrap();
        page.watch(Some(server("4173")));
        page.state.set(WebState::Answered);
        page.watch(Some(server("4173")));
        assert_eq!(page.state.get_untracked(), WebState::Answered);
        page.watch(Some(server("4174")));
        assert_eq!(page.state.get_untracked(), WebState::Loading);
        page.watch(None);
        assert_eq!(page.state.get_untracked(), WebState::Waiting);
        assert!(page.server.get_untracked().is_none());
    }

    #[test]
    fn a_number_alone_is_not_a_request_to_open_a_port() {
        assert!(offer(&Words::new("4173")).is_none());
        assert!(offer(&Words::new("page 65536")).is_none());
        assert_eq!(
            offer(&Words::new("Open page 4173")).unwrap().deed,
            Deed::OpenServer { port: 4173 },
        );
    }

    #[test]
    fn only_explicit_loopback_roots_on_another_port() {
        let parse = |text| address(text, "http://localhost:7777");
        assert_eq!(parse("4173").unwrap().url(), "http://127.0.0.1:4173/");
        assert_eq!(
            parse("localhost:4173").unwrap().url(),
            "http://localhost:4173/"
        );
        assert_eq!(parse("http://127.0.0.1:7777/"), Err(OWN_PORT));
        for invalid in [
            "",
            "0",
            "65536",
            "localhost:80/private",
            "127.1:80",
            "https://localhost:80",
            "localhost:80?x",
            "example.test:4173",
        ] {
            assert_eq!(parse(invalid), Err(ADDRESS), "{invalid}");
        }
    }
}
