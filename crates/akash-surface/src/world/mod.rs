//! One world you move through: every project has its place, and you go near what you want
//! to work on. Opened with `#next`, until it can do everything the wall can.
//!
//! | File | What it is about |
//! | --- | --- |
//! | `state.rs` | [`World`](state::World): what is where, and what the areas may call |
//! | `camera.rs`, `layout.rs`, `look.rs` | the view, where things stand, what is drawn for a view |
//! | `input.rs`, `focus.rs` | hands and keys, and coming back |
//! | `far/` | everything at once: one sheet with every project on it |
//! | `place.rs`, `thing.rs` | a project and a thing, from near |
//! | `ask/`, `answers.rs` | the asking field, and what comes of it |
//! | `deeds.rs`, `flag.rs` | doing something with a way back, and what needs the person |
//! | `help.rs` | the page about keys |
//! | `icon.rs` | the signs |
//! | `source.rs`, `stream.rs` | the service: how everything stands, and what changes by itself |
//! | `areas.rs` | the only file that knows the areas |
//! | `system/`, `agents/`, `work/` | the areas |

mod agents;
mod answers;
mod areas;
mod ask;
mod camera;
mod deeds;
mod far;
mod flag;
mod focus;
mod help;
mod icon;
mod input;
mod layout;
mod look;
mod measure;
mod place;
mod sample;
mod slices;
mod source;
mod state;
mod stream;
mod system;
mod thing;
mod work;

use akash_proto::Settings;
use akash_space::Camera;
use leptos::{html, prelude::*};

use crate::{light, live, shell::Shell};
use state::{At, World};

/// `sample` stands made-up projects in the world instead of the person's own.
#[component]
pub fn Next(sample: bool) -> impl IntoView {
    let shell = Shell::new();
    provide_context(shell);
    light::follow(shell);
    let world = World::new(shell, sample);
    provide_context(world);
    source::follow(world);
    look::follow(world);
    stream::follow(world);
    live::boot(shell);
    view! {
        <Show when=live::window_open fallback=live::Reopen>
            <Window />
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
fn Window() -> impl IntoView {
    let world = World::expect();
    let sky = NodeRef::<html::Div>::new();
    let layer = NodeRef::<html::Div>::new();
    measure::size(sky, move |size| world.fit(size));
    Effect::new(move |_| {
        if let (Some(sky), Some(layer)) = (sky.get(), layer.get()) {
            world.view.carry(layer.into());
            input::listen(world, sky.into());
        }
    });
    let error = world.shell.connection.boot_error;
    let size = move |of: fn(&Settings) -> u8| world.shell.settings.with(of).to_string();
    // In another size everything is laid out anew, also where someone is.
    Effect::new(move |was: Option<u8>| {
        let size = world.shell.settings.with(|settings| settings.text_size);
        if was.is_some_and(|was| was != size) {
            for place in world.drawn.get_untracked() {
                world.come(place);
            }
        }
        size
    });
    view! {
        <main
            class="w"
            data-testid="world"
            style=("--w-size", move || size(|settings| settings.text_size))
            style=("--w-code-size", move || size(|settings| settings.code_size))
            data-ready=move || world.ready.get()
            data-near=move || world.near.get()
            data-moving=move || world.view.moving.get()
        >
            <header class="w-rail">
                <Whereabouts />
                <flag::Mark />
                <div class="w-rail-end">
                    <areas::Rail />
                    {world
                        .sample
                        .then(|| view! { <span class="w-sample">"Sample projects"</span> })}
                </div>
            </header>
            <div class="w-sky" node_ref=sky>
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
                                        class="w-offer"
                                        on:click=move |_| live::boot(world.shell)
                                    >
                                        "Try again"
                                    </button>
                                </div>
                            }
                        })
                }}
            </div>
            <footer class="w-foot">
                <div class="w-foot-end">
                    <areas::FootLeft />
                </div>
                <div class="w-foot-middle">
                    <ask::Field />
                    <deeds::Told />
                </div>
                <div class="w-foot-end">
                    <areas::FootRight />
                </div>
            </footer>
        </main>
    }
}

/// The left end of the line at the top: where one is, and the way out.
#[component]
fn Whereabouts() -> impl IntoView {
    let world = World::expect();
    let count = move || {
        world
            .places
            .with(|places| places.iter().filter(|place| !place.desk).count())
    };
    let here = move || {
        let here = world.at.get().place?;
        let near = world.near.get();
        world
            .places
            .with(|places| places.iter().find(|place| place.key == here).copied())
            .filter(|_| near)
    };
    view! {
        <nav class="w-where" aria-label="Where you are">
            <button on:click=move |_| world.look_around()>
                {move || match count() {
                    0 => "No projects".to_owned(),
                    1 => "1 project".to_owned(),
                    n => format!("{n} projects"),
                }} <kbd>"0"</kbd>
            </button>
            {move || {
                here().map(|place| view! { <strong class="w-name"><place::Name place /></strong> })
            }}
        </nav>
    }
}

impl World {
    /// Begins where someone left off.
    fn arrive(&self, camera: Camera) {
        let middle = akash_space::Point {
            x: camera.x,
            y: camera.y,
        };
        let here = self.places.with_untracked(|places| {
            places
                .iter()
                .find(|place| {
                    layout::cell(place.spot.get_untracked())
                        .holds(&akash_space::Rect::new(middle.x, middle.y, 0.0, 0.0))
                })
                .copied()
        });
        match here.filter(|_| camera.zoom > layout::NEAR) {
            Some(place) => {
                self.draw_place(place);
                self.at.set(At {
                    place: Some(place.key),
                    thing: None,
                });
                self.view.jump(camera);
            }
            // The window may have another size now, so everything is framed anew.
            None => self.view.jump(self.camera_for(At::default())),
        }
    }
}
