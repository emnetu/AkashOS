//! The asking field. It is always there, and every letter typed outside a text goes into it.
//!
//! Above it stands what can be done and fits the words. `Enter` takes the chosen line,
//! which is the first unless someone went to another. Below that stands what an area found,
//! which can be a lot more. The words can also be asked: a whole sentence before anything
//! that was found, one or two words after it.

pub mod found;
pub mod words;

use akash_proto::{Deed, Offer};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusEvent, FocusOptions, KeyboardEvent, MouseEvent};

use super::{
    answers, areas, flag,
    focus::Why,
    icon::{Icon, Sign},
    state::{Key, Place, World},
};
use found::PAGE;
use words::Words;

/// Nobody reads more than this while writing.
const MOST: usize = 8;
/// The same above what was found.
const FEW: usize = 3;
const PROJECTS: usize = 4;
/// Fewer letters than this are in nearly every sentence.
const SAID_LEAST: usize = 3;

#[derive(Clone, Copy)]
pub struct Asking {
    pub text: RwSignal<String>,
    open: RwSignal<bool>,
    field: NodeRef<html::Input>,
    chosen: RwSignal<usize>,
    /// The chosen line can't be undone and was taken once. It waits to be taken again.
    sure: RwSignal<bool>,
    /// The words that last found something worth opening.
    last: StoredValue<String>,
    /// `Enter` came before there was anything to take.
    soon: StoredValue<bool>,
}

