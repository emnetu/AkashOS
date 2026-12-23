//! What changed, as a page beside the work: a line for each change, what became of it, and
//! the way back.
//!
//! The caret stays in the field that narrows the list down. The arrow keys go through the
//! lines from there, and Enter does what the line offers.

use akash_proto::{Deed, PastChange};
use leptos::{
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusOptions, HtmlElement, KeyboardEvent, MouseEvent};

use super::{
    Body,
    bin::Bin,
    list::{Found, List, Wanted},
    page, past,
    saving::Saving,
};
use crate::{
    canvas::cards::format::Clock,
    live,
    world::{
        areas::Pressed,
        icon::{Icon, Sign},
        keys::Keys,
        state::{Thing, World},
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

#[derive(Clone, Copy)]
struct Page {
    world: World,
    list: List,
    field: NodeRef<html::Input>,
    lines: NodeRef<html::Div>,
    /// Whether typing was the last thing someone did here.
    typed: StoredValue<bool>,
}

/// Opens the page beside where someone is. With `bin`, only what is deleted is listed.
pub fn open(world: World, bin: bool) {
    Saving::of(world).look_in_bin();
    List::of(world).begin(Wanted {
        bin,
        ..Wanted::default()
    });
    page::open(world, ID, "Everything that changed", "", Body::Changes);
}

/// The key that shows the page closes it again.
pub fn turn(world: World) {
    if !page::close(world, ID) {
        open(world, false);
    }
}

impl Page {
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
            "ArrowUp" => self.list.turn(-1),
            "ArrowDown" => self.list.turn(1),
            "PageUp" => self.list.turn(-LEAP),
            "PageDown" => self.list.turn(LEAP),
            "Home" if whole_list => self.list.turn(isize::MIN),
            "End" if whole_list => self.list.turn(isize::MAX),
            "Enter" if is_at_button(event) => return,
            // Held down, it would undo and bring back over and over.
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
    fn hold(self, event: &MouseEvent) {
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

pub fn draw(world: World, _thing: Thing) -> AnyView {
    let list = List::of(world);
    let saving = Saving::of(world);
    let page = Page {
        world,
        list,
        field: NodeRef::new(),
        lines: NodeRef::new(),
        typed: StoredValue::new(false),
    };
    Effect::new(move |_| {
        saving.follow();
        page.typed.set_value(false);
    });
    Effect::new(move |_| {
        list.wanted.track();
        saving.follow();
        list.ask();
    });
    Effect::new(move |before: Option<(Option<u64>, Option<Wanted>)>| {
        let of = |found: &Option<Found>| found.as_ref().map(|found| found.of.clone());
        let now = (list.at.get(), list.found.with(of));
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
                aria-label=move || match is_bin.get() {
                    true => "Narrow down what is deleted",
                    false => "Narrow down what changed",
                }
                aria-expanded="true"
                aria-haspopup="grid"
                aria-controls=LINES
                aria-activedescendant=move || list.at.get().map(id_of)
                placeholder="Type to narrow this down"
                node_ref=page.field
                prop:value=move || list.wanted.with(|of| of.words.clone())
                on:input=move |event| {
                    page.typed.set_value(true);
                    list.wanted.update(|of| of.words = event_target_value(&event));
                }
            />
            {filters(page, is_bin)}
            <div
                class="w-system-lines"
                id=LINES
                role="grid"
                aria-label=move || if is_bin.get() { "What is deleted" } else { "What changed" }
                node_ref=page.lines
                on:scroll=move |_| page.fetch_more_near_the_end()
            >
                {move || trouble(list)}
                {move || list.found.get().map(|found| lines(page, &found))}
            </div>
        </div>
    }
    .into_any()
}

/// The bin: a filter that is there as long as anything is deleted.
fn filters(page: Page, is_bin: Memo<bool>) -> impl IntoView {
    let bin = Bin::of(page.world);
    let count = Memo::new(move |_| bin.items.with(|items| items.len()));
    // The caret goes back to the field, so Enter is for the line someone is at.
    let turn = move |event: MouseEvent| {
        page.list.wanted.update(|of| of.bin = !of.bin);
        page.hold(&event);
    };
    view! {
        <Show when=move || is_bin.get() || count.get() != 0>
            <div class="w-system-filters">
                <button
                    class="secondary"
                    aria-pressed=move || is_bin.get().to_string()
                    on:mousedown=move |event| page.hold(&event)
                    on:click=turn
                >
                    {move || is_bin.get().then(|| view! { <Sign icon=Icon::Check /> })}
                    {move || format!("Deleted: {}", count.get())}
                </button>
            </div>
        </Show>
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
    let shell = page.world.shell;
    let clock = Clock {
        now_ms: shell.now_ms.get(),
        offset_min: shell.offset_min,
    };
    let days = past::days(&found.changes, &clock);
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
