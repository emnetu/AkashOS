//! The asking field. It is always there, and every letter typed outside a text goes into it.
//!
//! Above it stands what can be done and fits the words. `Enter` takes the chosen line,
//! which is the first unless someone went to another. [`meant`] knows what comes first, and
//! what stands below the files that an area found, which can be a lot more.

pub mod found;
pub mod meant;
pub mod sent;
pub mod words;

use akash_proto::{Deed, ItemId, MemoryInput, Offer, WhyNot};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusEvent, FocusOptions, KeyboardEvent, MouseEvent};

use super::{
    answers, areas,
    deeds::Said,
    flag,
    focus::{self, Why},
    icon::{Icon, Sign},
    keys::{self, Keys},
    memory,
    state::{Key, Place, World},
};
use found::{Found, PAGE};
use meant::{Lines, Meant, Understood};
use sent::Sent;
use words::Words;

const PROJECTS: usize = 4;
/// Fewer letters than this are in nearly every sentence.
const SAID_LEAST: usize = 3;

#[derive(Clone, Copy)]
pub struct Asking {
    pub text: RwSignal<String>,
    source: StoredValue<MemoryInput>,
    edit: StoredValue<memory::Edit>,
    /// Available only while carrying out the choice, never to a retry or a follow-up.
    pub(super) submitted: StoredValue<Option<(String, MemoryInput)>>,
    pub meant: Meant,
    open: RwSignal<bool>,
    field: NodeRef<html::Input>,
    chosen: RwSignal<usize>,
    /// After inspecting a match, follow its path and line while results come back.
    pub inspected: RwSignal<Option<(String, Option<u32>)>>,
    /// The chosen line can't be undone and was taken once. It waits to be taken again.
    sure: RwSignal<bool>,
    /// The words that last found something worth opening.
    last: StoredValue<String>,
    /// `Enter` came before there was anything to take.
    soon: StoredValue<bool>,
    /// The question that was put back into the field, to be asked differently.
    given: RwSignal<String>,
    pub sent: Sent,
}

