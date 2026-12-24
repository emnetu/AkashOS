//! What needs the person.
//!
//! One cause is counted once, however many projects it holds up. `F8` goes from one to the
//! next, and `Esc` leads back to the line they were in before the first.

use akash_proto::{Deed, Need, NeedFrom, Pace};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

use super::{
    agents::{self, reader},
    areas,
    deeds::{Offers, Said},
    focus::{self, Why},
    icon::{Icon, Sign},
    keys::{self, Keys},
    state::{Key, Place, Thing, World},
};
use crate::canvas::cards::format::{Clock, capital};

#[derive(Clone, Copy)]
pub struct Flag {
    /// A need can lead to an offer in a place or open its own thing.
    at: StoredValue<Option<(String, Why)>>,
    /// The asking line is outside the world, so the frame's moment can't keep its caret.
    draft: StoredValue<Option<Draft>>,
}

#[derive(Clone)]
enum Draft {
    Ask {
        start: u32,
        end: u32,
        direction: String,
        left: i32,
    },
    Message(agents::Interrupted),
}

impl Flag {
    pub fn new() -> Self {
        Self {
            at: StoredValue::new(None),
            draft: StoredValue::new(None),
        }
    }

    fn asking_line() -> Option<HtmlInputElement> {
        document()
            .query_selector("[data-testid=ask]")
            .ok()??
            .dyn_into()
            .ok()
    }

    /// Leave the interruption first, so a second Esc still leads back behind the draft.
    pub fn back_to_draft(self, world: World) -> bool {
        let Some((_, why)) = self.current(world) else {
            return false;
        };
        let Some(draft) = self.draft.get_value() else {
            return false;
        };
        self.draft.set_value(None);
        if let Why::Opened(key) = why
            && let Some(thing) = world.thing(key)
        {
            leave(world, thing);
        } else {
            world.trail.back_to(world, why);
        }
        match draft {
            Draft::Ask {
                start,
                end,
                direction,
                left,
            } => {
                world.asking.open(world);
                if let Some(line) = Self::asking_line() {
                    let _ = line.set_selection_range_with_direction(start, end, &direction);
                    line.set_scroll_left(left);
                }
            }
            Draft::Message(message) => message.restore(world),
        }
        true
    }

    fn current(self, world: World) -> Option<(String, Why)> {
        self.at.get_value().filter(|(_, why)| {
            world.trail.is(*why)
                && !matches!(why, Why::Opened(key) if world.at.get_untracked().thing != Some(*key))
        })
    }
}

pub fn pace(pace: Pace) -> &'static str {
    match pace {
        Pace::Quiet => "quiet",
        Pace::Working => "working",
        Pace::Broken => "broken",
    }
}

/// Every need once, in the same order as "What needs me?".
pub fn needs(world: World) -> Vec<(Need, Key)> {
    collect(world, false)
}

fn collect(world: World, history: bool) -> Vec<(Need, Key)> {
    let mut all: Vec<(Need, Key)> = Vec::new();
    world.places.with(|places| {
        for place in places {
            place.standing.with(|standing| {
                for need in &standing.needs {
                    if !all.iter().any(|(known, _)| known.id == need.id) {
                        all.push((need.clone(), place.key));
                    }
                }
            });
        }
    });
    areas::needs(world, &mut all, history);
    all.sort_by_key(|(need, _)| need.urgency());
    all
}

/// Goes to the next thing that needs someone, or back to the one before.
pub fn next(world: World, backwards: bool) {
    let all = untrack(|| collect(world, backwards));
    if all.is_empty() {
        let protected = world.said.with_untracked(|current| {
            current
                .as_ref()
                .is_some_and(|line| line.wrong || line.undo.is_some())
        });
        if !protected {
            world.said.set(Some(Said {
                text: "Nothing in your projects needs you right now.".into(),
                no_needs: true,
                ..Said::default()
            }));
        }
        return;
    }
    // Going through them again starts at the most urgent.
    let last = world
        .flag
        .current(world)
        .and_then(|(id, _)| all.iter().position(|(need, _)| need.id == id));
    let count = all.len();
    let at = match (last, backwards) {
        (None, false) => 0,
        (None, true) => count - 1,
        (Some(last), false) => (last + 1) % count,
        (Some(last), true) => (last + count - 1) % count,
    };
    let (need, place) = &all[at];
    let Some(place) = world.place(*place) else {
        return;
    };
    show(world, place, need);
}

/// A permanent agent card was visited, not opened for this interruption.
pub(super) fn leave(world: World, thing: Thing) {
    if thing.loose {
        world.close(thing);
    } else {
        world.trail.back_to(world, Why::Opened(thing.key));
    }
}

