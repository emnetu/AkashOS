//! The earlier versions of a project, as a page beside the work: a line for each, and the way
//! back to it.

use akash_proto::{Checkpoint, CheckpointId, Covers, Deed, RestoreScope};
use leptos::{ev, prelude::*, task::spawn_local};

use super::{
    ahead, back,
    changes::{self, Page},
    effect, past,
    versions::KEPT,
};
use crate::{
    canvas::cards::format::Clock,
    world::{
        agents,
        keys::Keys,
        state::{Place, Thing},
    },
};

const GONE: &str = "Some older versions had to go, to make room.";

/// Keeps someone at a line that is listed, and finds out what going back there changes.
pub fn follow(page: Page, thing: Thing) {
    let versions = page.versions;
    let is_there = Memo::new(move |_| versions.all.with(Option::is_some));
    Effect::new(move |_| {
        if !is_there.get() {
            return;
        }
        let at = versions.at.get();
        let shown = page.shown.get();
        if shown.iter().any(|version| Some(&version.id) == at.as_ref()) {
            versions.compare();
        } else {
            let newest = shown.first().map(|version| version.id.clone());
            if newest != at {
                versions.at.set(newest);
            }
        }
    });
    let is_here = Memo::new(move |_| page.world.at.get().thing == Some(thing.key));
    Effect::new(move |was_here: Option<bool>| {
        if is_here.get() && was_here == Some(false) {
            versions.compare_again();
        }
        is_here.get()
    });
    let returns = window_event_listener(ev::focus, move |_| {
        if is_here.get_untracked() {
            versions.compare_again();
        }
    });
    on_cleanup(move || {
        returns.remove();
        versions.stop();
    });
}

/// The version so many lines further down, or up.
pub fn turn(page: Page, by: isize) {
    let at = page.versions.at.get_untracked();
    let next = page.shown.with_untracked(|shown| {
        let mut rows = shown.iter();
        let row = rows.position(|version| Some(&version.id) == at.as_ref());
        let row = row.unwrap_or_default().saturating_add_signed(by);
        let version = shown.get(row.min(shown.len().max(1) - 1));
        version.map(|version| version.id.clone())
    });
    if next != at {
        page.versions.at.set(next);
    }
}

/// The way to everything else that changed, and keeping what is there now.
pub fn routes(page: Page, place: Place) -> impl IntoView {
    let keep = move |_| {
        if let Some(project) = place.project.get_untracked() {
            page.world.run(Deed::KeepVersion { project });
        }
    };
    view! {
        <div class="w-system-filters">
            <button
                class="secondary"
                on:mousedown=move |event| page.hold(&event)
                on:click=move |_| changes::turn(page.world)
            >
                {changes::WHAT_CHANGED}
                " "
                <Keys of="Ctrl H" />
            </button>
            <button
                class="secondary"
                on:mousedown=move |event| page.hold(&event)
                on:click=keep
            >
                {move || format!("Keep {} as it is now", place.called())}
            </button>
        </div>
    }
}

pub fn draw(page: Page, place: Place) -> AnyView {
    let versions = page.versions;
    let is_late = ahead::late(move || versions.all.with(Option::is_none));
    let clock = page.clock();
    // The lines stay as they are until another day begins.
    let days = Memo::new(move |_| {
        let days =
            |shown: &Vec<Checkpoint>| past::days(shown, |version| version.at_ms, &clock.get());
        page.shown.with(days)
    });
    let list = move || {
        let days = days.get();
        if versions.all.with(Option::is_none) {
            let is_silent = versions.trouble.with(Option::is_none);
            return (is_late.get() && is_silent).then(|| note("Looking…".into()));
        }
        if days.is_empty() {
            let words = page.list.wanted.with(|of| of.words.trim().to_owned());
            let has_gone = |all: &Option<Vec<_>>| {
                let mut all = all.iter().flatten();
                all.any(|version: &Checkpoint| version.older_gone)
            };
            return Some(note(match words.as_str() {
                "" => nothing(),
                words if versions.all.with(has_gone) => {
                    format!("No version says “{words}”. {GONE}")
                }
                words => format!("No version says “{words}”."),
            }));
        }
        let clock = clock.get_untracked();
        let only_today = days.len() == 1 && days[0].0 == "Today";
        let day = |(day, versions): (String, Vec<Checkpoint>)| {
            let heading =
                (!only_today).then(|| view! { <h4 aria-hidden="true">{day.clone()}</h4> });
            let lines = versions
                .into_iter()
                .map(|one| line(page, place, one, clock));
            view! {
                <div role="rowgroup" aria-label=day>
                    {heading}
                    {lines.collect_view()}
                </div>
            }
        };
        Some(days.into_iter().map(day).collect_view().into_any())
    };
    view! {
        {move || trouble(page)}
        {move || halfway(page, place, &clock.get())}
        {list}
        {move || not_kept(page)}
    }
    .into_any()
}

fn note(text: String) -> AnyView {
    view! { <p class="w-system-note" role="status">{text}</p> }.into_any()
}

fn nothing() -> String {
    "No versions yet. AkashOS keeps one when a terminal opens and when it closes, and before a \
     folder is deleted."
        .into()
}

/// Why there is nothing newer, and why what changed lately has no way back.
fn trouble(page: Page) -> impl IntoView {
    let versions = page.versions;
    let look = move |_| spawn_local(versions.look());
    let list = versions.trouble.get().map(|message| {
        view! {
            <p class="w-system-note" role="alert">
                {message}
                " "
                <button class="secondary" on:mousedown=move |event| page.hold(&event) on:click=look>
                    "Try again"
                </button>
            </p>
        }
    });
    let unsaved = versions.unsaved();
    let unsaved = unsaved.map(|one| view! { <p class="w-system-note">{one.message}</p> });
    view! {
        {list}
        {unsaved}
    }
}

