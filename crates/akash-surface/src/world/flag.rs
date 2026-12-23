//! What needs the person.
//!
//! One cause is counted once, however many projects it holds up. `F8` goes from one to the
//! next, and `Esc` leads back to the line they were in before the first.

use akash_proto::{Need, Pace};
use leptos::prelude::*;

use super::{
    deeds::Offers,
    focus::{self, Why},
    state::{Key, Place, World},
};
use crate::canvas::cards::format::{Clock, capital};

#[derive(Clone, Copy)]
pub struct Flag {
    /// The need that was shown last.
    at: RwSignal<Option<String>>,
}

impl Flag {
    pub fn new() -> Self {
        Self {
            at: RwSignal::new(None),
        }
    }
}

pub fn pace(pace: Pace) -> &'static str {
    match pace {
        Pace::Quiet => "quiet",
        Pace::Working => "working",
        Pace::Broken => "broken",
    }
}

/// Every need once, with the place that shows it: first what has a deadline, then what has
/// waited longest.
pub fn needs(world: World) -> Vec<(Need, Key)> {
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
    all.sort_by_key(|(need, _)| (need.by_ms.unwrap_or(i64::MAX), need.since_ms));
    all
}

/// Goes to the next thing that needs someone, or back to the one before.
pub fn next(world: World, backwards: bool) {
    let all = untrack(|| needs(world));
    if all.is_empty() {
        world.say("Nothing needs you right now.", None);
        return;
    }
    // Going through them again starts at the most urgent.
    let last = world
        .trail
        .is(Why::Needs)
        .then(|| world.flag.at.get_untracked())
        .flatten()
        .and_then(|id| all.iter().position(|(need, _)| need.id == id));
    let count = all.len();
    let at = match (last, backwards) {
        (None, _) => 0,
        (Some(last), false) => (last + 1) % count,
        (Some(last), true) => (last + count - 1) % count,
    };
    let (need, place) = &all[at];
    let Some(place) = world.place(*place) else {
        return;
    };
    show(world, place, need);
}

/// Goes to a need, with the first answer ready to be pressed.
fn show(world: World, place: Place, need: &Need) {
    world.trail.interrupt(world, Why::Needs);
    world.flag.at.set(Some(need.id.clone()));
    world.visit(place);
    world.show(world.needs(place));
    focus::to_offer(world, place, need.id.clone());
}

/// In the middle at the top: how much needs someone, and the key that leads there.
#[component]
pub fn Mark() -> impl IntoView {
    let world = World::expect();
    let all = Memo::new(move |_| needs(world));
    view! {
        <Show when=move || !all.with(Vec::is_empty)>
            <button
                class="w-flag"
                data-testid="flag"
                data-count=move || all.with(Vec::len)
                on:click=move |_| next(world, false)
            >
                <strong>
                    {move || match all.with(Vec::len) {
                        1 => "1 needs you".to_owned(),
                        n => format!("{n} need you"),
                    }}
                </strong>
                <kbd>"F8"</kbd>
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

/// How a place stands.
#[component]
pub fn Standing(place: Place) -> impl IntoView {
    let world = World::expect();
    let since = move || {
        place
            .standing
            .with(|standing| since(standing, &clock(world)))
    };
    view! {
        <p class="w-line">
            {move || place.standing.with(|standing| standing.line.clone())} " "
            <span class="w-since">{since}</span>
        </p>
    }
}

/// "Since 7:48", unless the sentence itself says when.
fn since(standing: &akash_proto::Standing, clock: &Clock) -> Option<String> {
    let when = clock.stamp(standing.since_ms?);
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
            each=move || place.standing.with(|standing| standing.needs.clone())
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
        told.push(format!("Until {}.", clock.stamp(by)));
    }
    told.join(" ")
}

fn at(clock: &Clock, ms: i64) -> String {
    if clock.days_away(ms) == 0 {
        format!("at {}", clock.time(ms))
    } else {
        let day = clock.named(ms);
        match day {
            "Today" | "Yesterday" | "Tomorrow" => day.to_lowercase(),
            _ => format!("on {}", clock.day(ms)),
        }
    }
}

/// On the short form of a place: that it needs someone, and the suggested answer.
#[component]
pub fn ShortNeeds(place: Place) -> impl IntoView {
    let world = World::expect();
    let first = move || {
        place
            .standing
            .with(|standing| standing.needs.first().cloned())
    };
    move || {
        first().and_then(|need| {
            let offer = need.offers.first()?.clone();
            let (label, asks) = (offer.label.clone(), need.asks.clone());
            let press = move |_| {
                if offer.way_back {
                    world.run(offer.deed.clone());
                } else {
                    // What can't be undone is decided where all of it can be read.
                    show(world, place, &need);
                }
            };
            Some(view! {
                <button class="w-offer" data-testid="short-offer" title=asks on:click=press>
                    {label}
                </button>
            })
        })
    }
}