/// Goes to a need, with the first answer ready to be pressed.
pub fn show(world: World, place: Place, need: &Need) {
    // A trip through different kinds of need still has just one way back.
    let current = world.flag.current(world);
    if current.is_none() {
        let draft = world
            .asking
            .draft_field()
            .and_then(|field| field.dyn_into::<HtmlInputElement>().ok())
            .and_then(|line| {
                Some(Draft::Ask {
                    start: line.selection_start().ok()??,
                    end: line.selection_end().ok()??,
                    direction: line.selection_direction().ok()??,
                    left: line.scroll_left(),
                })
            })
            .or_else(|| agents::Interrupted::pause(world).map(Draft::Message));
        world.flag.draft.set_value(draft);
    }
    let previous = match current {
        Some((id, Why::Opened(key))) if id != need.id => world.thing(key),
        // Even wrapping back to the only review should leave just one step for Esc.
        Some((_, Why::Within)) => {
            world.trail.back_to(world, Why::Within);
            None
        }
        _ => None,
    };
    world
        .trail
        .during_draft(world, || visit(world, place, need, previous));
}

fn visit(world: World, place: Place, need: &Need, previous: Option<Thing>) {
    if let Some(key) = areas::open_need(world, need, previous) {
        world
            .flag
            .at
            .set_value(Some((need.id.clone(), Why::Opened(key))));
        return;
    }
    if let Some(thing) = previous {
        leave(world, thing);
    }
    if let NeedFrom::PullRequest {
        project, number, ..
    } = &need.from
    {
        if place
            .project
            .with_untracked(|id| id.as_ref() != Some(project))
        {
            world.trouble("That pull request is no longer in this project.");
            return;
        }
        if world.trail.is(Why::Needs) {
            world.trail.back_to(world, Why::Needs);
        }
        // A preselected row still needs a return step. A refused visit has none.
        let opened = super::work::try_open_pull(world, place, *number);
        world
            .flag
            .at
            .set_value(opened.then(|| (need.id.clone(), Why::Within)));
        return;
    }
    if matches!(need.from, NeedFrom::Run { .. }) {
        world.trouble("That agent’s question or result isn’t here any more.");
        return;
    }
    world.trail.interrupt(world, Why::Needs);
    world.flag.at.set_value(Some((need.id.clone(), Why::Needs)));
    world.visit(place);
    // In a place nobody has been near yet, the view follows once its questions are measured.
    let needs = world.needs(place);
    if needs.h > 0.0 {
        world.show(needs);
    }
    focus::to_offer(world, place, need.id.clone());
}

/// In the middle at the top: how much needs someone, and the key that leads there. It knows of
/// projects and agents but not of mail and tasks, so without a need it says nothing at all.
#[component]
pub fn Mark() -> impl IntoView {
    let world = World::expect();
    let all = Memo::new(move |_| needs(world));
    // The flag and the reply can arrive in either order. While raised, also listen
    // for a later answer to an earlier check. Retire it even behind a draft.
    Effect::new(move |_| {
        if all.with(Vec::is_empty) {
            return;
        }
        for status in [world.asking.sent.missed, world.said] {
            if status.with(|line| line.as_ref().is_some_and(|line| line.no_needs)) {
                status.set(None);
            }
        }
    });
    view! {
        <Show when=move || !all.with(Vec::is_empty)>
            <button
                class="flag w-flag"
                data-testid="flag"
                data-count=move || all.with(Vec::len)
                aria-keyshortcuts=keys::spoken("F8")
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| next(world, false)
            >
                <Sign icon=Icon::Flag />
                <span aria-live="polite">
                    {move || match all.with(Vec::len) {
                        1 => "1 needs you".to_owned(),
                        n => format!("{n} need you"),
                    }}
                </span>
                <Keys of="F8" />
            </button>
        </Show>
    }
}

fn clock(world: World) -> Clock {
    Clock {
        now_ms: world.shell.now_ms.get(),
        offset_min: world.shell.offset_min,
    }
}

// A project's line already counts the agents. Open the whole decision rather
// than offering a shortcut that would only answer the first of several runs.
pub fn run_action(need: &Need) -> Option<&'static str> {
    matches!(need.from, NeedFrom::Run { .. }).then(|| {
        if agents::stuck(need) {
            "See the steps"
        } else if need
            .offers
            .iter()
            .any(|offer| matches!(offer.deed, Deed::ReviewRun { .. }))
        {
            "Review it"
        } else {
            "See the question"
        }
    })
}

// The service can append an agent's sentence to a Git conflict. Only the file
// count belongs to the comparison, including a branch name with dots in it.
fn changed(line: &str) -> Option<(&str, &str)> {
    let end = line
        .find(". ")
        .or_else(|| line.strip_suffix('.').map(str::len))?;
    let (files, rest) = line.split_at(end);
    let count = files.strip_prefix("At least ").unwrap_or(files);
    let (number, what) = count.split_once(' ')?;
    let changed = match number {
        "One" | "one" => {
            what.starts_with("file changed on ") || what.starts_with("file has a conflict on ")
        }
        n if n.parse::<usize>().is_ok_and(|n| n > 0) => {
            what.starts_with("files changed on ") || what.starts_with("files have conflicts on ")
        }
        _ => false,
    };
    changed.then_some((files, rest))
}

