//! A place from far away, and the same place from near.
//!
//! From far away it is a name, a sentence and, if it needs someone, the answer. All of
//! them lie on one sheet that is laid out in screen pixels, so their text has its proper
//! size however far away it is.

use leptos::{either::Either, html, prelude::*};

use super::{
    flag, layout,
    layout::{CELL, FRAME, GAP, NEAR},
    measure,
    state::{Place, World},
    thing::ThingFrame,
};

/// What a place is called. Where another one has the same name, it says where it lies.
#[component]
pub fn Name(place: Place) -> impl IntoView {
    let hint = move || {
        let hint = place.hint.get()?;
        Some(view! { <small class="w-hint">" in "{hint}</small> })
    };
    view! {
        <span>{move || place.name.get()}</span>
        {hint}
    }
}

/// Every place in its short form.
#[component]
pub fn Cards() -> impl IntoView {
    let world = World::expect();
    let view = world.view;
    // The sheet is laid out for the zoom at which the view will rest.
    let zoom = Memo::new(move |was: Option<&f64>| {
        let ahead = view.ahead.get().zoom;
        let drawn = view.drawn.get().zoom;
        let resting = if view.moving.get_untracked() {
            ahead
        } else {
            drawn
        };
        if resting <= NEAR {
            resting
        } else {
            was.copied().unwrap_or(ahead.min(NEAR))
        }
    });
    let size = move || match CELL.w * zoom.get() {
        wide if wide < 230.0 => "s",
        wide if wide < 420.0 => "m",
        _ => "l",
    };
    let style = move || {
        let zoom = zoom.get();
        format!(
            "--z:{zoom:.6};--cw:{:.2}px;--ch:{:.2}px;transform:scale({:.6})",
            CELL.w * zoom,
            CELL.h * zoom,
            1.0 / zoom,
        )
    };
    view! {
        <div
            class="w-far"
            role="list"
            aria-label="Projects"
            data-size=size
            style=style
            inert=move || world.inside.get()
        >
            <For each=move || world.places.get() key=|place| place.key let:place>
                <Card place />
            </For>
        </div>
    }
}

#[component]
fn Card(place: Place) -> impl IntoView {
    let world = World::expect();
    let spot = move || {
        let spot = place.spot.get();
        format!("--x:{};--y:{}", spot.x, spot.y)
    };
    let chosen = move || world.at.get().place == Some(place.key);
    let pace = move || place.standing.with(|standing| flag::pace(standing.pace));
    let line = move || {
        if place.desk {
            let kept = place.things.with(Vec::len);
            match kept {
                0 => "Answers you keep stand here.".to_owned(),
                1 => "One answer you kept".to_owned(),
                n => format!("{n} answers you kept"),
            }
        } else {
            place.standing.with(|standing| standing.line.clone())
        }
    };
    let number = move || {
        let at = world.places.with(|places| {
            places
                .iter()
                .filter(|place| !place.desk)
                .position(|other| *other == place)
        });
        at.filter(|at| *at < 9)
            .map(|at| view! { <kbd aria-hidden="true">{at + 1}</kbd> })
    };
    view! {
        <article
            class="w-card"
            role="listitem"
            id=format!("card-{}", place.key)
            data-testid="place-card"
            data-id=place.id.get_value().0
            data-pace=pace
            data-chosen=chosen
            data-needs=move || place.standing.with(|standing| !standing.needs.is_empty())
            style=spot
        >
            <button class="w-card-go" on:click=move |_| world.go(place)>
                <strong class="w-name">
                    <Name place />
                    {number}
                </strong>
                <span class="w-line">{line}</span>
            </button>
            <flag::ShortNeeds place />
        </article>
    }
}

/// The place itself. It is made when somebody comes near, and then it stays.
#[component]
pub fn Ground(place: Place) -> impl IntoView {
    let world = World::expect();
    let (head, needs) = (NodeRef::<html::Div>::new(), NodeRef::<html::Div>::new());
    measure::size(head, move |size| {
        world.takes(place, |takes| takes.head = size.h);
    });
    measure::size(needs, move |size| {
        world.takes(place, |takes| takes.needs = size.h);
    });
    let style = move || {
        let corner = layout::corner(place.spot.get());
        format!(
            "left:{}px;top:{}px;width:{}px;height:{}px;--head:{}px;--foot:{}px",
            corner.x,
            corner.y,
            FRAME.w,
            FRAME.h,
            place.table.with(|table| table.head) - GAP,
            place.foot(),
        )
    };
    let open = move || {
        world
            .loose
            .with(|loose| loose.iter().any(|thing| thing.place == Some(place.key)))
    };
    let empty = move || !place.desk && place.things.with(Vec::is_empty) && !open();
    view! {
        <section
            class="w-place"
            id=format!("place-{}", place.key)
            tabindex="-1"
            data-testid="place"
            data-id=place.id.get_value().0
            data-sight=move || place.in_sight.get()
            data-pace=move || place.standing.with(|standing| flag::pace(standing.pace))
            aria-label=move || place.called()
            style=style
        >
            <div class="w-head" node_ref=head>
                <h2 class="w-name">
                    <Name place />
                </h2>
                {move || {
                    if place.desk {
                        Either::Left(view! { <p class="w-line">"Answers you keep stand here."</p> })
                    } else {
                        Either::Right(view! { <flag::Standing place /> })
                    }
                }}
                <Show when=empty>
                    <p class="w-empty">
                        "Its folder isn't open in this window, so there are no files to show."
                    </p>
                </Show>
            </div>
            <div class="w-needs" node_ref=needs>
                <flag::Questions place />
            </div>
            <For each=move || place.things.get() key=|thing| thing.key let:thing>
                <ThingFrame thing />
            </For>
        </section>
    }
}
