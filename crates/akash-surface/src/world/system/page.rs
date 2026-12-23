//! What the pages of AkashOS itself have in common. There is one of each, beside where
//! someone is, and the key that shows it closes it again.

use leptos::{
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

use super::Body;
use crate::world::{
    areas, focus,
    state::{New, Thing, World},
};

/// What stays in sight above and below the line someone is at.
const AROUND: i32 = 40;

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

pub fn is_open(world: World, id: &str) -> bool {
    find(world, id).is_some()
}

/// Whether someone is at the page.
pub fn is_at(world: World, id: &str) -> bool {
    let at = world.at.get_untracked().thing;
    find(world, id).is_some_and(|thing| at == Some(thing.key))
}

/// Closes the page if someone is at it, and says whether they were.
pub fn close(world: World, id: &str) -> bool {
    let page = find(world, id).filter(|_| is_at(world, id));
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

/// Brings the line someone is at into sight, in a list that scrolls by itself.
pub fn reveal(lines: NodeRef<html::Div>) {
    let Some(lines) = lines.get_untracked() else {
        return;
    };
    let line = lines.query_selector("[aria-selected=true]").ok().flatten();
    let Some(line) = line.and_then(|line| line.dyn_into::<HtmlElement>().ok()) else {
        return;
    };
    let top = line.offset_top() - AROUND;
    let bottom = line.offset_top() + line.offset_height() + AROUND - lines.client_height();
    let now = lines.scroll_top();
    if top < now || bottom > now {
        lines.set_scroll_top(if top < now { top } else { bottom.min(top) });
    }
}

/// A button does what it says itself.
pub fn is_at_button(event: &KeyboardEvent) -> bool {
    let at = event.target().and_then(|at| at.dyn_into::<Element>().ok());
    at.is_some_and(|at| at.tag_name() == "BUTTON")
}
