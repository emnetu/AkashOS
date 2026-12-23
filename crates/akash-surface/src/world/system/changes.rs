//! What changed, as a page beside the work: a line for each change, what became of it, and
//! the way back. In a project it begins with the versions of that ([earlier]), and the key
//! that shows it goes on to everything else.
//!
//! The caret stays in the field that narrows the list down. The arrow keys go through the
//! lines from there, and Enter does what the line offers.

use std::time::Duration;

use akash_proto::{Checkpoint, CheckpointId, Deed, PastChange, ProjectId};
use leptos::{
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusOptions, HtmlElement, KeyboardEvent, MouseEvent};

use super::{
    Body, ahead,
    back::Back,
    bin::Bin,
    earlier,
    list::{Found, List, Wanted},
    page, past,
    saving::Saving,
    versions::Versions,
};
use crate::{
    canvas::cards::format::Clock,
    live,
    world::{
        areas::Pressed,
        icon::{Icon, Sign},
        keys::Keys,
        state::{Place, Thing, World},
    },
};

const ID: &str = "changes";
const LINES: &str = "changes-lines";
/// How many lines a page key goes.
const LEAP: isize = 10;
/// The next changes are fetched when the end is this near, in pixels.
const NEAR: i32 = 400;
/// What stays in sight above and below the line someone is at.
const AROUND: i32 = 40;
/// How long the page waits to know which list it shows.
const PATIENCE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy)]
pub struct Page {
    pub world: World,
    pub list: List,
    pub versions: Versions,
    /// The versions that fit what is typed.
    pub shown: Memo<Vec<Checkpoint>>,
    pub back: Back,
    field: NodeRef<html::Input>,
    lines: NodeRef<html::Div>,
    /// Whether typing was the last thing someone did here.
    pub typed: StoredValue<bool>,
}

/// Opens the page beside where someone is, with everything that changed. With `bin`, only
/// what is deleted is listed.
pub fn open(world: World, bin: bool) {
    Versions::of(world).begin(None, None);
    begin(world, bin);
}

/// Opens it with the versions of a project.
pub fn show(world: World, project: &ProjectId, at: Option<CheckpointId>) {
    let Some(place) = world.place_of(project) else {
        return world.trouble("That project isn't open in this window.");
    };
    let versions = Versions::of(world);
    versions.begin(Some(place), at);
    spawn_local(versions.look());
    begin(world, false);
}

fn begin(world: World, bin: bool) {
    Saving::of(world).look_in_bin();
    List::of(world).begin(Wanted {
        bin,
        ..Wanted::default()
    });
    let title = untrack(|| title(Versions::of(world)));
    page::open(world, ID, &title, "", Body::Changes);
}

fn title(versions: Versions) -> String {
    match versions.place.get() {
        Some(place) => format!("Earlier versions of {}", place.called()),
        None => "Everything that changed".into(),
    }
}

/// The key that shows the page: first what is about this project, then everything, and then
/// it closes.
pub fn turn(world: World) {
    let versions = Versions::of(world);
    if page::is_at(world, ID) {
        if versions.place.with_untracked(Option::is_some) {
            versions.begin(None, None);
        } else {
            page::close(world, ID);
        }
        return;
    }
    let coming = move || versions.coming.try_update_value(Option::take).flatten();
    if let Some(timer) = coming() {
        // Pressed once more before the page is there.
        timer.clear();
        return open(world, false);
    }
    let is_project = |place: &Place| place.project.with_untracked(Option::is_some);
    let place = world.here().filter(is_project).filter(|_| !world.sample);
    let Some(place) = place else {
        return open(world, false);
    };
    versions.begin(Some(place), None);
    let late = move || {
        coming();
        begin(world, false);
    };
    let timer = set_timeout_with_handle(late, PATIENCE);
    versions.coming.set_value(timer.ok());
    spawn_local(async move {
        versions.look().await;
        if let Some(timer) = coming() {
            timer.clear();
            let has_none = |all: &Option<Vec<_>>| all.as_ref().is_some_and(Vec::is_empty);
            match versions.all.with_untracked(has_none) {
                true => open(world, false),
                false => begin(world, false),
            }
        }
    });
}

