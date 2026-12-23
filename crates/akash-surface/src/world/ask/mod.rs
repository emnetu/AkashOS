//! The asking field. It is always there, and every letter typed outside a text goes into it.
//!
//! Above it stands what can be done and fits the words. `Enter` takes the chosen line,
//! which is the first unless someone went to another.

pub mod words;

use akash_proto::{Deed, Offer};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusEvent, FocusOptions, KeyboardEvent, MouseEvent};

use super::{answers, areas, flag, focus::Why, state::World};
use words::Words;

/// Nobody reads more than this while writing.
const MOST: usize = 8;
const PROJECTS: usize = 4;

#[derive(Clone, Copy)]
pub struct Asking {
    pub text: RwSignal<String>,
    open: RwSignal<bool>,
    field: NodeRef<html::Input>,
    chosen: RwSignal<usize>,
    /// The chosen line can't be undone and was taken once. It waits to be taken again.
    sure: RwSignal<bool>,
}

impl Asking {
    pub fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            open: RwSignal::new(false),
            field: NodeRef::new(),
            chosen: RwSignal::new(0),
            sure: RwSignal::new(false),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.get_untracked()
    }

    /// The caret is in the field when this returns, so the letter that led here goes into
    /// it.
    pub fn open(&self, world: World) {
        if !self.is_open() {
            world.trail.interrupt(world, Why::Asked);
            self.choose(0);
            self.open.set(true);
        }
        world.trail.taken();
        if let Some(field) = self.field.get_untracked() {
            let options = FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = field.focus_with_options(&options);
        }
    }

    /// The same from a key. Words that were left there are marked, so that writing takes
    /// their place.
    pub fn begin(&self, world: World) {
        let goes_on = self.is_open();
        self.open(world);
        if let Some(field) = self.field.get_untracked().filter(|_| !goes_on) {
            field.select();
        }
    }

    /// The same with the beginning of a sentence, like "find ".
    pub fn begin_with(&self, world: World, text: &str) {
        self.open(world);
        self.write(text.to_owned());
        if let Some(field) = self.field.get_untracked() {
            field.set_value(text);
        }
    }

    pub fn close(&self) {
        self.text.set(String::new());
        self.open.set(false);
    }

    /// Someone went on with something else. The words wait until they come back.
    fn leave(&self, world: World) {
        if self.is_open() {
            self.open.set(false);
            world.trail.forget(Why::Asked);
        }
    }

    fn write(&self, text: String) {
        self.choose(0);
        self.text.set(text);
    }

    fn choose(&self, at: usize) {
        self.sure.set(false);
        if self.chosen.get_untracked() != at {
            self.chosen.set(at);
        }
    }

    /// Does what a line says, from where the person was before they asked.
    fn take(&self, world: World, offer: Offer) {
        if !offer.way_back && !self.sure.get_untracked() {
            self.sure.set(true);
            return;
        }
        self.close();
        world.trail.back_to(world, Why::Asked);
        world.run(offer.deed);
    }
}

/// What can be done and fits the words. Lines that begin with exactly what was typed come
/// first.
fn entries(world: World) -> Vec<Offer> {
    let words = Words::new(&world.asking.text.get());
    let mut all = projects(world, &words);
    all.extend(areas::offers(world, &words));
    all.extend(own(world, &words));
    if !words.is_empty() {
        all.sort_by_key(|offer| !words.begin(&offer.label));
    }
    all.truncate(MOST - 1);
    if let Some(question) = answers::offer(world, &words) {
        // Whoever typed the beginning of a line means that line. Everything else is a
        // question.
        let meant = all
            .iter()
            .take_while(|offer| words.begin(&offer.label))
            .count();
        let asks = world
            .asking
            .text
            .with(|text| text.trim_end().ends_with('?'));
        all.insert(if asks { 0 } else { meant }, question);
    }
    all
}

fn projects(world: World, words: &Words) -> Vec<Offer> {
    let words = words.after(&["go to", "open", "show"]);
    if words.is_empty() {
        return Vec::new();
    }
    world.places.with(|places| {
        places
            .iter()
            .filter(|place| !place.desk && place.name.with(|name| words.fit(name)))
            .take(PROJECTS)
            .map(|place| {
                let line = place.standing.with(|standing| standing.line.clone());
                Offer {
                    label: place.name.get(),
                    effect: if line.is_empty() {
                        "Go there".into()
                    } else {
                        line
                    },
                    way_back: true,
                    deed: Deed::Go {
                        place: place.id.get_value(),
                    },
                }
            })
            .collect()
    })
}

