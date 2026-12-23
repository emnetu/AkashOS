//! The page beside the code. Only opening an address starts looking for its server.

use akash_proto::{Deed, DevServer, Live, Offer, WebAddress};
use akash_space::Size;
use leptos::{html, prelude::*};

use super::{
    super::{
        areas::{self, Words},
        focus::{self, Why},
        state::{New, Place, Thing, World},
    },
    Body,
};
use crate::web::{ServerCheck, WebState};

pub const SIZE: Size = Size { w: 556.0, h: 360.0 };
const ADDRESS: &str = "Enter a port or an address like localhost:4173 or 127.0.0.1:4173.";
const OWN_PORT: &str = "AkashOS can't preview its own port. Choose another port.";

#[derive(Clone, Copy)]
pub struct Page {
    server: RwSignal<Option<DevServer>>,
}

pub fn thing(_world: World, _place: Place) -> New {
    New {
        id: "page".into(),
        title: "Page".into(),
        line: "Your local server".into(),
        body: areas::Body::Work(Body::Page(Page {
            server: RwSignal::new(None),
        })),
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
    let words = words.after(&["open page", "open server", "page", "server"]);
    let port = words.text.parse::<u16>().ok().filter(|port| *port != 0)?;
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
    let page = world.here().and_then(|place| {
        world.draw_place(place);
        place.things.with_untracked(|things| {
            things
                .iter()
                .find_map(|thing| match thing.body.get_value() {
                    areas::Body::Work(Body::Page(page)) => Some((*thing, page)),
                    _ => None,
                })
        })
    });
    if let Some((thing, page)) = page {
        world.trail.interrupt(world, Why::Opened(thing.key));
        page.server.set(Some(server));
        world.approach(thing);
    } else {
        world.trouble("Open a project to see its page.");
    }
    None
}

pub fn draw(page: Page, thing: Thing) -> AnyView {
    let field = NodeRef::<html::Input>::new();
    let problem = RwSignal::new(None);
    let open = move || {
        let Some(field) = field.get_untracked() else {
            return;
        };
        match address(&field.value(), &window().origin()) {
            Ok(server) => {
                problem.set(None);
                page.server.set(Some(server));
            }
            Err(message) => problem.set(Some(message)),
        }
    };
    let close = move |_| {
        page.server.set(None);
        thing.line.set("Your local server".into());
        focus::into(World::expect(), thing);
    };
    view! {
        <section class="w-work-page" aria-label="Local page"
            style="display:flex;flex-direction:column;height:100%;gap:var(--space-3)">
            <div hidden=move || page.server.get().is_some()>
                <div class="line">
                    <input class="field" node_ref=field data-first data-field="address"
                        aria-label="Local address or port" autocomplete="off" spellcheck="false"
                        autocapitalize="none" placeholder="localhost:4173"
                        on:input=move |_| problem.set(None)
                        on:keydown=move |event| {
                            if event.key() == "Enter" && !event.is_composing() {
                                event.prevent_default();
                                if event.is_trusted() && !event.repeat() {
                                    open();
                                }
                            }
                        } />
                    <button class="secondary" on:click=move |event| {
                        if event.is_trusted() {
                            open();
                        }
                    }>"Open page"</button>
                </div>
                <p class="notice" role="status" style="margin-top:var(--space-2)">
                    {move || problem.get().unwrap_or("Enter a port or local address. The page will appear when the server starts.")}
                </p>
            </div>
            {move || page.server.get().map(|server| view! {
                <Preview server thing />
                <button class="link" style="align-self:start" on:click=close>"Close preview"</button>
            })}
        </section>
    }.into_any()
}

#[component]
fn Preview(server: DevServer, thing: Thing) -> impl IntoView {
    let state = RwSignal::new(WebState::Loading);
    let frame = NodeRef::<html::Iframe>::new();
    let reload = move |_| {
        if let Some(frame) = frame.get_untracked() {
            frame.set_src(&server.url());
        }
    };
    let site = server.url();
    thing.line.set(site.clone());
    view! {
        <div class="line">
            <code>{site}</code>
            <button class="link tail" on:click=reload disabled=move || state.get() != WebState::Answered>
                "Reload"
            </button>
            <a class="link" href=server.url() target="_blank" rel="noopener noreferrer"
                on:click=move |event| if !event.is_trusted() { event.prevent_default(); }
                on:keydown=move |event| if event.key() == "Enter" && event.repeat() { event.prevent_default(); }>
                "Open in browser"
            </a>
        </div>
        <ServerCheck server state />
        <Show when=move || state.get() == WebState::Answered fallback=move || view! {
            <p class="notice" role="status">{move || match state.get() {
                WebState::Retrying => "No answer on this port. The page will return when the server starts.",
                WebState::External => "This browser can't isolate the preview. Open the page in your browser instead.",
                WebState::Unavailable => "This browser couldn't check the server. Close the preview and try again.",
                _ => "Checking the local server...",
            }}</p>
        }>
            <iframe title="Local development server" node_ref=frame sandbox="allow-scripts"
                prop:credentialless=true referrerpolicy="no-referrer"
                style="border:0;flex:1;min-height:0;width:100%;border-radius:var(--inner)"
                src=server.url()></iframe>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