impl Page {
    pub fn clock(self) -> Signal<Clock> {
        let shell = self.world.shell;
        Signal::derive(move || Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        })
    }

    fn is_of_project(self) -> bool {
        self.versions.place.with_untracked(Option::is_some)
    }

    fn turn(self, by: isize) {
        match self.is_of_project() {
            true => earlier::turn(self, by),
            false => self.list.turn(by),
        }
    }

    fn press(self, event: &KeyboardEvent) {
        if event.alt_key() || event.is_composing() {
            return;
        }
        // The caret is always in a text here. `Ctrl Z` is for that text only if typing was
        // the last thing someone did.
        let key = Pressed {
            event,
            writing: self.typed.get_value(),
            thing: None,
        };
        let undo = !key.writing && key.is("Ctrl Z");
        if undo && !event.repeat() {
            self.world.undo();
        }
        if undo || super::press(self.world, &key) {
            event.prevent_default();
            return;
        }
        if event.meta_key() || event.shift_key() {
            return;
        }
        let nothing_typed = self.list.wanted.with_untracked(|of| of.words.is_empty());
        let whole_list = event.ctrl_key() || nothing_typed;
        match event.key().as_str() {
            "ArrowUp" => self.turn(-1),
            "ArrowDown" => self.turn(1),
            "PageUp" => self.turn(-LEAP),
            "PageDown" => self.turn(LEAP),
            "Home" if whole_list => self.turn(isize::MIN),
            "End" if whole_list => self.turn(isize::MAX),
            "Enter" if is_at_button(event) => return,
            // Held down, it would undo and bring back over and over.
            "Enter" if !event.repeat() && self.is_of_project() => ahead::enter(self),
            "Enter" if !event.repeat() => self.take_way_back(),
            "Enter" => {}
            _ => return,
        }
        event.prevent_default();
    }

    /// Does what the line offers.
    fn take_way_back(self) {
        let change = self.list.current();
        if let Some((_, change)) = change.as_ref().and_then(past::way_back) {
            self.world.run(Deed::Undo {
                change: Some(change),
            });
        }
    }

    /// A press on a line leaves the caret in the field.
    pub fn hold(self, event: &MouseEvent) {
        event.prevent_default();
        if let Some(field) = self.field.get_untracked() {
            let stay = FocusOptions::new();
            stay.set_prevent_scroll(true);
            let _ = field.focus_with_options(&stay);
        }
    }

    /// Brings the line someone is at into sight.
    fn reveal(self) {
        let Some(lines) = self.lines.get_untracked() else {
            return;
        };
        let line = lines.query_selector("[aria-selected=true]").ok().flatten();
        let Some(line) = line.and_then(|line| line.dyn_into::<HtmlElement>().ok()) else {
            return;
        };
        let top = line.offset_top() - AROUND;
        let bottom = line.offset_top() + line.offset_height() + AROUND - lines.client_height();
        let now = lines.scroll_top();
        if top < now || bottom > now {
            lines.set_scroll_top(if top < now { top } else { bottom.min(top) });
        }
    }

    fn fetch_more_near_the_end(self) {
        if self.is_of_project() {
            return;
        }
        if let Some(lines) = self.lines.get_untracked() {
            let left = lines.scroll_height() - lines.scroll_top() - lines.client_height();
            if lines.client_height() > 0 && left < NEAR {
                self.list.more();
            }
        }
    }
}

/// A button does what it says itself.
fn is_at_button(event: &KeyboardEvent) -> bool {
    let at = event.target().and_then(|at| at.dyn_into::<Element>().ok());
    at.is_some_and(|at| at.tag_name() == "BUTTON")
}

