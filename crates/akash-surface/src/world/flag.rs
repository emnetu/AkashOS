//! What needs the person.
//!
//! One cause is counted once, however many projects it holds up. `F8` goes from one to the
//! next, and `Esc` leads back to the line they were in before the first.

use std::cmp::Reverse;

use akash_proto::{Deed, Need, NeedFrom, Pace};
use leptos::prelude::*;

use super::{
    agents::reader,
    areas,
    deeds::Offers,
    focus::{self, Why},
    icon::{Icon, Sign},
    keys::{self, Keys},
    state::{Key, Place, World},
};
use crate::canvas::cards::format::{Clock, capital};

#[derive(Clone, Copy)]
pub struct Flag {
    /// A need can lead to an offer in a place or open its own thing.
    at: StoredValue<Option<(String, Why)>>,
}

impl Flag {
    pub fn new() -> Self {
        Self {
            at: StoredValue::new(None),
        }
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

/// Every need once. After deadlines, the latest question or result from an agent comes first.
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
    order(&mut all);
    all
}

fn order(all: &mut [(Need, Key)]) {
    all.sort_by_key(|(need, _)| {
        let from_agent = matches!(need.from, NeedFrom::Run { .. });
        (
            need.by_ms.unwrap_or(i64::MAX),
            Reverse(from_agent.then_some(need.since_ms)),
            Reverse(need.holds_up.len()),
            need.since_ms,
        )
    });
}

/// Goes to the next thing that needs someone, or back to the one before.
pub fn next(world: World, backwards: bool) {
    let all = untrack(|| collect(world, backwards));
    if all.is_empty() {
        world.say("Nothing needs you right now.", None);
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

/// Goes to a need, with the first answer ready to be pressed.
pub fn show(world: World, place: Place, need: &Need) {
    // A trip through different kinds of need still has just one way back.
    let previous = match world.flag.current(world) {
        Some((id, Why::Opened(key))) if id != need.id => world.thing(key),
        _ => None,
    };
    if let Some(key) = areas::open_need(world, need, previous) {
        world
            .flag
            .at
            .set_value(Some((need.id.clone(), Why::Opened(key))));
        return;
    }
    if let Some(thing) = previous {
        world.close(thing);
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

/// In the middle at the top: how much needs someone, and the key that leads there.
#[component]
pub fn Mark() -> impl IntoView {
    let world = World::expect();
    let all = Memo::new(move |_| needs(world));
    view! {
        <Show
            when=move || !all.with(Vec::is_empty)
            fallback=move || {
                view! {
                    <Show when=move || world.ready.get()>
                        <span class="w-flag">"Nothing needs you."</span>
                    </Show>
                }
            }
        >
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
        if need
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
        let Some((project, (files, rest))) = project.filter(|_| !world.sample).zip(changed(&line))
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
    let first_run = Memo::new(move |_| {
        place.standing.with(|standing| {
            standing
                .needs
                .iter()
                .filter(|need| run_action(need).is_some())
                .max_by_key(|need| need.since_ms)
                .cloned()
        })
    });
    view! {
        <p class="w-line">
            {line} " "
            <span class="w-since">{since}</span> " "
            {move || {
                let need = first_run.get()?;
                if let NeedFrom::Run { run } = &need.from
                    && reader::answering(world, run)
                {
                    return None;
                }
                let label = run_action(&need)?;
                Some(view! {
                    <button class="link" title=need.asks.clone()
                        on:mousedown=|event| event.prevent_default()
                        on:click=move |_| show(world, place, &need)>{label}</button>
                })
            }}
        </p>
        <areas::ProjectLine place />
    }
}

#[test]
fn a_new_result_precedes_an_older_question_but_not_a_deadline() {
    let need = |id: &str, since_ms, by_ms, holds_up: Vec<String>| Need {
        id: id.into(),
        asks: String::new(),
        since_ms,
        by_ms,
        holds_up,
        from: NeedFrom::Run {
            run: akash_proto::RunId(id.into()),
        },
        offers: Vec::new(),
    };
    let mut all = [
        (need("question", 10, None, vec!["Kite".into()]), 1),
        (need("old result", 5, None, vec![]), 2),
        (need("new result", 20, None, vec![]), 3),
        (need("deadline", 1, Some(30), vec![]), 4),
    ];
    order(&mut all);
    assert_eq!(all.map(|(_, key)| key), [4, 3, 1, 2]);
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
