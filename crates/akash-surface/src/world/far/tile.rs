//! The card of one project on the sheet.

use akash_proto::{Need, Offer, Pace};
use leptos::{either::Either, prelude::*};

use super::super::{
    answers, areas, flag, focus,
    icon::{Icon, Sign},
    place::Name,
    state::{Key, Place, World},
};
use super::{activity::Activity, share::Share};

/// A project keeps its contour when cards reorder. These lines carry no activity data.
fn contour(seed: u32) -> String {
    use std::fmt::Write;

    let mut path = String::with_capacity(1400);
    let tilt = (seed % 5) as i32 * 12 - 24;
    for i in 0..24 {
        let y = 8 + 3 * i;
        let crest = 145 - i * 5 + tilt;
        let trough = -88 + i * 6 - tilt;
        let end = 15 + i * 4;
        write!(
            path,
            "M0 {y}C85 {crest} 125 {trough} 212 {y}S345 {crest} 400 {end}"
        )
        .unwrap();
    }
    path
}

/// What every card looks at, worked out once for the whole sheet.
#[derive(Clone, Copy)]
pub struct Shared {
    pub preview: RwSignal<Option<Key>>,
    pub selected: Memo<Option<Key>>,
    pub needs: Memo<Vec<(Need, Key)>>,
    /// The projects somebody is asking for right now. The others step back.
    pub named: Memo<Option<Vec<Key>>>,
}

/// How a project looks from far away. One that needed someone and has its answer keeps the
/// room it had, so nothing below it moves twice.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Looks {
    Asks,
    Answered,
    Broken,
    Working,
    Quiet,
}

impl Looks {
    fn name(self) -> &'static str {
        match self {
            Looks::Asks => "asks",
            Looks::Answered => "answered",
            Looks::Broken => "broken",
            Looks::Working => "working",
            Looks::Quiet => "quiet",
        }
    }
}