pub fn draw(world: World, thing: Thing) -> AnyView {
    let list = List::of(world);
    let saving = Saving::of(world);
    let versions = Versions::of(world);
    let words = Memo::new(move |_| list.wanted.with(|of| of.words.clone()));
    let shown = move |_: Option<&_>| {
        let shell = world.shell;
        let clock = Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        };
        words.with(|words| versions.narrowed(words, &clock))
    };
    let page = Page {
        world,
        list,
        versions,
        shown: Memo::new(shown),
        back: Back::of(world),
        field: NodeRef::new(),
        lines: NodeRef::new(),
        typed: StoredValue::new(false),
    };
    let place = Memo::new(move |_| versions.place.get());
    Effect::new(move |_| thing.title.set(title(versions)));
    // Closed here, it may be open somewhere else by now.
    on_cleanup(move || {
        if !page::is_open(world, ID) {
            versions.begin(None, None);
        }
    });
    earlier::follow(page, thing);
    Effect::new(move |_| {
        saving.follow();
        page.typed.set_value(false);
    });
    Effect::new(move |_| {
        list.wanted.track();
        saving.follow();
        if place.get().is_none() {
            list.ask();
        }
    });
    // Below its line it says what going back changes, as soon as that is known.
    let is_told = Memo::new(move |_| {
        let at = versions.at.get();
        let compared = versions
            .compared
            .with(|all| at.map(|at| all.contains_key(&at)));
        (versions.at.get(), compared)
    });
    Effect::new(move |before: Option<_>| {
        let of = |found: &Option<Found>| found.as_ref().map(|found| found.of.clone());
        let now = (
            list.at.get(),
            list.found.with(of),
            is_told.get(),
            place.get(),
        );
        let moved = before.as_ref() != Some(&now);
        spawn_local(async move {
            tick().await;
            if moved {
                page.reveal();
            }
            page.fetch_more_near_the_end();
        });
        now
    });
    let is_bin = Memo::new(move |_| list.wanted.with(|of| of.bin));
    view! {
        <div class="w-system-changes" on:keydown=move |event| page.press(&event)>
            <input
                class="field"
                data-first
                type="text"
                role="combobox"
                autocomplete="off"
                spellcheck="false"
                aria-label=move || match (place.get().is_some(), is_bin.get()) {
                    (true, _) => "Narrow down the earlier versions",
                    (_, true) => "Narrow down what is deleted",
                    (_, false) => "Narrow down what changed",
                }
                aria-expanded="true"
                aria-haspopup="grid"
                aria-controls=LINES
                aria-activedescendant=move || match place.get() {
                    Some(_) => versions.at.with(|at| at.as_ref().map(earlier::id_of)),
                    None => list.at.get().map(id_of),
                }
                placeholder="Type to narrow this down"
                node_ref=page.field
                prop:value=move || list.wanted.with(|of| of.words.clone())
                on:input=move |event| {
                    page.typed.set_value(true);
                    list.wanted.update(|of| of.words = event_target_value(&event));
                }
            />
            {move || match place.get() {
                Some(place) => earlier::filters(page, place).into_any(),
                None => filters(page, is_bin).into_any(),
            }}
            <div
                class="w-system-lines"
                id=LINES
                role="grid"
                aria-label=move || match (place.get().is_some(), is_bin.get()) {
                    (true, _) => "Earlier versions",
                    (_, true) => "What is deleted",
                    (_, false) => "What changed",
                }
                node_ref=page.lines
                on:scroll=move |_| page.fetch_more_near_the_end()
            >
                {move || match place.get() {
                    Some(place) => earlier::draw(page, place),
                    None => everything(page),
                }}
            </div>
        </div>
    }
    .into_any()
}

fn everything(page: Page) -> AnyView {
    let list = page.list;
    view! {
        {move || trouble(list)}
        {move || list.found.get().map(|found| lines(page, &found))}
    }
    .into_any()
}

