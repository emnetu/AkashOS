//! Answers that stand in the world again the next time.

use std::sync::Arc;

use akash_proto::{Placement, PlacementContent, ViewSpec};
use akash_space::Point;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Body, Here,
    parts::{Icon, Sign},
    room, said,
};
use crate::{
    live,
    world::{
        areas,
        state::{New, Place, World},
    },
};

/// What is kept here stands at a place of this world. The wall before it counted in its own
/// way, so what was pinned there goes to a clear spot at the desk.
const HERE: i32 = 0;

/// Puts everything that was kept back where it stood.
pub fn restore(world: World) {
    let kept = world
        .shell
        .kept
        .try_update_value(std::mem::take)
        .unwrap_or_default();
    for placement in kept {
        let Placement {
            x, y, z, content, ..
        } = placement;
        let PlacementContent::View { view } = content else {
            continue;
        };
        let corner = (z == HERE).then_some(Point { x, y });
        let height = room::tall(&view);
        let new = New {
            id: format!("kept-{}", view.id),
            title: said::title(&view),
            line: said::line(&view),
            body: areas::Body::Answer(world.lasting(|| Body::there(world, view))),
        };
        world.stand_again(new, corner, height);
    }
}

/// How many kept answers stand in a place.
pub fn kept_in(world: World, place: Place) -> usize {
    world.loose.with(|loose| {
        let here = loose.iter().filter(|it| it.place == Some(place.key));
        here.filter(|it| it.kept.get()).count()
    })
}

#[component]
pub fn Keep(view: Arc<ViewSpec>) -> impl IntoView {
    let Here { world, thing, .. } = Here::expect();
    let saving = StoredValue::new(false);
    let turn = move |_| {
        if saving.get_value() {
            return;
        }
        saving.set_value(true);
        let keep = !thing.kept.get_untracked();
        thing.kept.set(keep);
        let view = view.clone();
        spawn_local(async move {
            let done = if keep {
                let rect = world.rect(thing);
                let placement = Placement {
                    id: view.id.clone(),
                    x: rect.x,
                    y: rect.y,
                    width: rect.w,
                    z: HERE,
                    content: PlacementContent::View {
                        view: ViewSpec::clone(&view),
                    },
                };
                live::save(&placement).await
            } else {
                live::forget(&view.id).await
            };
            saving.try_set_value(false);
            match done {
                Ok(()) if keep => world.say("Kept. It stands here again next time.", None),
                Ok(()) => world.say("No longer kept. Esc closes it.", None),
                Err(error) => {
                    thing.kept.try_set(!keep);
                    world.trouble(error);
                }
            }
        });
    };
    let pressed = move || thing.kept.get().to_string();
    let word = move || if thing.kept.get() { "Kept" } else { "Keep" };
    view! {
        <button
            type="button"
            class="secondary w-answer-keep"
            data-testid="pin"
            aria-pressed=pressed
            on:click=turn
        >
            <Sign icon=Icon::Pin />
            {word}
        </button>
    }
}
