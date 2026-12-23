//! Decides what is drawn for a view: short forms or contents, and which contents.
//!
//! It runs when a flight starts, in its middle, and when the view rests. Between those it
//! costs nothing, so moving stays a matter of one transform.

use akash_space::{Camera, Rect};
use leptos::prelude::*;

use super::{
    focus,
    layout::{NEAR, READABLE},
    state::{Thing, World},
};

pub fn follow(world: World) {
    let view = world.view;
    view.when_crossing(move |inside| {
        if inside {
            focus::came_near(world);
        } else {
            focus::went_far(world);
        }
    });
    view.when_left_between(move |closer| world.far.let_go(world, closer));
    Effect::new(move |_| {
        if let Some(thing) = world.at.get().thing {
            world.uncover(thing);
        }
    });
    // What a flight leads to is there before it starts.
    Effect::new(move |_| {
        let ahead = view.ahead.get();
        if ahead.zoom > NEAR {
            let eye = ahead.eye(view.screen());
            for place in world.places.get_untracked() {
                if world.frame(place).grown(-200.0).touches(&eye) {
                    world.draw_place(place);
                    world.see(place, true);
                }
            }
        }
    });
    Effect::new(move |_| {
        let camera = view.drawn.get();
        world.places.track();
        for place in world.drawn.get() {
            place.things.track();
        }
        world.loose.track();
        draw_for(world, camera);
    });
}

fn draw_for(world: World, camera: Camera) {
    let screen = world.view.screen();
    let eye = camera.eye(screen);
    let near = camera.zoom > NEAR;
    set(world.near, near);
    if !near {
        return;
    }
    let around = eye.grown(eye.w * 0.2);
    let drawn = world.drawn.get_untracked();
    for place in world.places.get_untracked() {
        let frame = world.frame(place);
        let in_sight = frame.touches(&around) || world.ground(place).touches(&around);
        if in_sight && !drawn.contains(&place) {
            world.slices.add(move || world.draw_place(place));
        }
        world.see(place, in_sight);
        if in_sight {
            for thing in place.things.get_untracked() {
                show(world, thing, camera, &around);
            }
        }
    }
    for thing in world.loose.get_untracked() {
        show(world, thing, camera, &around);
    }
}

fn show(world: World, thing: Thing, camera: Camera, around: &Rect) {
    let readable = camera.zoom * thing.slot.get_untracked().scale >= READABLE;
    let near = readable && world.rect(thing).touches(around);
    if near && !thing.filled.get_untracked() {
        world.slices.add(move || set(thing.filled, true));
    }
    let made = thing.filled.get_untracked();
    set(thing.near, near || (thing.loose && readable && made));
}

/// Nothing is drawn again for a value it already has.
fn set<T: PartialEq + Copy + Send + Sync + 'static>(signal: RwSignal<T>, to: T) {
    if signal.get_untracked() != to {
        signal.set(to);
    }
}