/// When few share the window, each has a `share` of it for what goes on there. Among many it
/// is only the project itself, with the suggested answer if it has a question.
#[component]
pub fn Card(
    place: Place,
    shared: Shared,
    #[prop(optional, into)] share: Option<Signal<Share>>,
) -> impl IntoView {
    let world = World::expect();
    let seed = place.name.with_untracked(|name| {
        name.bytes()
            .fold(0u32, |s, b| s.wrapping_mul(31).wrapping_add(u32::from(b)))
    });
    let all = move || share.is_some_and(|share| share.get().answers);
    let lines = share.map(|share| Signal::derive(move || share.get().lines));
    let need = Memo::new(move |_| {
        shared.needs.with(|needs| {
            let own = needs.iter().find(|(_, at)| *at == place.key);
            own.map(|(need, _)| need.clone())
        })
    });
    let looks = Memo::new(move |was: Option<&Looks>| {
        let asked = matches!(was, Some(Looks::Asks | Looks::Answered));
        match place.standing.with(|standing| standing.pace) {
            _ if need.with(Option::is_some) => Looks::Asks,
            _ if asked => Looks::Answered,
            Pace::Broken => Looks::Broken,
            Pace::Working => Looks::Working,
            Pace::Quiet => Looks::Quiet,
        }
    });
    // The check mark can outlast a question. A quiet repository is still described
    // below it; a run with a time of its own isn't.
    let is_told = Memo::new(move |_| {
        share.is_some()
            && place
                .standing
                .with(|s| s.pace == Pace::Quiet && s.since_ms.is_none())
            && areas::tells(world, place)
    });
    let line = Memo::new(move |_| match need.get() {
        Some(need) => need.asks,
        None if is_told.get() => String::new(),
        None if place.desk => answers::on_desk(world, place).unwrap_or_default(),
        None => place.standing.with(|standing| standing.line.clone()),
    });
    let number = move || {
        let at = world.places.with(|places| {
            let mut projects = places.iter().filter(|place| !place.desk);
            projects.position(|other| *other == place)
        });
        at.filter(|at| *at < 9)
            .map(|at| view! { <kbd aria-hidden="true">{at + 1}</kbd> })
    };
    let sign = move || match looks.get() {
        Looks::Asks => Some(Icon::Flag),
        Looks::Answered => Some(Icon::Check),
        _ => None,
    };
    let missed = move || {
        let named = shared.named;
        named.with(|named| {
            named
                .as_ref()
                .is_some_and(|named| !named.contains(&place.key))
        })
    };
    // The desk is only there while something lies on it.
    let bare = move || {
        place.desk && answers::on_desk(world, place).is_none() && looks.get() == Looks::Quiet
    };
    view! {
        <article
            class="w-card"
            role="listitem"
            id=format!("card-{}", place.key)
            data-testid="place-card"
            data-id=place.id.get_value().0
            data-tone=(seed % 6).to_string()
            data-preview=move || shared.selected.get() == Some(place.key)
            data-desk=place.desk
            data-looks=move || looks.get().name()
            data-chosen=move || world.at.get().place == Some(place.key)
            data-missed=missed
            data-plain=move || share.is_some_and(|share| share.get().plain)
            style=("--span", move || share.map_or(1, |share| share.get().span).to_string())
            inert=missed
            hidden=bare
        >
            <div class="w-tile">
                <button
                    class="project-row w-way-in"
                    class:quiet=move || looks.get() == Looks::Quiet
                    on:focus=move |_| if !place.desk { shared.preview.set(Some(place.key)); }
                    on:click=move |_| world.go(place)
                >
                    {move || {
                        sign().map(|icon| view! { <span class="w-marker"><Sign icon /></span> })
                    }}
                    <span class="w-folder"><Sign icon=Icon::Folder /></span>
                    <span class="w-words">
                        <b class="project-name" id=format!("name-{}", place.key)>
                            <Name place />
                            {number}
                        </b>
                        <small title=move || line.get()>{move || line.get()}</small>
                    </span>
                    {move || {
                        (looks.get() == Looks::Working).then(|| view! { <Activity seed=place.key /> })
                    }}
                </button>
                {(!world.sample && !place.desk && share.is_some()).then(|| view! {
                    <button class="w-inspect"
                        aria-label="Preview project"
                        aria-describedby=format!("name-{}", place.key)
                        aria-pressed=move || (shared.selected.get() == Some(place.key)).to_string()
                        on:click=move |_| shared.preview.set(Some(place.key))>
                        <Sign icon=Icon::Right />
                    </button>
                })}
                {move || {
                    need.get()
                        .map(|need| {
                            view! { <div class="w-answers"><Answers place need all=all() /></div> }
                        })
                }}
            </div>
            {lines
                .and_then(|lines| areas::brief(world, place, lines))
                .map(|facts| view! {
                    <div class="w-nearby">
                        {(!world.sample && !place.desk).then(|| view! {
                            <header class="w-preview">
                                <svg class="w-contour" viewBox="0 0 400 100" preserveAspectRatio="none" aria-hidden="true">
                                    <path d=contour(seed) />
                                </svg>
                                <h2 class="w-preview-name"><Name place /></h2>
                                <div class="w-preview-actions">
                                    <button class="primary" on:click=move |_| world.go(place)>
                                        <Sign icon=Icon::Folder /> "Open project"
                                    </button>
                                    <Show when=move || world.sample_day.get().is_none()>
                                        <button class="secondary" on:click=move |event| {
                                            if event.is_trusted() && event.detail() < 2
                                                && let Some(project) = place.project.get_untracked() {
                                                world.run(akash_proto::Deed::PrepareRun {
                                                    project: Some(project), task: String::new(), practice: false
                                                });
                                            }
                                        }>
                                            <Sign icon=Icon::Team /> "New agent"
                                        </button>
                                    </Show>
                                </div>
                            </header>
                        })}
                        {facts}
                    </div>
                })}
        </article>
    }
}

/// The answers beside a question. The suggested one stands at the end, where it is found
/// without reading the others.
#[component]
fn Answers(place: Place, need: Need, all: bool) -> impl IntoView {
    let world = World::expect();
    if let Some(label) = flag::run_action(&need) {
        return Either::Left(view! {
            <button
                class="link w-answer"
                data-testid="short-offer"
                title=need.asks.clone()
                on:click=move |_| flag::show(world, place, &need)
            >
                {label}
            </button>
        });
    }
    let shown = if all { need.offers.len() } else { 1 };
    let offers: Vec<Offer> = need.offers.iter().take(shown).rev().cloned().collect();
    let last = offers.len().saturating_sub(1);
    let answers = offers.into_iter().enumerate().map(|(at, offer)| {
        let need = need.clone();
        let label = offer.label.clone();
        let press = move |_| {
            if offer.way_back {
                // The answer goes away with its question, and the focus stays in the card.
                focus::to_card(world, Some(place.key));
                world.run(offer.deed.clone());
            } else {
                // What can't be undone is decided where all of it can be read.
                flag::show(world, place, &need);
            }
        };
        view! {
            <button
                class="w-answer"
                class:primary=all && at == last
                class:link=!all || at != last
                data-testid="short-offer"
                title=offer.effect.clone()
                on:click=press
            >
                {label}
            </button>
        }
    });
    Either::Right(answers.collect_view())
}
