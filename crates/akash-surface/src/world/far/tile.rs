//! The card of one project on the sheet.

use akash_proto::{Need, Offer, Pace};
use leptos::{either::Either, prelude::*};

use super::super::{
    areas, flag, focus,
    icon::{Icon, Sign},
    place::Name,
    state::{Key, Place, World},
};
use super::activity::Activity;

/// What needs someone, once for the whole sheet.
pub type Needs = Memo<Vec<(Need, Key)>>;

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

/// When only so many share the window, `among` says so, and there is room for what goes on
/// in this one. With one or two of them, all answers are there. Elsewhere it is the suggested
/// one, and the others stand in the project itself.
#[component]
pub fn Card(
    place: Place,
    needs: Needs,
    #[prop(optional)] among: Option<Memo<usize>>,
) -> impl IntoView {
    let world = World::expect();
    let all = move || among.is_some_and(|count| count.get() < 3);
    let room = Signal::derive(move || match among.map(|count| count.get()) {
        Some(0 | 1) => 8,
        Some(2) => 5,
        _ => 3,
    });
    let need = Memo::new(move |_| {
        needs.with(|needs| {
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
    let line = Memo::new(move |_| match need.get() {
        Some(need) => need.asks,
        None if place.desk => match place.things.with(Vec::len) {
            1 => "One answer you kept".to_owned(),
            n => format!("{n} answers you kept"),
        },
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
    // The desk is only there while something lies on it.
    let bare =
        move || place.desk && place.things.with(Vec::is_empty) && looks.get() == Looks::Quiet;
    view! {
        <article
            class="w-card"
            role="listitem"
            id=format!("card-{}", place.key)
            data-testid="place-card"
            data-id=place.id.get_value().0
            data-looks=move || looks.get().name()
            data-chosen=move || world.at.get().place == Some(place.key)
            hidden=bare
        >
            <div class="w-tile">
                <button
                    class="project-row w-way-in"
                    class:quiet=move || looks.get() == Looks::Quiet
                    on:click=move |_| world.go(place)
                >
                    {move || {
                        sign().map(|icon| view! { <span class="w-marker"><Sign icon /></span> })
                    }}
                    <span class="w-words">
                        <b class="project-name">
                            <Name place />
                            {number}
                        </b>
                        <small title=move || line.get()>{move || line.get()}</small>
                    </span>
                    {move || {
                        (looks.get() == Looks::Working).then(|| view! { <Activity seed=place.key /> })
                    }}
                </button>
                {move || {
                    need.get()
                        .map(|need| {
                            view! { <div class="w-answers"><Answers place need all=all() /></div> }
                        })
                }}
            </div>
            {among
                .and_then(|_| areas::brief(world, place, room))
                .map(|facts| view! { <div class="w-nearby">{facts}</div> })}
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