impl Asking {
    pub fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            source: StoredValue::new(MemoryInput::Typed),
            edit: StoredValue::new(memory::Edit::Unknown),
            submitted: StoredValue::new(None),
            meant: Meant::new(),
            open: RwSignal::new(false),
            field: NodeRef::new(),
            chosen: RwSignal::new(0),
            inspected: RwSignal::new(None),
            sure: RwSignal::new(false),
            last: StoredValue::new(String::new()),
            soon: StoredValue::new(false),
            given: RwSignal::new(String::new()),
            sent: Sent::new(),
        }
    }

    /// Whether somebody is asking: they write, or they wait at the field with what they wrote.
    /// Nothing else takes the caret then.
    pub fn is_open(&self) -> bool {
        let waits = || !self.text.with_untracked(String::is_empty) && self.has_caret();
        self.open.get_untracked() || waits()
    }

    fn has_caret(&self) -> bool {
        let field = self.field.get_untracked();
        field.is_some_and(|field| document().active_element().as_ref() == Some(field.as_ref()))
    }

    /// A question already sent (including a miss) belongs to its answer.
    pub(super) fn draft_field(&self) -> Option<web_sys::HtmlElement> {
        if self.open.get_untracked()
            && !self.soon.get_value()
            && self.has_caret()
            && self.text.get_untracked() != self.given.get_untracked()
        {
            self.field.get_untracked().map(Into::into)
        } else {
            None
        }
    }

    /// The same for whoever makes room while somebody asks.
    pub fn is_asked(&self) -> bool {
        self.open.get()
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
        self.sent.waits.set(false);
        if !self.open.get_untracked() {
            // The answer can have opened without getting the caret yet. Until it does,
            // the last field (and before layout, the view) still belongs to the file
            // or answer underneath. Esc goes into the new answer first.
            if self.has_caret()
                && let Some(key) = world.at.get_untracked().thing
                && world.trail.is(Why::Opened(key))
            {
                world.trail.left(world, None);
            } else {
                world.trail.interrupt(world, Why::Asked);
            }
            self.choose(0);
            self.sent.missed.set(None);
            self.open.set(true);
            let words = self.text.get_untracked();
            // The question of an answer makes room before the letter comes.
            self.put(&words);
            // What was sent is a question and no draft until somebody changes it.
            if self.sent.asked(&words) {
                self.given.set(words);
            }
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
        let was_open = self.open.get_untracked();
        self.open(world);
        if let Some(field) = self.field.get_untracked().filter(|_| !was_open) {
            field.select();
        }
    }

    /// The same with the question that stands there, or else with what was last found and
    /// opened, so that the next row is one key away.
    pub fn begin_again(&self, world: World) {
        self.send_on(world);
        if self.open.get_untracked() || !self.text.with_untracked(String::is_empty) {
            return self.begin(world);
        }
        if !self.change(world) {
            self.begin_with(world, &self.last.get_value());
        }
        if let Some(field) = self.field.get_untracked() {
            field.select();
        }
    }

    /// Goes on with the words that stand there. Whether that is the question of an answer.
    fn change(&self, world: World) -> bool {
        let Some(words) = untrack(|| self.question(world)) else {
            self.open(world);
            return false;
        };
        self.begin_with(world, &words);
        self.given.set(words);
        true
    }

    /// The same with the beginning of a sentence, like "find ".
    pub fn begin_with(&self, world: World, text: &str) {
        self.open(world);
        self.write(world, text.to_owned(), MemoryInput::Pasted);
        self.put(text);
    }

    fn put(&self, text: &str) {
        if let Some(field) = self.field.get_untracked() {
            field.set_value(text);
        }
    }

    /// What stands in the field.
    fn words(&self, world: World) -> String {
        match self.text.get() {
            text if text.is_empty() => self.question(world).unwrap_or_default(),
            text => text,
        }
    }

    pub fn close(&self) {
        self.soon.set_value(false);
        self.text.set(String::new());
        self.given.set(String::new());
        self.source.set_value(MemoryInput::Typed);
        self.edit.set_value(memory::Edit::Unknown);
        self.open.set(false);
        self.sent.waits.set(false);
        self.sent.missed.set(None);
        self.sent.line.set_value(None);
    }

    /// Back to where the person was before they asked, or into what has opened since.
    pub fn end(&self, world: World) {
        self.close();
        if !world.trail.back_to(world, Why::Asked)
            && let Some(key) = world.at.get_untracked().thing
            && let Some(thing) = world.thing(key)
        {
            focus::into(world, thing);
        }
    }

    /// Someone went on with something else. The words wait until they come back, unless they
    /// are a question that nobody has changed.
    fn leave(&self, world: World) {
        if self.open.get_untracked() {
            if self.text.get_untracked() == self.given.get_untracked() {
                self.close();
            } else {
                self.open.set(false);
            }
        }
        // Keep the step back to the file or answer under an interrupted draft.
        if !world.trail.paused() {
            world.trail.forget(Why::Asked);
        }
    }

    /// Somebody goes on although `Enter` still waits for what the service makes of the last
    /// letter. So what they asked goes out as this window alone understands it.
    fn send_on(&self, world: World) {
        if !self.soon.get_value() {
            return;
        }
        self.soon.set_value(false);
        let words = Words::new(&self.text.get_untracked());
        let found = untrack(|| areas::found(world));
        // More typing refines a pending project search. It must never send that search
        // to the ordinary question handler, even if no row has arrived.
        if found.as_ref().is_some_and(|found| found.asks.is_some()) {
            return;
        }
        let (first, rows) = untrack(|| {
            let rows = found.as_ref().is_some_and(|found| !found.rows.is_empty());
            let lines = lines(world, found.as_ref(), Understood::default());
            (lines.above.into_iter().next(), rows)
        });
        match first {
            Some(offer) => self.take(world, offer),
            None if rows => self.take_found(world, 0, false),
            None => {
                if let Some(question) = untrack(|| answers::offer(world, &words)) {
                    self.take(world, question);
                }
            }
        }
    }

    /// A key in the field after `Enter`, while nothing stands above it. A letter takes the
    /// place of the words, like one that comes from outside. `Enter` sends them once more
    /// where nothing answered, and any other key goes on with them.
    fn goes_on(&self, world: World, event: &KeyboardEvent) {
        match event.key().as_str() {
            "Enter" => {
                let again = !self.sent.waits.get_untracked() && !event.repeat();
                if let Some(line) = self.sent.line.get_value().filter(|_| again) {
                    self.take(world, line);
                }
            }
            "Backspace" | "Delete" | "Home" | "End" | "ArrowLeft" | "ArrowRight" | "ArrowUp"
            | "ArrowDown" => {
                self.change(world);
            }
            _ if writes(event) => self.begin(world),
            _ => {}
        }
    }

    fn write(&self, world: World, text: String, source: MemoryInput) {
        self.choose(0);
        self.sent.line.set_value(None);
        self.edit.set_value(memory::Edit::Unknown);
        self.source.set_value(if text.is_empty() {
            MemoryInput::Typed
        } else {
            source
        });
        self.text.set(text);
        self.open(world);
    }

    fn transfer(&self) {
        self.source.set_value(MemoryInput::Pasted);
        self.edit.set_value(memory::Edit::Transfer);
    }

    fn choose(&self, at: usize) {
        if self.inspected.with_untracked(Option::is_some) {
            self.inspected.set(None);
        }
        self.sure.set(false);
        self.soon.set_value(false);
        if self.chosen.get_untracked() != at {
            self.chosen.set(at);
        }
    }

    /// Does what a line says, from where the person was before they asked.
    fn take(&self, world: World, offer: Offer) {
        if is_miss(&offer) {
            if !untrack(|| self.meant.is_pending(world)) {
                world.run(offer.deed);
            }
            return;
        }
        if !offer.way_back && !self.sure.get_untracked() {
            self.sure.set(true);
            return;
        }
        if matches!(offer.deed, Deed::Remember { .. }) && untrack(|| self.meant.is_pending(world)) {
            return world.trouble("The words changed. Choose what to remember again.");
        }
        // A script can change the field after the last input without sending an event.
        let text = self.text.get_untracked();
        let sent = self
            .field
            .get_untracked()
            .filter(|field| field.value() == text)
            .map(|_| (text, self.source.get_value()));
        if matches!(offer.deed, Deed::Ask { .. } | Deed::AskProject { .. }) {
            // The caret stays as well until the answer takes it. What is typed meanwhile must
            // not end up in the text that somebody came from.
            self.sent.line.set_value(Some(offer.clone()));
            self.send();
        } else {
            self.end(world);
        }
        self.submitted.set_value(sent);
        world.run(offer.deed);
        self.submitted.set_value(None);
    }

    /// Retire any earlier submission. Keep the field editable, without a retry
    /// action, a trip to the service, or a change to the previous Undo.
    pub(super) fn no_match(&self, text: String) {
        self.send();
        self.given.set(self.text.get_untracked());
        self.sent.line.set_value(None);
        self.sent.waits.set(false);
        self.sent.missed.set(Some(Said {
            text,
            ..Said::default()
        }));
    }

    /// Opens everything that belongs to one of their things.
    fn take_related(&self, world: World, id: ItemId, title: &str) {
        self.end(world);
        answers::related(world, id, title);
    }

    /// Opens a row that an area found, from where the person was before they asked.
    fn take_found(&self, world: World, row: usize, search: bool) {
        self.last.set_value(self.text.get_untracked());
        self.end(world);
        areas::open_found(world, row, search.then(|| self.last.get_value()));
    }
}