/// The way to the versions of the project someone is in, and the bin: a filter that is there
/// as long as anything is deleted.
fn filters(page: Page, is_bin: Memo<bool>) -> impl IntoView {
    let world = page.world;
    let project = Memo::new(move |_| {
        world.at.track();
        let place = world.here().filter(|_| !world.sample)?;
        place.project.get().map(|_| place)
    });
    let versions = move |place: Place| {
        let show = move |event: MouseEvent| {
            page.list.wanted.update(|of| of.bin = false);
            page.versions.begin(Some(place), None);
            spawn_local(page.versions.look());
            page.hold(&event);
        };
        view! {
            <button
                class="secondary"
                on:mousedown=move |event| page.hold(&event)
                on:click=show
            >
                {move || format!("Earlier versions of {}", place.called())}
            </button>
        }
    };
    let bin = Bin::of(page.world);
    let count = Memo::new(move |_| bin.items.with(|items| items.len()));
    // The caret goes back to the field, so Enter is for the line someone is at.
    let turn = move |event: MouseEvent| {
        page.list.wanted.update(|of| of.bin = !of.bin);
        page.hold(&event);
    };
    view! {
        <div class="w-system-filters">
            {move || project.get().map(versions)}
            <Show when=move || is_bin.get() || count.get() != 0>
                <button
                    class="secondary"
                    aria-pressed=move || is_bin.get().to_string()
                    on:mousedown=move |event| page.hold(&event)
                    on:click=turn
                >
                    {move || is_bin.get().then(|| view! { <Sign icon=Icon::Check /> })}
                    {move || format!("Deleted: {}", count.get())}
                </button>
            </Show>
        </div>
    }
}

fn id_of(change: u64) -> String {
    format!("change-{change}")
}

/// Why nothing newer shows, or that it takes a while.
fn trouble(list: List) -> Option<AnyView> {
    let late = || view! { <p class="w-system-note">"Looking…"</p> }.into_any();
    let Some(message) = list.trouble.get() else {
        return list.is_late.get().then(late);
    };
    let again = (!live::preview()).then(|| {
        view! {
            <button class="secondary" on:click=move |_| list.ask()>
                "Try again"
            </button>
        }
    });
    Some(view! { <p class="w-system-note" role="alert">{message} " " {again}</p> }.into_any())
}

fn lines(page: Page, found: &Found) -> AnyView {
    let Wanted { bin, words } = &found.of;
    if found.changes.is_empty() {
        let nothing = past::nothing(*bin, words);
        return view! { <p class="w-system-note" role="status">{nothing}</p> }.into_any();
    }
    let clock = page.clock().get();
    let days = past::days(&found.changes, |change| change.at_ms, &clock);
    let only_today = days.len() == 1 && days[0].0 == "Today";
    let day = |(day, changes): (String, Vec<PastChange>)| {
        let changes = changes
            .into_iter()
            .map(|change| line(page, &change, &clock));
        let heading = (!only_today).then(|| view! { <h4 aria-hidden="true">{day.clone()}</h4> });
        view! {
            <div role="rowgroup" aria-label=day>
                {heading}
                {changes.collect_view()}
            </div>
        }
    };
    let is_all = found.next.is_none() && !bin && words.trim().is_empty();
    let end = is_all.then(|| past::end(found.complete_after_ms, &clock));
    view! {
        {days.into_iter().map(day).collect_view()}
        {end.map(|end| view! { <p class="w-system-note">{end}</p> })}
    }
    .into_any()
}

fn line(page: Page, change: &PastChange, clock: &Clock) -> impl IntoView + use<> {
    let at = page.list.at;
    let seq = change.seq;
    let state = past::state(change, clock);
    let back = past::way_back(change);
    let way_back = move || {
        let (label, _) = back.filter(|_| at.get() == Some(seq))?;
        Some(view! {
            <button class="primary" tabindex="-1" on:click=move |_| page.take_way_back()>
                {label}
                " "
                <Keys of="Enter" />
            </button>
        })
    };
    view! {
        <div
            class="w-system-change"
            id=id_of(seq)
            role="row"
            aria-selected=move || (at.get() == Some(seq)).to_string()
            on:mousedown=move |event| page.hold(&event)
            on:click=move |_| at.set(Some(seq))
        >
            <time role="gridcell">{clock.exact(change.at_ms)}</time>
            <div role="gridcell">
                <span>{past::told(change)}</span>
                {state.map(|state| view! { " " <small>{state}</small> })}
                {way_back}
            </div>
        </div>
    }
}
