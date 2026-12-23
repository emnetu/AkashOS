//! What the pages of AkashOS itself have in common. There is one of each, beside where
//! someone is, and the key that shows it closes it again.

use leptos::{
    prelude::*,
    task::{spawn_local, tick},
};

use super::Body;
use crate::world::{
    areas, focus,
    state::{New, Thing, World},
};

/// Opens a page, and brings it here if it stands in another place.
pub fn open(world: World, id: &str, title: &str, line: &str, body: Body) {
    let here = world.here().map(|place| place.key);
    if let Some(elsewhere) = find(world, id).filter(|thing| thing.place != here) {
        world.close(elsewhere);
    }
    let new = New {
        id: id.into(),
        title: title.into(),
        line: line.into(),
        body: areas::Body::System(body),
    };
    refocus(world, world.open(new, None));
}

/// Closes the page if someone is at it, and says whether they were.
pub fn close(world: World, id: &str) -> bool {
    let at = world.at.get_untracked().thing;
    let page = find(world, id).filter(|thing| at == Some(thing.key));
    if let Some(page) = page {
        world.close(page);
    }
    page.is_some()
}

fn find(world: World, id: &str) -> Option<Thing> {
    let is_it = |thing: &&Thing| thing.id.with_value(|known| known == id);
    world
        .loose
        .with_untracked(|loose| loose.iter().find(is_it).copied())
}

/// The caret goes to what a page has open now, once that is drawn.
pub fn refocus(world: World, thing: Thing) {
    spawn_local(async move {
        tick().await;
        if world.at.get_untracked().thing == Some(thing.key) && !world.asking.is_open() {
            thing.last.set_value(None);
            focus::into(world, thing);
        }
    });
}