/// Going back stopped in the middle, when the power went. Whoever works on goes on from that.
fn halfway(page: Page, place: Place, clock: &Clock) -> Option<impl IntoView + use<>> {
    let versions = page.versions;
    let (from, going) = versions.all.with(|all| {
        let mut all = all.iter().flatten();
        all.find_map(|version| Some((version.clone(), version.interrupted.clone()?)))
    })?;
    let name = place.called();
    let time_of = |id: &CheckpointId| {
        versions.all.with(|all| {
            let version = all.iter().flatten().find(|version| version.id == *id);
            version.map(|version| effect::time(clock, version.at_ms))
        })
    };
    let to = match time_of(&going.to) {
        Some(time) => format!("Going back to {time} stopped halfway"),
        None => "Going back stopped halfway".into(),
    };
    let text = format!("{to}, so {name} is a mixture of then and now.");
    let answer = |label: String, to: CheckpointId, seen: CheckpointId, scope: RestoreScope| {
        let go = move |_| {
            if let Some(project) = place.project.get_untracked() {
                page.world.run(Deed::GoBack {
                    project,
                    to: to.clone(),
                    scope: scope.clone(),
                    seen: seen.clone(),
                });
            }
        };
        view! {
            <button class="secondary" on:mousedown=move |event| page.hold(&event) on:click=go>
                {label}
            </button>
        }
    };
    let back = format!("Put {name} back to {}", effect::time(clock, from.at_ms));
    let leave = move |_| {
        if let Some(project) = place.project.get_untracked() {
            page.back.leave(page.world, project);
        }
    };
    Some(view! {
        <div class="w-system-halfway" role="alert">
            <p>{text}</p>
            <div class="w-system-answers">
                {answer(
                    "Finish it".into(),
                    going.to.clone(),
                    from.id.clone(),
                    going.scope.clone(),
                )}
                {answer(back, from.id, going.to, going.scope)}
                <button
                    class="secondary"
                    on:mousedown=move |event| page.hold(&event)
                    on:click=leave
                >
                    "Leave it like this"
                </button>
            </div>
        </div>
    })
}

/// What no way back leads to, said once below all of them.
fn not_kept(page: Page) -> impl IntoView {
    let newest = page.versions.all.with(|all| {
        let version = all.as_ref()?.first()?;
        match &version.covers {
            Covers::Project {
                not_saved,
                not_saved_count,
                ..
            } => Some(effect::not_kept(not_saved, *not_saved_count)),
            Covers::Files { .. } => None,
        }
    });
    let line = |text: String| view! { <p class="w-system-note">{text}</p> };
    newest
        .unwrap_or_default()
        .into_iter()
        .map(line)
        .collect_view()
}

pub fn id_of(version: &CheckpointId) -> String {
    format!("version-{}", version.0)
}

fn line(page: Page, place: Place, version: Checkpoint, clock: Clock) -> impl IntoView {
    let at = page.versions.at;
    let id = version.id.clone();
    let is_at = Memo::new(move |_| at.with(|at| at.as_ref() == Some(&id)));
    let id = version.id.clone();
    let shown = version.clone();
    let stays = how_long(page, place, &version, is_at);
    let gone = version.older_gone.then(|| {
        view! {
            <div role="row">
                <p class="w-system-note" role="gridcell">{GONE}</p>
            </div>
        }
    });
    view! {
        <div
            class="w-system-change"
            id=id_of(&version.id)
            role="row"
            aria-selected=move || is_at.get().to_string()
            on:mousedown=move |event| page.hold(&event)
            on:click=move |_| {
                if !is_at.get_untracked() {
                    at.set(Some(id.clone()));
                }
            }
        >
            <time role="gridcell">{clock.exact(version.at_ms)}</time>
            <div role="gridcell">
                <span>{version.note}</span>
                " "
                {stays}
                {move || {
                    let ahead = || ahead::draw(page, &shown, place.called(), clock);
                    is_at.get().then(ahead)
                }}
            </div>
        </div>
        {gone}
    }
}

/// The others go when room is needed, the oldest first.
fn how_long(
    page: Page,
    place: Place,
    version: &Checkpoint,
    is_at: Memo<bool>,
) -> impl IntoView + use<> {
    let (id, at_ms) = (version.id.clone(), version.at_ms);
    let stays = RwSignal::new(version.by_hand);
    let turn = move |_| {
        let (id, keep) = (id.clone(), !stays.get_untracked());
        let same_day = page.versions.same_day();
        let how = untrack(|| back::by_hand(&place.called(), &page.clock().get(), at_ms, keep));
        spawn_local(async move {
            let saved = page.versions.stay(&id, keep).await;
            if !same_day() {
                return;
            }
            match saved {
                Ok(()) => {
                    stays.try_set(keep);
                    agents::undo_elsewhere(page.world, how);
                }
                Err(refused) => page.world.trouble(refused.message),
            }
        });
    };
    let words = move |kept: &'static str, other: &'static str| {
        move || if stays.get() { kept } else { other }
    };
    move || {
        if !is_at.get() {
            let kept = || view! { <small>{KEPT}</small> };
            return stays.get().then(kept).into_any();
        }
        view! {
            <small role="status">
                {words("Stays until you ", "")}
                <button class="word" on:click=turn.clone()>
                    {words("let it go", "Keep it")}
                </button>
                {words(".", "")}
            </small>
        }
        .into_any()
    }
}
