//! Fifty made-up projects, for looking at the world while the service has none.
//!
//! Only `#next/fixture` shows them, and the window says that they are samples. Their
//! texts have real lengths, and their editors, letters and logs have real carets and
//! scroll positions, because coming back to those is what the frame promises.

use std::{collections::HashMap, sync::Arc};

use akash_proto::{PlaceId, Standing};
use akash_space::Size;
use gloo_net::http::Request;
use leptos::prelude::*;
use serde::Deserialize;
use web_sys::KeyboardEvent;

use super::{
    areas, keys,
    state::{self, New, NewPlace, Thing, World},
};

const SAMPLE: &str = "/lab/next.json";

#[derive(Deserialize)]
struct Sample {
    now_ms: i64,
    texts: HashMap<String, String>,
    /// The ones that a smaller sample has, the first of them first.
    few: Vec<PlaceId>,
    places: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    id: PlaceId,
    name: String,
    standing: Standing,
    things: Vec<Piece>,
}

#[derive(Deserialize)]
struct Piece {
    id: String,
    title: String,
    line: String,
    kind: Kind,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Code,
    Log,
    Note,
    Letter,
}

#[derive(Clone)]
pub struct Body {
    kind: Kind,
    text: Arc<str>,
}

/// `#next/fixture/5` shows five of them.
fn how_many() -> Option<usize> {
    let hash = window().location().hash().ok()?;
    hash.strip_prefix("#next/fixture/")?.parse().ok()
}

/// The moment the sample plays at, and its places.
pub async fn read() -> Result<(i64, Vec<NewPlace>), String> {
    let response = Request::get(SAMPLE)
        .send()
        .await
        .map_err(|error| format!("The sample couldn't be read: {error}"))?;
    let mut sample: Sample = response
        .json()
        .await
        .map_err(|error| format!("The sample couldn't be read: {error}"))?;
    if let Some(count) = how_many() {
        sample.few.truncate(count);
        let few = sample.few;
        sample.places.retain(|place| few.contains(&place.id));
    }
    let texts: HashMap<String, Arc<str>> = sample
        .texts
        .into_iter()
        .map(|(name, text)| (name, text.into()))
        .collect();
    let thing = |piece: Piece| New {
        body: areas::Body::Sample(Body {
            kind: piece.kind,
            text: texts.get(&piece.text).cloned().unwrap_or_default(),
        }),
        id: piece.id,
        title: piece.title,
        line: piece.line,
    };
    let places = sample
        .places
        .into_iter()
        .map(|place| NewPlace {
            id: place.id,
            name: place.name,
            hint: None,
            project: None,
            standing: place.standing,
            things: place.things.into_iter().map(thing).collect(),
        })
        .collect();
    Ok((sample.now_ms, places))
}

/// What stands in a project, from far away. A press leads there.
pub fn brief(world: World, place: state::Place, room: Signal<usize>) -> AnyView {
    let row = move |(id, title, line): (String, String, String)| {
        view! {
            <div class="line">
                <button class="link" on:click=move |_| world.go_to(place, &id)>{title}</button>
                <span>{line}</span>
            </div>
        }
    };
    let rows = move || {
        let contents = place.contents().into_iter();
        contents.take(room.get().max(2)).map(row).collect_view()
    };
    view! { <section class="w-brief"><h3>"Open here"</h3>{rows}</section> }.into_any()
}

impl Body {
    pub fn size(&self) -> Size {
        let (w, h) = match self.kind {
            Kind::Code => (700.0, 440.0),
            Kind::Log => (560.0, 330.0),
            Kind::Note => (420.0, 330.0),
            Kind::Letter => (460.0, 400.0),
        };
        Size { w, h }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        let text = self.text.to_string();
        let name = thing.title.get_untracked();
        match self.kind {
            Kind::Code => view! {
                <textarea
                    class="w-code"
                    data-field="text"
                    data-first
                    spellcheck="false"
                    wrap="off"
                    aria-label=name
                    prop:value=text
                ></textarea>
            }
            .into_any(),
            Kind::Note => view! {
                <textarea
                    class="w-page"
                    data-field="text"
                    data-first
                    aria-label=name
                    prop:value=text
                ></textarea>
            }
            .into_any(),
            Kind::Log => {
                // Long lines have the key of a terminal for the whole width.
                let widen = move |event: KeyboardEvent| {
                    if keys::pressed("Ctrl Shift `", &event) {
                        event.prevent_default();
                        world.wide(thing, !untrack(|| world.is_wide(thing)));
                    }
                };
                view! {
                    <pre
                        class="w-log"
                        data-field="log"
                        data-first
                        tabindex="0"
                        aria-label=name
                        on:keydown=widen
                    >
                        {text}
                    </pre>
                }
                .into_any()
            }
            Kind::Letter => view! {
                <div class="w-letter">
                    <div class="w-letter-text" data-field="letter" tabindex="0" aria-label=name>
                        {text
                            .split("\n\n")
                            .map(|paragraph| view! { <p>{paragraph.to_string()}</p> })
                            .collect_view()}
                    </div>
                    <textarea
                        data-field="reply"
                        data-first
                        rows="2"
                        placeholder="Write a reply"
                        aria-label="Reply"
                    ></textarea>
                </div>
            }
            .into_any(),
        }
    }
}