/// Whether a key puts something into a text.
fn writes(event: &KeyboardEvent) -> bool {
    let key = event.key();
    // Both together are the key that some keyboards need for a letter.
    let command = event.ctrl_key() != event.alt_key() || event.meta_key();
    matches!(key.as_str(), "Dead" | "Process") || key.chars().count() == 1 && !command
}

fn is_miss(offer: &Offer) -> bool {
    matches!(
        offer.deed,
        Deed::NotPossible {
            why: WhyNot::NoMatch,
            ..
        }
    )
}

fn scoped(search: bool, offers: &[Offer]) -> Option<Lines> {
    if search {
        return Some(Lines::default());
    }
    // The scope is known. An unrelated local shortcut or ordinary Ask must
    // not replace the miss, even when a project has matching words in its status.
    let first = offers.first()?;
    is_miss(first).then(|| Lines {
        above: vec![first.clone()],
        below: vec![],
    })
}

/// Every line that fits the words, but for the files that an area found.
fn lines(world: World, found: Option<&Found>, understood: Understood) -> Lines {
    if let Some(lines) = scoped(found.is_some_and(|f| f.asks.is_some()), &understood.offers) {
        return lines;
    }
    let words = Words::new(&world.asking.text.get());
    let mut named = projects(world, &words);
    named.extend(areas::offers(world, &words));
    named.extend(own(world, &words));
    let question = answers::offer(world, &words);
    meant::ordered(&words, understood, named, question, found)
}

