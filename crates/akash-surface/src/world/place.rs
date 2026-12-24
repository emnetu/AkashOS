//! A place from near: what it says about itself, its things and what it needs from someone.
//! From far away it is a card on the sheet, see `far`.

use leptos::{either::Either, html, prelude::*};

use super::{
    answers, areas, flag,
    layout::GAP,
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
        let spot = place.spot.get();
        let room = world.room.get();
        let frame = room.frame(spot);
        let table = place.table.get();
        format!(
            "left:{}px;top:{}px;width:{}px;height:{}px;--head:{}px;--foot:{}px;--asks:{}px",
            frame.x,
            frame.y,
            frame.w,
            frame.h,
            table.head - GAP,
            place.foot(),
            room.asks_across(&table),
        )
    };
    let open = move || {
        world
            .loose
            .with(|loose| loose.iter().any(|thing| thing.place == Some(place.key)))
    };
    let empty = move || {
        !place.desk
            && world.sample_day.get().is_none()
            && place.things.with(Vec::is_empty)
            && !open()
    };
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
            <div
                class="w-head"
                node_ref=head
                data-desk=place.desk
                style:visibility=move || if world.has_heading(place) { "visible" } else { "hidden" }
            >
                <div class="w-heading">
                    <h2 class="w-name">
                        <Name place />
                    </h2>
                    {move || areas::ways(world, place)}
                </div>
                {move || {
                    if place.desk {
                        let kept = move || answers::on_desk(world, place);
                        Either::Left(view! { <p class="w-line">{kept}</p> })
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