/// What the world itself can do.
fn own(world: World, words: &Words) -> Vec<Offer> {
    let waiting = flag::needs(world).len();
    let all = [
        (
            waiting > 0,
            "Go through what needs you",
            "One after the other, and back",
            Deed::ShowNeeds,
        ),
        (
            world.inside.get(),
            "Look at everything",
            "All projects from far away",
            Deed::ShowWorld,
        ),
        (true, "Help with keys", "What every key does", Deed::Help),
    ];
    all.into_iter()
        .filter(|(possible, label, ..)| *possible && words.fit(label))
        .map(|(_, label, effect, deed)| Offer {
            label: label.into(),
            effect: effect.into(),
            way_back: true,
            deed,
        })
        .collect()
}

#[component]
pub fn Field() -> impl IntoView {
    let world = World::expect();
    let asking = world.asking;
    let entries = Memo::new(move |_| {
        if asking.open.get() {
            entries(world)
        } else {
            Vec::new()
        }
    });
    let count = move || entries.with(Vec::len);
    let chosen = move || asking.chosen.get().min(count().saturating_sub(1));
    let press = move |event: KeyboardEvent| {
        let (count, at) = untrack(|| (count(), chosen()));
        if event.is_composing() || count == 0 {
            return;
        }
        match event.key().as_str() {
            "ArrowDown" => asking.choose((at + 1) % count),
            "ArrowUp" => asking.choose((at + count - 1) % count),
            // A key held down doesn't mean it twice.
            "Enter" if event.repeat() => {}
            "Enter" => {
                if let Some(offer) = entries.with_untracked(|entries| entries.get(at).cloned()) {
                    asking.take(world, offer);
                }
            }
            _ => return,
        }
        event.prevent_default();
    };
    let left = move |event: FocusEvent| {
        let next = event
            .related_target()
            .and_then(|next| next.dyn_into::<Element>().ok());
        if next.is_some_and(|next| next.closest(".w-ask").ok().flatten().is_none()) {
            asking.leave(world);
        }
    };
    view! {
        <div class="w-ask" data-open=move || asking.open.get() on:focusout=left>
            <div class="w-entries" id="w-entries" role="listbox" aria-label="What you can do">
                {move || {
                    entries
                        .get()
                        .into_iter()
                        .enumerate()
                        .map(|(at, offer)| {
                            view! { <Entry at offer chosen=Signal::derive(move || chosen() == at) /> }
                        })
                        .collect_view()
                }}
            </div>
            <div class="w-ask-line">
                <input
                    node_ref=asking.field
                    type="text"
                    data-testid="ask"
                    role="combobox"
                    aria-label="Ask AkashOS"
                    aria-autocomplete="list"
                    aria-controls="w-entries"
                    aria-expanded=move || (count() > 0).to_string()
                    aria-activedescendant=move || (count() > 0).then(|| format!("w-entry-{}", chosen()))
                    placeholder="Ask, or say what to do"
                    autocomplete="off"
                    spellcheck="false"
                    maxlength=akash_cards::MAX_REQUEST
                    prop:value=move || asking.text.get()
                    on:pointerdown=move |_| asking.open(world)
                    on:focus=move |_| asking.open(world)
                    on:input=move |event| asking.write(event_target_value(&event))
                    on:keydown=press
                />
                <kbd>"Ctrl K"</kbd>
            </div>
        </div>
    }
}

/// One line. It is chosen from the field, so it never has the focus itself.
#[component]
fn Entry(at: usize, offer: Offer, chosen: Signal<bool>) -> impl IntoView {
    let world = World::expect();
    let asking = world.asking;
    let last_chance = !offer.way_back;
    let sure = move || last_chance && chosen.get() && asking.sure.get();
    let effect = offer.effect.clone();
    let label = offer.label.clone();
    let take = move |event: MouseEvent| {
        if !chosen.get_untracked() {
            asking.choose(at);
        }
        // The second half of a double click doesn't mean it.
        if event.detail() < 2 {
            asking.take(world, offer.clone());
        }
    };
    view! {
        <div
            class="w-entry"
            id=format!("w-entry-{at}")
            role="option"
            data-testid="entry"
            aria-selected=move || chosen.get().to_string()
            data-sure=sure
            on:mousedown=move |event| event.prevent_default()
            // A list that appears under a resting hand isn't chosen by it.
            on:pointermove=move |_| {
                if !chosen.get_untracked() {
                    asking.choose(at);
                }
            }
            on:click=take
        >
            <strong>{label}</strong>
            <span>
                {move || {
                    if sure() {
                        "This can't be undone. Enter again to do it.".to_owned()
                    } else {
                        effect.clone()
                    }
                }}
            </span>
        </div>
    }
}