#[test]
fn a_scoped_miss_keeps_its_place_except_in_an_explicit_search() {
    let miss = Offer {
        label: "No pending agent question in Boats.".into(),
        effect: String::new(),
        way_back: true,
        deed: Deed::NotPossible {
            what: "No pending agent question in Boats.".into(),
            why: WhyNot::NoMatch,
        },
    };
    let other = Offer {
        deed: Deed::Help,
        ..miss.clone()
    };
    let both = [miss.clone(), other.clone()];
    assert_eq!(scoped(false, &both).unwrap().above, [miss]);
    assert_eq!(scoped(true, &both), Some(Lines::default()));
    assert!(scoped(false, &[other]).is_none());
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
    let found = Memo::new(move |_| {
        let open = asking.open.get();
        open.then(|| areas::found(world)).flatten()
    });
    asking.meant.follow(world, found);
    let asks = move || found.with(|found| found.as_ref()?.asks);
    let elsewhere = Signal::derive(move || {
        found.with(|found| {
            let search = found.as_ref()?.search.as_ref()?;
            (search.missed && asking.meant.has_hits(world)).then(|| search.query.clone())
        })
    });
    let lines = Memo::new(move |_| {
        if asking.open.get() {
            found.with(|found| {
                let understood = asking.meant.now(world, found.as_ref());
                lines(world, found.as_ref(), understood)
            })
        } else {
            Lines::default()
        }
    });
    let rows = move || found.with(|found| found.as_ref().map_or(0, |found| found.rows.len()));
    let above = move || lines.with(|lines| lines.above.len());
    let below = move || lines.with(|lines| lines.below.len());
    let fits = move || above() + rows();
    let count = move || fits() + below();
    let chosen = Signal::derive(move || {
        let marked = found.with(|found| found.as_ref()?.search.as_ref()?.marked);
        marked
            .unwrap_or_else(|| asking.chosen.get())
            .min(count().saturating_sub(1))
    });
    // The rows in sight stay when someone goes on to what is below them.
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
    let offer = move |at: usize| {
        let fits = untrack(fits);
        lines.with_untracked(|lines| match at.checked_sub(fits) {
            Some(at) => lines.below.get(at).cloned(),
            None => lines.above.get(at).cloned(),
        })
    };
    let take = move |at: usize| match offer(at) {
        Some(offer) => asking.take(world, offer),
        None => {
            let search = found
                .with_untracked(|found| found.as_ref().is_some_and(|found| found.search.is_some()));
            asking.take_found(world, at - untrack(above), search);
        }
    };
    let take_related = move |at: usize| match offer(at) {
        Some(Offer {
            deed: Deed::ShowItem { id },
            label,
            ..
        }) => asking.take_related(world, id, &label),
        _ => take(at),
    };
    let turn = move |by: isize| {
        let last = untrack(count).saturating_sub(1);
        asking.choose(chosen.get_untracked().saturating_add_signed(by).min(last));
    };
    // Until it's known whether anything was found, `Enter` waits and no line is marked.
    let waits = Memo::new(move |_| {
        let empty = fits() == 0;
        found.with(|found| {
            let Some(found) = found else { return false };
            let restoring = asking.inspected.with(Option::is_some)
                && found
                    .search
                    .as_ref()
                    .is_some_and(|search| search.marked.is_none());
            found.looking && (empty || restoring)
        })
    });
    // The lines are still about the words before the last letter, so `Enter` waits as well.
    let pending =
        Memo::new(move |_| asking.open.get() && asks().is_none() && asking.meant.is_pending(world));
    Effect::new(move |_| {
        if !waits.get() && !pending.get() && asking.soon.get_value() {
            asking.soon.set_value(false);
            if untrack(count) > 0 {
                untrack(|| take(chosen.get()));
            }
        }
    });
    let press = move |event: KeyboardEvent| {
        if event.is_composing() {
            return;
        }
        if writes(&event) {
            asking.send_on(world);
        }
        if !asking.open.get_untracked() {
            return asking.goes_on(world, &event);
        }
        let (count, at) = untrack(|| (count(), chosen.get()));
        let is = |name| keys::pressed(name, &event);
        let long = found.with_untracked(Option::is_some);
        let more = untrack(below) > 0;
        match event.key().as_str() {
            "Enter" if waits.get_untracked() || at == 0 && pending.get_untracked() => {
                asking.soon.set_value(true);
            }
            // A key held down doesn't mean it twice.
            "Enter" if event.repeat() => {}
            _ if count == 0 => return,
            "Enter" if event.shift_key() => take_related(at),
            "Enter" => take(at),
            _ if long && is("Ctrl Home") => turn(isize::MIN),
            _ if long && is("Ctrl End") => turn(isize::MAX),
            "ArrowDown" if long => turn(1),
            "ArrowUp" if long && !(more && at == 0) => turn(-1),
            "PageDown" if long => turn(PAGE as isize),
            "PageUp" if long => turn(-(PAGE as isize)),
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
        let Some(next) = next else {
            return;
        };
        let is_in = |part: &str| next.closest(part).ok().flatten().is_some();
        if !is_in(".w-ask") {
            asking.leave(world);
            // What can be pressed about it is still there to be pressed.
            if !is_in(".w-said") {
                asking.sent.missed.set(None);
            }
        }
    };
    let shows = move || count() > 0 || found.with(Option::is_some);
    let words = Memo::new(move |_| asking.words(world));
    view! {
        <div
            class="w-ask"
            data-open=move || asking.open.get()
            data-holds=move || !words.with(String::is_empty)
            on:focusout=left
        >
            <div class="w-ask-more" hidden=move || !asking.open.get() || !shows()>
                <found::Line found elsewhere chosen=row.into() turn=turn />
                <div
                    class="w-entries"
                    id="w-entries"
                    role="listbox"
                    aria-label=move || match found.with(Option::is_some) {
                        true => "Files, lines and actions",
                        false => "What you can do, and what you have",
                    }
                >
                    {move || {
                        let above = lines.with(|lines| lines.above.clone());
                        above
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
                                let chosen = Signal::derive(move || chosen.get() == at && !waits.get());
                                view! { <Match at row chosen count=Signal::derive(count) take=take /> }
                            })
                            .collect_view()
                    }}
                    {move || {
                        let below = lines.with(|lines| lines.below.clone());
                        below
                            .into_iter()
                            .zip(fits()..)
                            .map(|(offer, at)| {
                                let chosen = Signal::derive(move || {
                                    chosen.get() == at && !waits.get()
                                });
                                view! { <Entry at offer chosen /> }
                            })
                            .collect_view()
                    }}
                </div>
            </div>
            <label
                class="w-ask-line"
                on:pointerdown=move |_| {
                    asking.change(world);
                }
            >
                <input
                    node_ref=asking.field
                    type="text"
                    data-testid="ask"
                    role="combobox"
                    aria-label=move || asks().unwrap_or("Ask AkashOS")
                    aria-autocomplete="list"
                    aria-controls="w-entries"
                    aria-keyshortcuts=keys::spoken("Ctrl K")
                    aria-expanded=move || (count() > 0).to_string()
                    aria-activedescendant=move || {
                        (count() > 0 && !waits.get()).then(|| format!("w-entry-{}", chosen.get()))
                    }
                    placeholder="Ask AkashOS or search"
                    autocomplete="off"
                    spellcheck="false"
                    maxlength=akash_cards::MAX_REQUEST
                    prop:value=move || words.get()
                    on:focus=move |_| {
                        // Words that were just sent get it back with the window.
                        if !asking.sent.rests() {
                            asking.change(world);
                        }
                    }
                    on:paste=move |_| {
                        asking.send_on(world);
                        asking.begin(world);
                        asking.transfer();
                    }
                    on:drop=move |_| {
                        asking.open(world);
                        asking.transfer();
                    }
                    on:beforeinput=move |event| {
                        let known = asking.text.get_untracked();
                        asking.edit.update_value(|edit| edit.before(&event, &known));
                    }
                    on:input=move |event| {
                        let text = event_target_value(&event);
                        let was = asking.source.get_value();
                        let old = asking.text.get_untracked();
                        let source = asking.edit.with_value(|edit| edit.after(&event, was, &old, &text));
                        asking.write(world, text, source);
                    }
                    on:keydown=press
                />
                <Keys of="Ctrl K" />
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
                {(!row.folder.is_empty()).then(|| view! { <span>{row.folder}</span> })}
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
