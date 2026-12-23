//! Pictures: all of them at once, each in its own proportions. A press makes one large below,
//! and the others stay above it, small. The arrow keys go from one to the next, and `Esc`
//! goes back to all of them.

use leptos::{ev, html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

use super::{
    Head, Heading,
    large::{Large, framed},
    sheet::{GAP, beyond, lines},
};
use crate::world::{
    answers::{Drill, Way},
    keys::{self, Keys},
};

/// A picture and what is known about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub id: String,
    pub source: String,
    pub name: String,
    /// What somebody wrote about it.
    pub says: Option<String>,
    pub facts: Vec<String>,
    /// Its width in heights.
    pub ratio: f64,
    /// Its strongest colour, which holds its place until it is there.
    pub colour: Option<String>,
    /// What goes with it.
    pub way: Option<Way>,
}

impl Shot {
    /// For the line that is read, and for whoever doesn't see it.
    pub fn described(&self) -> String {
        let end = if self.name.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        let says = self.says.as_deref().map(|says| format!("{end} {says}"));
        format!("{}{}", self.name, says.unwrap_or_default())
    }
}

/// Pictures that belong together.
#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub name: String,
    /// When and where, a line each.
    pub about: Vec<String>,
    /// To these pictures alone.
    pub way: Option<Way>,
    pub shots: Vec<Shot>,
}

/// How much room there is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub wide: f64,
    /// As high as all of them together should get, and one row.
    pub high: f64,
    pub most: f64,
    /// As high as a single picture gets.
    pub large: f64,
    /// Whether they are the whole answer. Then the name of each stands below it, and the words
    /// of a large one beside it.
    pub alone: bool,
}

/// A name below a picture, with what is between them.
const NAME: f64 = 27.0;
/// An album takes a second row before its pictures get much lower than this.
const LEAST: f64 = 84.0;
/// What the name of an album takes of its row, and each line below it.
const NAMED: f64 = 28.0;
const LINE: f64 = 19.0;

