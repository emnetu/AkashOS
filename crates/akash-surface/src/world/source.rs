//! Where the world's places come from.
//!
//! With `#next/fixture` they are the sample. Otherwise they are what the service knows,
//! and how they stand is asked for again when the window comes back.

use std::collections::HashMap;

use akash_proto::{PlaceId, Spot, Viewpoint};
use akash_space::{Camera, Point};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    answers,
    layout::{self, CELL},
    sample,
    state::{At, NewPlace, Place, World},
};
use crate::live;

pub fn follow(world: World) {
    let booted = world.shell.booted;
    let begun = StoredValue::new(false);
    Effect::new(move |_| {
        if booted.get() && !begun.get_value() {
            begun.set_value(true);
            spawn_local(begin(world));
        }
    });
    if !world.sample {
        keep_view(world);
        // What happened meanwhile should be there when somebody looks again.
        let _ = window_event_listener(leptos::ev::focus, move |_| {
            if world.ready.get_untracked() {
                spawn_local(refresh(world));
            }
        });
    }
}

async fn begin(world: World) {
    let desk = layout::desk();
    if world.sample {
        match sample::read().await {
            Ok((now_ms, places)) => {
                world.shell.now_ms.set(now_ms);
                let spots = settle(world, std::iter::repeat_n(None, places.len()), desk);
                stand(world, desk, places.into_iter().zip(spots));
                answers::restore(world);
            }
            Err(error) => world.shell.connection.boot_error.set(Some(error)),
        }
        world.view.jump(world.camera_for(At::default()));
        world.ready.set(true);
        return;
    }
    let told = live::world().await.unwrap_or_else(|error| {
        world.trouble(error);
        akash_proto::World::default()
    });
    let spots = settle(world, told.places.iter().map(spot), desk);
    stand(world, desk, told.places.into_iter().map(new).zip(spots));
    answers::restore(world);
    match told.view {
        Some(Viewpoint { x, y, zoom }) => world.arrive(Camera { x, y, zoom }),
        None => world.view.jump(world.camera_for(At::default())),
    }
    world.ready.set(true);
}

fn spot(place: &akash_proto::Place) -> Option<Point> {
    place.spot.map(|Spot { x, y }| Point { x, y })
}

fn new(place: akash_proto::Place) -> NewPlace {
    NewPlace {
        id: place.id,
        name: place.name,
        project: place.project,
        standing: place.standing,
        things: Vec::new(),
    }
}

/// A spot for each, and whether it is a new one. What already stands somewhere stays.
fn settle(
    world: World,
    known: impl Iterator<Item = Option<Point>>,
    desk: Point,
) -> Vec<(Point, bool)> {
    let taken = world
        .places
        .with_untracked(|places| places.iter().map(|p| p.spot.get_untracked()).collect());
    let taken: Vec<Point> = std::iter::once(desk).chain::<Vec<_>>(taken).collect();
    let known: Vec<Option<Point>> = known.collect();
    let all: Vec<Option<Point>> = taken
        .iter()
        .copied()
        .map(Some)
        .chain(known.clone())
        .collect();
    layout::settle(&all, world.view.screen())
        .into_iter()
        .skip(taken.len())
        .zip(known)
        .map(|(spot, was)| (spot, was.is_none()))
        .collect()
}

/// Puts places into the world. The list is in the order one reads them, so the first nine
/// keep their numbers for as long as they stay where they are.
fn stand(world: World, desk: Point, new: impl Iterator<Item = (NewPlace, (Point, bool))>) {
    let mut places = world.places.get_untracked();
    if places.is_empty() {
        places.push(world.new_desk(desk));
    }
    for (new, (spot, is_new)) in new {
        if is_new && !world.sample {
            put(new.id.clone(), spot);
        }
        places.push(world.new_place(new, spot));
    }
    let order = |place: &Place| {
        let spot = place.spot.get_untracked();
        ((spot.y / CELL.h).floor(), spot.x)
    };
    places.sort_by(|a, b| {
        let (a, b) = (order(a), order(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    world.places.set(places);
}

/// Saves where a place stands. One that can't be saved gets the same spot next time.
pub fn put(place: PlaceId, spot: Point) {
    spawn_local(async move {
        let Point { x, y } = spot;
        if let Err(error) = live::put_place(&place, Spot { x, y }).await {
            leptos::logging::warn!("A place couldn't be saved: {error}");
        }
    });
}

/// Asks again how everything stands. Nothing moves, and nothing that is open closes.
pub async fn refresh(world: World) {
    let Ok(told) = live::world().await else {
        return;
    };
    let mut told: HashMap<PlaceId, akash_proto::Place> = told
        .places
        .into_iter()
        .map(|place| (place.id.clone(), place))
        .collect();
    for place in world.places.get_untracked() {
        let Some(now) = told.remove(&place.id.get_value()) else {
            continue;
        };
        if place.standing.with_untracked(|was| *was != now.standing) {
            place.standing.set(now.standing);
        }
        if place.name.with_untracked(|was| *was != now.name) {
            place.name.set(now.name);
        }
        if place.project.with_untracked(|was| *was != now.project) {
            place.project.set(now.project);
            if world.drawn.with_untracked(|drawn| drawn.contains(&place)) {
                world.furnish(place, world.things_in(place));
            }
        }
    }
    if !told.is_empty() {
        let more: Vec<akash_proto::Place> = told.into_values().collect();
        let desk = layout::desk();
        let spots = settle(world, more.iter().map(spot), desk);
        stand(world, desk, more.into_iter().map(new).zip(spots));
    }
}

/// Saves where someone looks once they have stayed there for a moment.
fn keep_view(world: World) {
    let rests = world.view.rests;
    let waiting = StoredValue::new(0_u32);
    Effect::new(move |_| {
        let rest = rests.get();
        if !world.ready.get_untracked() {
            return;
        }
        waiting.set_value(rest);
        set_timeout(
            move || {
                if waiting.get_value() == rest {
                    let Camera { x, y, zoom } = world.view.goal();
                    spawn_local(async move {
                        if let Err(error) = live::look_at(Viewpoint { x, y, zoom }).await {
                            leptos::logging::warn!("The view couldn't be saved: {error}");
                        }
                    });
                }
            },
            std::time::Duration::from_millis(900),
        );
    });
}
