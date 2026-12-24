//! The lines above and below the world: where someone is and the way out, what needs them,
//! the time, the field to ask in, and help.

use leptos::prelude::*;

use super::{
    agents, areas, ask, deeds, flag, help,
    icon::{Icon, Sign},
    keys::{self, Keys},
    place::Name,
    state::World,
    work,
};
use crate::canvas::cards::format::Clock;

#[component]
pub fn Top() -> impl IntoView {
    view! {
        <header class="w-rail">
            <Whereabouts />
            <flag::Mark />
            <div class="w-rail-end">
                <areas::Rail />
                <Now />
            </div>
        </header>
    }
}

#[component]
pub fn Bottom() -> impl IntoView {
    let world = World::expect();
    let sample = world
        .sample
        .then(|| view! { <span class="w-sample">"Sample projects"</span> });
    view! {
        <footer class="w-foot">
            <div class="w-foot-end">{sample} <areas::FootLeft /></div>
            <div class="w-foot-middle">
                <ask::Field />
                <deeds::Told />
                <agents::Messages />
                <work::Comment />
            </div>
            <div class="w-foot-end">
                <areas::FootRight />
                <button
                    aria-label="Keys"
                    aria-keyshortcuts=keys::spoken("?")
                    on:click=move |_| help::open(world)
                >
                    <Keys of="?" />
                </button>
            </div>
        </footer>
    }
}

#[component]
fn Whereabouts() -> impl IntoView {
    let world = World::expect();
    // Its own heading says it too, as long as that is in sight. Otherwise this leads there.
    let unseen = Memo::new(move |_| {
        world.view.rests.track();
        let place = world.place(world.at.get().place?)?;
        (world.near.get() && !untrack(|| world.sees_heading(place))).then_some(place)
    });
    let esc_leads_out = Memo::new(move |_| {
        world.view.rests.track();
        world.at.get().thing.is_none() && !world.trail.goes_back()
    });
    view! {
        <nav class="w-where" aria-label="Where you are">
            <Show
                when=move || world.inside.get()
                fallback=|| {
                    view! {
                        <span class="line">
                            <Sign icon=Icon::All />
                            "Everything"
                        </span>
                    }
                }
            >
                <button on:click=move |_| world.look_around()>
                    <Sign icon=Icon::All />
                    "Everything"
                    <Show when=move || esc_leads_out.get()>
                        <Keys of="Esc" />
                    </Show>
                </button>
            </Show>
            <Show when=move || world.sample_day.get().is_some()>
                <span class="w-sample-day" data-testid="sample-day">
                    <strong>"Sample day"</strong><br />
                    <span class="w-hint">"Close this window to leave."</span>
                </span>
            </Show>
            {move || {
                unseen
                    .get()
                    .map(|place| {
                        view! {
                            <span class="line w-here">
                                <Sign icon=Icon::Right />
                                <button on:click=move |_| world.visit(place)>
                                    <Name place />
                                </button>
                            </span>
                        }
                    })
            }}
        </nav>
    }
}

/// "Wed 08:58".
#[component]
fn Now() -> impl IntoView {
    let shell = World::expect().shell;
    let now = Memo::new(move |_| {
        let now_ms = shell.now_ms.get();
        let clock = Clock {
            now_ms,
            offset_min: shell.offset_min,
        };
        let day = &clock.weekday(now_ms)[..3];
        (now_ms > 0).then(|| format!("{day} \u{a0}{}", clock.exact(now_ms)))
    });
    view! { <time class="w-now">{move || now.get()}</time> }
}