/// How a place stands, the files that changed, and the way into what its agents ask.
#[component]
pub fn Standing(place: Place) -> impl IntoView {
    let world = World::expect();
    let sentence = Memo::new(move |_| {
        (
            place.standing.with(|standing| standing.line.clone()),
            place.project.get(),
        )
    });
    let line = move || {
        let (line, project) = sentence.get();
        let Some((project, (files, rest))) = project
            .filter(|_| !world.sample && world.sample_day.get().is_none())
            .zip(changed(&line))
        else {
            return line.into_any();
        };
        let press = move |_| {
            world.run(Deed::Compare {
                project: project.clone(),
                path: None,
            })
        };
        view! {
            <button class="link" style="display:inline;white-space:normal"
                on:click=press>{files.to_owned()}</button>{rest.to_owned()}
        }
        .into_any()
    };
    let since = move || {
        place
            .standing
            .with(|standing| since(standing, &clock(world)))
    };
    let first = Memo::new(move |_| {
        needs(world)
            .into_iter()
            .find_map(|(need, at)| (at == place.key).then_some(need))
    });
    view! {
        <p class="w-line">
            {line} " "
            <span class="w-since">{since}</span> " "
            {move || {
                let need = first.get()?;
                let label = agents::action_label(world, &need)?;
                Some(view! {
                    <button class="link" title=need.asks.clone()
                        hidden=move || reader::deciding(world)
                        on:mousedown=|event| event.prevent_default()
                        on:click=move |_| show(world, place, &need)>{label}</button>
                })
            }}
        </p>
        <areas::ProjectLine place />
    }
}

#[test]
fn only_the_changed_files_open_a_comparison() {
    assert_eq!(
        changed("One file changed on fix.2."),
        Some(("One file changed on fix.2", "."))
    );
    assert_eq!(
        changed("2 files have conflicts on main. Kite needs you."),
        Some(("2 files have conflicts on main", ". Kite needs you."))
    );
    assert!(changed("At least one file changed on no branch.").is_some());
    assert!(changed("Everything is committed on main.").is_none());
    assert!(changed("Some files couldn't be compared.").is_none());
}

/// "Since 7:48", unless the sentence itself says when.
fn since(standing: &akash_proto::Standing, clock: &Clock) -> Option<String> {
    let when = clock.listed(standing.since_ms?);
    let told = standing.line.to_lowercase().contains(&when.to_lowercase());
    (!told).then(|| capital(&format!("since {when}")))
}

/// What a place needs from someone, with the answers beside it.
#[component]
pub fn Questions(place: Place) -> impl IntoView {
    let world = World::expect();
    view! {
        // Only a need that itself has changed is drawn again, so nobody loses a button they
        // are about to press.
        <For
            each=move || place.standing.with(|standing| standing.needs.iter()
                .filter(|need| run_action(need).is_none()).cloned().collect::<Vec<_>>())
            key=|need| format!("{need:?}")
            children=move |need| {
                let told = {
                    let need = need.clone();
                    move || when(&need, &clock(world))
                };
                view! {
                    <div
                        class="w-need"
                        role="group"
                        data-testid="need"
                        data-id=need.id.clone()
                        aria-label=need.asks.clone()
                    >
                        <p class="w-asks">{need.asks.clone()}</p>
                        <p class="w-when">{told}</p>
                        <Offers offers=need.offers.clone() />
                    </div>
                }
            }
        />
    }
}

/// "Holds up Kite and Moth. Asked at 7:48. Until 9:20."
fn when(need: &Need, clock: &Clock) -> String {
    let mut told = Vec::new();
    match need.holds_up.as_slice() {
        [] => {}
        [one] => told.push(format!("Holds up {one}.")),
        [first @ .., last] => {
            told.push(format!("Holds up {} and {last}.", first.join(", ")));
        }
    }
    told.push(format!("Asked {}.", at(clock, need.since_ms)));
    if let Some(by) = need.by_ms {
        told.push(format!("Until {}.", clock.listed(by)));
    }
    told.join(" ")
}

fn at(clock: &Clock, ms: i64) -> String {
    if clock.days_away(ms) == 0 {
        format!("at {}", clock.exact(ms))
    } else {
        let day = clock.named(ms);
        match day {
            "Today" | "Yesterday" | "Tomorrow" => day.to_lowercase(),
            _ => format!("on {}", clock.day(ms)),
        }
    }
}