/// One album stands in rows, and of several each has a line with its name before it.
#[component]
pub fn Pictures(
    head: Head,
    albums: Vec<Album>,
    room: Room,
    /// Back to all of them: "All three".
    all: String,
) -> impl IntoView {
    let root = NodeRef::<html::Section>::new();
    let named = albums.len() > 1;
    let worded = room.alone && !named;
    let ratios =
        |album: &Album| -> Vec<f64> { album.shots.iter().map(|shot| shot.ratio).collect() };
    let below = GAP + if worded { NAME } else { 0.0 };
    let high = if named { 4.0 * LEAST } else { room.high };
    let rows = albums
        .iter()
        .map(|album| lines(&ratios(album), room.wide, high, below));
    let rows: Vec<_> = rows.collect();
    let count = rows.iter().flatten().count();
    let most = if named {
        // Albums are equally high, so that they can be compared.
        let fitting = (room.high / count as f64 - GAP).max(LEAST).min(room.most);
        let widest = rows.iter().flatten().map(|line| line.tall(room.wide));
        widest.fold(fitting, f64::min)
    } else {
        room.most
    };

    let shots: Vec<Shot> = albums.iter().flat_map(|one| one.shots.clone()).collect();
    let last = shots.len().saturating_sub(1);
    // Where the words stand below, every one gets as high as the widest can, so they stay.
    let widest = shots.iter().map(|shot| room.wide / shot.ratio);
    let tall = if room.alone {
        room.large
    } else {
        widest.fold(room.large, f64::min).max(room.large * 0.6)
    };
    let share = shots.iter().map(|shot| shot.ratio).sum::<f64>();

    let (at, open) = (RwSignal::new(0_usize), RwSignal::new(None::<usize>));
    let shown = Memo::new(move |last: Option<&usize>| open.get().or(last.copied()).unwrap_or(0));
    // What the pointer is on goes before what the keys are on.
    let (over, held) = (RwSignal::new(None::<usize>), RwSignal::new(None));
    let read = Signal::derive(move || over.get().or(held.get()).filter(|_| open.get().is_none()));
    let shots = StoredValue::new(shots);
    let says = Signal::derive(move || {
        let at = read.get()?;
        Some(shots.with_value(|shots| shots[at].described()))
    });

    let show = move |to: usize, is_open: bool| {
        at.set(to);
        open.set(is_open.then_some(to));
        focus(root, to);
    };
    let keys = move |event: ev::KeyboardEvent| {
        if event.ctrl_key() || event.alt_key() || event.meta_key() {
            return;
        }
        let (now, is_open) = (at.get_untracked(), open.get_untracked().is_some());
        let key = event.key();
        let to = match key.as_str() {
            "Escape" if is_open => {
                event.prevent_default();
                return show(now, false);
            }
            "ArrowUp" | "ArrowDown" if !is_open => beyond(&places(root), now, key == "ArrowDown"),
            "ArrowLeft" | "ArrowUp" => now.checked_sub(1),
            "ArrowRight" | "ArrowDown" => Some(now + 1),
            "Home" => Some(0),
            "End" => Some(last),
            _ => return,
        };
        if let Some(to) = to.filter(|to| *to <= last) {
            event.prevent_default();
            show(to, is_open);
        }
    };

    let button = move |place: usize| {
        let shot = shots.with_value(|shots| shots[place].clone());
        let is_open = move || open.get() == Some(place);
        let words = worded.then(|| {
            let name = shot.name.clone();
            let says = shot.says.clone().filter(|_| count == 1);
            view! {
                <span class="words" aria-hidden="true">
                    <b>{name}</b>
                    {says.map(|says| view! { <q>{says}</q> })}
                </span>
            }
        });
        view! {
            <button
                type="button"
                class="shot"
                style=("--ratio", format!("{:.4}", shot.ratio))
                aria-expanded=move || is_open().to_string()
                tabindex=move || if at.get() == place { "0" } else { "-1" }
                data-testid="item"
                data-item-id=shot.id.clone()
                on:click=move |_| show(place, !is_open())
                on:focus=move |_| {
                    at.set(place);
                    held.set(Some(place));
                }
                on:blur=move |_| held.set(None)
                on:pointerenter=move |_| over.set(Some(place))
                on:pointerleave=move |_| over.set(None)
            >
                {framed(&shot, false)}
                {words}
            </button>
        }
    };
    let mut from = 0;
    let albums = albums.into_iter().zip(rows).map(|(album, rows)| {
        let begins = from;
        let rows = rows.into_iter().map(|line| {
            let shots = (from..from + line.count).map(button).collect_view();
            from += line.count;
            let wide = format!("{:.0}px", line.wide(most));
            view! { <div class="shots" style:max-width=wide>{shots}</div> }
        });
        let rows = rows.collect_view();
        let mine = begins..from;
        let name = album.name.clone();
        let words = named.then(|| {
            let about = album.about;
            let said = move || {
                let read = read.get().filter(|at| mine.contains(at));
                let said = read.and_then(|_| says.get()).map(|said| vec![said]);
                let said = said.unwrap_or_else(|| about.clone()).into_iter();
                said.map(|line| view! { <span>{line}</span> })
                    .collect_view()
            };
            let name = match album.way {
                Some(way) => view! { <Drill way>{album.name}</Drill> }.into_any(),
                None => album.name.into_any(),
            };
            view! {
                <div class="named">
                    <h3 class="says">{name}</h3>
                    <p>{said}</p>
                </div>
            }
        });
        view! {
            <div class="album" role="group" aria-label=name>
                {words}
                <div class="rows">{rows}</div>
            </div>
        }
    });
    let albums = albums.collect_view();
    // Words below a picture, or beside its album, already say what is read.
    let reads = (!worded && !named).then_some(says);
    view! {
        <section
            class="part pictures"
            class:reading=move || reads.is_some() && read.get().is_some()
            data-open=move || open.get().map(|_| "")
            style=("--lines", ((most - NAMED) / LINE).floor().to_string())
            style=("--share", format!("{share:.4}"))
            style=("--count", (last + 1).to_string())
            node_ref=root
            on:keydown=keys
        >
            <Heading head read=reads />
            <div class="strip">
                <div class="albums" data-named=named.then_some("")>
                    {albums}
                </div>
                <Show when=move || open.get().is_some()>
                    <button
                        type="button"
                        class="link"
                        aria-keyshortcuts=keys::spoken("Esc")
                        on:click=move |_| show(at.get_untracked(), false)
                    >
                        {all.clone()}
                        " "
                        <Keys of="Esc" />
                    </button>
                </Show>
            </div>
            <Show when=move || open.get().is_some()>
                <Large shots=shots.get_value() at=shown tall beside=room.alone />
            </Show>
        </section>
    }
}

fn buttons(root: NodeRef<html::Section>) -> Vec<HtmlElement> {
    let found = root.get_untracked();
    let found = found.and_then(|root| root.query_selector_all(".shot").ok());
    let all = found
        .iter()
        .flat_map(|all| (0..all.length()).map(|at| all.item(at)));
    all.filter_map(|one| one?.dyn_into().ok()).collect()
}

/// The middle and the upper edge of each picture, as they are laid out now.
fn places(root: NodeRef<html::Section>) -> Vec<(f64, f64)> {
    let edges = buttons(root)
        .into_iter()
        .map(|one| one.get_bounding_client_rect());
    edges
        .map(|edge| (edge.x() + edge.width() / 2.0, edge.y()))
        .collect()
}

/// The keys stay with the picture somebody is at.
fn focus(root: NodeRef<html::Section>, at: usize) {
    if let Some(one) = buttons(root).into_iter().nth(at) {
        let _ = one.focus();
    }
}
