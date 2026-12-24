//! One world you move through: every project has its place, and you go near what you want
//! to work on. Opened with `#next`, until it can do everything the wall can.
//!
//! | File | What it is about |
//! | --- | --- |
//! | `state.rs` | [`World`](state::World): what is where, and what the areas may call |
//! | `camera.rs`, `layout.rs`, `look.rs` | the view, where things stand, what is drawn for a view |
//! | `input.rs`, `focus.rs`, `seen.rs` | hands and keys, and coming back, also in another window |
//! | `far/` | everything at once: one sheet with every project on it |
//! | `place.rs`, `thing.rs` | a project and a thing, from near |
//! | `ask/`, `answers/` | the asking field, and what comes of it |
//! | `deeds.rs`, `flag.rs` | doing something with a way back, and what needs the person |
//! | `help.rs` | the page about keys |
//! | `icon.rs` | the signs |
//! | `paints.rs` | every kind of paint, prepared while nobody waits |
//! | `source.rs`, `stream.rs` | the service: how everything stands, and what changes by itself |
//! | `areas.rs` | the only file that knows the areas |
//! | `system/`, `agents/`, `work/`, `memory/` | the areas |

mod agents;
mod answers;
mod areas;
mod ask;
mod camera;
mod deeds;
mod far;
mod flag;
mod focus;
mod hand;
mod help;
mod icon;
mod input;
mod keys;
mod layout;
mod look;
mod measure;
mod memory;
mod paints;
mod place;
mod rail;
mod sample;
mod seen;
mod slices;
mod source;
mod state;
mod stream;
mod system;
mod thing;
mod work;

use akash_proto::Settings;
use leptos::{html, prelude::*};

use crate::{light, live, shell::Shell};
use state::World;

/// `sample` stands made-up projects in the world instead of the person's own.
#[component]
pub fn Next(sample: bool) -> impl IntoView {
    let shell = Shell::new();
    provide_context(shell);
    light::follow(shell);
    let world = World::new(shell, sample);
    provide_context(world);
    let measured = RwSignal::new(false);
    source::follow(world, measured.read_only());
    look::follow(world);
    stream::follow(world);
    memory::listen(world);
    paints::prepare(world);
    live::boot(shell);
    view! {
        <Show when=live::window_open fallback=live::Reopen>
            <Window measured />
        </Show>
    }
}

/// Until there is one surface only, the address decides which one a window shows.
pub fn reload_when_chosen() {
    let chosen = || {
        let hash = window().location().hash().unwrap_or_default();
        hash.starts_with("#next").then_some(hash)
    };
    let was = chosen();
    let _ = window_event_listener(leptos::ev::hashchange, move |_| {
        if chosen() != was {
            let _ = window().location().reload();
        }
    });
}

#[component]
fn Window(measured: RwSignal<bool>) -> impl IntoView {
    let world = World::expect();
    let sky = NodeRef::<html::Div>::new();
    let layer = NodeRef::<html::Div>::new();
    measure::size(sky, move |size| {
        world.fit(size);
        if !measured.get_untracked() && size.w >= 1.0 && size.h >= 1.0 {
            measured.set(true);
        }
    });
    Effect::new(move |_| {
        if let (Some(sky), Some(layer)) = (sky.get(), layer.get()) {
            world.view.carry(layer.into());
            input::listen(world, sky.into());
        }
    });
    let error = world.shell.connection.boot_error;
    let size = move |of: fn(&Settings) -> u8| world.shell.settings.with(of).to_string();
    // In another size everything is laid out anew, also where someone is. A column of code
    // is wider with larger letters, and a heading is higher once it has been drawn.
    let sizes = |settings: &Settings| (settings.text_size, settings.code_size);
    Effect::new(move |was: Option<(u8, u8)>| {
        let size = world.shell.settings.with(sizes);
        if was.is_some_and(|was| was != size) {
            world.measure_again();
            world.fit(world.view.screen());
        }
        size
    });
    view! {
        <main
            class="w"
            data-testid="world"
            style=("--w-size", move || size(|settings| settings.text_size))
            style=("--w-code-size", move || size(|settings| settings.code_size))
            style=("--beside", move || format!("{}px", world.room.with(|room| room.margin().w)))
            data-ready=move || world.ready.get()
            data-near=move || world.near.get()
            data-moving=move || world.view.moving.get()
        >
            <answers::Prepared />
            <rail::Top />
            <div class="w-sky" node_ref=sky
                style=("--w-sky-height", move || {
                    world.sample_day.get().map(|_| format!("{}px", world.view.sky.get().h))
                })
            >
                <div
                    class="w-world"
                    node_ref=layer
                    style=("--k", move || format!("{:.5}", 1.0 / world.view.drawn.get().zoom))
                >
                    <far::Everything />
                    <div class="w-near" inert=move || !world.inside.get()>
                        <For
                            each=move || world.drawn.get()
                            key=|place| place.key
                            children=move |place| view! { <place::Ground place /> }
                        />
                        <For
                            each=move || world.loose.get()
                            key=|thing| thing.key
                            children=move |thing| view! { <thing::ThingFrame thing /> }
                        />
                    </div>
                </div>
                {move || {
                    error
                        .get()
                        .map(|error| {
                            view! {
                                <div class="w-trouble" role="alert">
                                    <p>{error}</p>
                                    <button
                                        class="primary"
                                        on:click=move |_| live::boot(world.shell)
                                    >
                                        "Try again"
                                    </button>
                                </div>
                            }
                        })
                }}
            </div>
            <rail::Bottom />
        </main>
    }
}