impl Asking {
    pub fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            open: RwSignal::new(false),
            field: NodeRef::new(),
            chosen: RwSignal::new(0),
            sure: RwSignal::new(false),
            last: StoredValue::new(String::new()),
            soon: StoredValue::new(false),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.get_untracked()
    }

    /// The projects somebody is asking for right now, if the words fit any.
    pub fn names(&self, world: World) -> Option<Vec<Key>> {
        if !self.open.get() {
            return None;
        }
        let named = named(world, &Words::new(&self.text.get()));
        (!named.is_empty()).then(|| named.iter().map(|place| place.key).collect())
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

    /// The same with what was last found and opened, so that the next row is one key away.
    pub fn begin_again(&self, world: World) {
        if !self.is_open() && self.text.with_untracked(String::is_empty) {
            self.begin_with(world, &self.last.get_value());
            if let Some(field) = self.field.get_untracked() {
                field.select();
            }
        } else {
            self.begin(world);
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
        self.soon.set_value(false);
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

    /// Opens a row that an area found, from where the person was before they asked.
    fn take_found(&self, world: World, row: usize) {
        self.last.set_value(self.text.get_untracked());
        self.close();
        world.trail.back_to(world, Why::Asked);
        areas::open_found(world, row);
    }
}

/// What can be done and fits the words. Lines that begin with exactly what was typed come
/// first.
fn entries(world: World, most: usize) -> Vec<Offer> {
    let words = Words::new(&world.asking.text.get());
    let mut all = projects(world, &words);
    all.extend(areas::offers(world, &words));
    all.extend(own(world, &words));
    if !words.is_empty() {
        all.sort_by_key(|offer| !words.begin(&offer.label));
    }
    all.truncate(most);
    all
}

/// The projects with this name. If there is none, those that say something with these words.
fn named(world: World, words: &Words) -> Vec<Place> {
    let words = words.after(&["go to", "open", "show"]);
    if words.is_empty() {
        return Vec::new();
    }
    let says = |place: &Place| {
        place.standing.with(|standing| {
            let asks = standing.needs.iter().map(|need| &need.asks);
            asks.chain([&standing.line]).any(|said| words.fit(said))
        })
    };
    world.places.with(|places| {
        let projects = places.iter().filter(|place| !place.desk).copied();
        let (mut found, others): (Vec<_>, Vec<_>) =
            projects.partition(|place| words.fit(&place.called()));
        if found.is_empty() && words.text.len() >= SAID_LEAST {
            found = others.into_iter().filter(says).collect();
        }
        found
    })
}

fn projects(world: World, words: &Words) -> Vec<Offer> {
    let go = |place: Place| {
        let line = place.standing.with(|standing| standing.line.clone());
        Offer {
            label: place.called(),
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
    };
    let named = named(world, words);
    named.into_iter().take(PROJECTS).map(go).collect()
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
    let sentence = Memo::new(move |_| Words::new(&asking.text.get()).is_sentence());
    let found = Memo::new(move |_| {
        let open = asking.open.get();
        let found = open.then(|| areas::found(world)).flatten();
        // No file has to match a sentence, so nothing is said about it.
        found.filter(|found| !found.rows.is_empty() || !sentence.get())
    });
    let question = Memo::new(move |_| {
        let looks = found.with(|found| found.as_ref().is_some_and(|found| found.asks.is_some()));
        let asks = asking.open.get() && !looks;
        asks.then(|| answers::offer(world, &Words::new(&asking.text.get())))
            .flatten()
    });
    let entries = Memo::new(move |_| {
        if !asking.open.get() {
            return Vec::new();
        }
        let few = found.with(Option::is_some);
        let mut entries = entries(world, if few { FEW } else { MOST });
        entries.extend(question.get().filter(|_| sentence.get()));
        entries
    });
    let last = Memo::new(move |_| question.get().filter(|_| !sentence.get()));
    let rows = move || found.with(|found| found.as_ref().map_or(0, |found| found.rows.len()));
    let above = move || entries.with(Vec::len);
    let fits = move || above() + rows();
    let count = move || fits() + usize::from(last.with(Option::is_some));
    let chosen = Signal::derive(move || asking.chosen.get().min(count().saturating_sub(1)));
    // The rows in sight stay when someone goes on to the question.
    let row = Memo::<usize>::new(move |before: Option<&usize>| match chosen.get() {
        at if at < fits() => at.saturating_sub(above()),
        _ => before.copied().unwrap_or_default(),
    });
    let page = Memo::new(move |_| {
        found
            .with(|found| {
                let found = found.as_ref()?;
                let page = found.page(row.get());
                Some((above() + page.start, found.rows[page].to_vec()))
            })
            .unwrap_or_default()
    });
    let take = move |at: usize| {
        let entry = entries.with_untracked(|entries| entries.get(at).cloned());
        let last = last.get_untracked().filter(|_| at == untrack(fits));
        match entry.or(last) {
            Some(offer) => asking.take(world, offer),
            None => asking.take_found(world, at - untrack(above)),
        }
    };
    let turn = move |by: isize| {
        let last = untrack(count).saturating_sub(1);
        asking.choose(chosen.get_untracked().saturating_add_signed(by).min(last));
    };
    // Until it's known whether anything was found, `Enter` waits and no line is marked.
    let waits = Memo::new(move |_| {
        let looks = found.with(|found| found.as_ref().is_some_and(|found| found.looking));
        looks && fits() == 0
    });
    Effect::new(move |_| {
        if !waits.get() && asking.soon.get_value() {
            asking.soon.set_value(false);
            if untrack(count) > 0 {
                untrack(|| take(0));
            }
        }
    });
    let press = move |event: KeyboardEvent| {
        if event.is_composing() {
            return;
        }
        let (count, at) = untrack(|| (count(), chosen.get()));
        let command = event.ctrl_key() || event.meta_key();
        let long = found.with_untracked(Option::is_some);
        let asks = last.with_untracked(Option::is_some);
        match event.key().as_str() {
            "Enter" if waits.get_untracked() => asking.soon.set_value(true),
            // A key held down doesn't mean it twice.
            "Enter" if event.repeat() => {}
            _ if count == 0 => return,
            "Enter" => take(at),
            "ArrowDown" if long => turn(1),
            "ArrowUp" if long && !(asks && at == 0) => turn(-1),
            "PageDown" if long => turn(PAGE as isize),
            "PageUp" if long => turn(-(PAGE as isize)),
            "End" if long && command => turn(isize::MAX),
            "Home" if long && command => turn(isize::MIN),
            "ArrowDown" => asking.choose((at + 1) % count),
            "ArrowUp" => asking.choose((at + count - 1) % count),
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
    let asks = move || found.with(|found| found.as_ref()?.asks);
    let shows = move || count() > 0 || found.with(Option::is_some);
    // In a text a stroke is one, so there it takes two keys.
    let key = move || match world.at.get().thing {
        Some(_) => "Ctrl K",
        None => "/",
    };
    view! {
        <div class="w-ask" data-open=move || asking.open.get() on:focusout=left>
            <div class="w-ask-more" hidden=move || !asking.open.get() || !shows()>
                <found::Line found chosen=row.into() turn=turn />
                <div
                    class="w-entries"
                    id="w-entries"
                    role="listbox"
                    aria-label=move || match found.with(Option::is_some) {
                        true => "Files, lines and actions",
                        false => "What you can do",
                    }
                >
                    {move || {
                        entries
                            .get()
                            .into_iter()
                            .enumerate()
                            .map(|(at, offer)| {
                                let chosen = Signal::derive(move || chosen.get() == at);
                                view! { <Entry at offer chosen /> }
                            })
                            .collect_view()
                    }}
                    {move || {
                        let (first, rows) = page.get();
                        rows.into_iter()
                            .zip(first..)
                            .map(|(row, at)| {
                                let chosen = Signal::derive(move || chosen.get() == at);
                                view! { <Match at row chosen count=Signal::derive(count) take=take /> }
                            })
                            .collect_view()
                    }}
                    {move || {
                        let at = fits();
                        let chosen = Signal::derive(move || chosen.get() == at && !waits.get());
                        last.get().map(|offer| view! { <Entry at offer chosen /> })
                    }}
                </div>
            </div>
            <label class="w-ask-line" on:pointerdown=move |_| asking.open(world)>
                <input
                    node_ref=asking.field
                    type="text"
                    data-testid="ask"
                    role="combobox"
                    aria-label=move || asks().unwrap_or("Ask AkashOS")
                    aria-autocomplete="list"
                    aria-controls="w-entries"
                    aria-expanded=move || (count() > 0).to_string()
                    aria-activedescendant=move || {
                        (count() > 0 && !waits.get()).then(|| format!("w-entry-{}", chosen.get()))
                    }
                    placeholder=move || {
                        if asking.open.get() { "A project, or what to do" } else { "Type to ask" }
                    }
                    autocomplete="off"
                    spellcheck="false"
                    maxlength=akash_cards::MAX_REQUEST
                    prop:value=move || asking.text.get()
                    on:focus=move |_| asking.open(world)
                    on:input=move |event| asking.write(event_target_value(&event))
                    on:keydown=press
                />
                <kbd>{key}</kbd>
                <Sign icon=Icon::Return />
            </label>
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

/// One row of what an area found.
#[component]
fn Match(
    at: usize,
    row: found::Row,
    chosen: Signal<bool>,
    count: Signal<usize>,
    #[prop(into)] take: Callback<usize>,
) -> impl IntoView {
    let asking = World::expect().asking;
    view! {
        <div
            class="w-entry"
            id=format!("w-entry-{at}")
            role="option"
            data-testid="entry"
            aria-selected=move || chosen.get().to_string()
            aria-posinset=at + 1
            aria-setsize=move || count.get()
            on:mousedown=move |event| event.prevent_default()
            on:pointermove=move |_| {
                if !chosen.get_untracked() {
                    asking.choose(at);
                }
            }
            on:click=move |event| {
                if event.detail() < 2 {
                    take.run(at);
                }
            }
        >
            <strong class="w-entry-file">
                <span>{row.folder}</span>
                {row.title}
            </strong>
            <span>
                {row
                    .about
                    .into_iter()
                    .map(|(text, marked)| match marked {
                        true => view! { <mark>{text}</mark> }.into_any(),
                        false => text.into_any(),
                    })
                    .collect_view()}
            </span>
        </div>
    }
}
