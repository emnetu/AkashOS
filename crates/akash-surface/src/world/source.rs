//! Where the world's places come from.
//!
//! With `#next/fixture` they are the sample. Otherwise they are what the service knows.
//! How they stand is asked for again when the window comes back.

use akash_proto::{PlaceId, SampleDay, Spot, Viewpoint};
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

pub fn follow(world: World, measured: ReadSignal<bool>) {
    let booted = world.shell.booted;
    let begun = StoredValue::new(false);
    Effect::new(move |_| {
        // A quick boot can beat the first resize notification. The initial
        // positions and the saved view both need the real size of the sky.
        if booted.get() && measured.get() && !begun.get_value() {
            begun.set_value(true);
            spawn_local(begin(world));
        }
    });
    if !world.sample {
        keep_view(world);
    }
    // What happened meanwhile should be there when somebody looks again.
    let _ = window_event_listener(leptos::ev::focus, move |_| {
        if world.ready.get_untracked() {
            spawn_local(refresh(world));
        }
    });
}

#[derive(Default)]
struct Told {
    sample: Option<SampleDay>,
    places: Vec<(NewPlace, Option<Point>)>,
    view: Option<Viewpoint>,
}

async fn ask(world: World) -> Result<Told, String> {
    if world.sample {
        let (now_ms, places) = sample::read().await?;
        world.shell.now_ms.set(now_ms);
        return Ok(Told {
            sample: None,
            places: places.into_iter().map(|place| (place, None)).collect(),
            view: None,
        });
    }
    let told = live::world().await?;
    let place = |place: akash_proto::Place| {
        let new = NewPlace {
            id: place.id,
            name: place.name,
            hint: place.hint,
            project: place.project,
            standing: place.standing,
            things: Vec::new(),
        };
        let spot = place.spot.map(|Spot { x, y }| Point { x, y });
        (new, spot.map(layout::found))
    };
    Ok(Told {
        sample: told.sample,
        places: told.places.into_iter().map(place).collect(),
        view: told.view,
    })
}

async fn begin(world: World) {
    let told = ask(world).await.unwrap_or_else(|error| {
        world.trouble(error);
        Told::default()
    });
    world.sample_day.set(told.sample);
    settle(world, told.places);
    answers::restore(world);
    match told.view {
        Some(Viewpoint { x, y, zoom }) => {
            let Point { x, y } = layout::found(Point { x, y });
            world.arrive(Camera { x, y, zoom });
        }
        None => world.view.jump(world.camera_for(At::default())),
    }
    world.ready.set(true);
}

/// Puts places into the world, each on its own spot or on one that is still clear. What
/// already stands somewhere stays. The list is in the order one reads them, so the first
/// nine keep their numbers for as long as they stay where they are.
fn settle(world: World, new: Vec<(NewPlace, Option<Point>)>) {
    let mut places = world.places.get_untracked();
    if places.is_empty() {
        places.push(world.new_desk(layout::desk()));
    }
    let taken = places.iter().map(|place| Some(place.spot.get_untracked()));
    let spots: Vec<Option<Point>> = taken.chain(new.iter().map(|(_, spot)| *spot)).collect();
    let spots = layout::settle(&spots, world.view.screen()).split_off(places.len());
    for ((new, was), spot) in new.into_iter().zip(spots) {
        if was.is_none() && !world.sample {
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
    world.far.rows.update(|rows| rows.follow(world));
}

/// Saves where a place stands. One that can't be saved gets the same spot next time.
pub fn put(place: PlaceId, spot: Point) {
    spawn_local(async move {
        let Point { x, y } = layout::kept(spot);
        if let Err(error) = live::put_place(&place, Spot { x, y }).await {
            leptos::logging::warn!("A place couldn't be saved: {error}");
        }
    });
}

/// Asks again how everything stands. Nothing moves, and nothing that is open closes.
pub async fn refresh(world: World) {
    let Ok(told) = ask(world).await else {
        return;
    };
    renew(world.sample_day, told.sample);
    let places = world.places.get_untracked();
    let mut more = Vec::new();
    for (now, spot) in told.places {
        let known = places
            .iter()
            .find(|place| place.id.with_value(|id| *id == now.id));
        let Some(place) = known else {
            more.push((now, spot));
            continue;
        };
        renew(place.standing, now.standing);
        renew(place.name, now.name);
        renew(place.hint, now.hint);
        if renew(place.project, now.project)
            && world.drawn.with_untracked(|drawn| drawn.contains(place))
        {
            world.furnish(*place, world.things_in(*place));
        }
    }
    if !more.is_empty() {
        settle(world, more);
    }
}

/// Only what is different is drawn again.
fn renew<T: PartialEq + Send + Sync + 'static>(signal: RwSignal<T>, now: T) -> bool {
    let other = signal.with_untracked(|was| *was != now);
    if other {
        signal.set(now);
    }
    other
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
                    let Point { x, y } = layout::kept(Point { x, y });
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
