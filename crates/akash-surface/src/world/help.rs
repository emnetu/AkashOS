//! The page about keys. It stands beside the work like anything else that is opened.

use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas, keys,
    state::{New, Thing, World},
};

/// What the frame itself does with a key. Two spaces stand between two keys.
const KEYS: &[(&str, &str)] = &[
    ("Enter", "Go in, and on where you were"),
    ("Esc", "Go back"),
    ("1 – 9", "Go to a project"),
    ("0", "Look at everything, and back"),
    ("Arrows", "Go to what stands beside"),
    ("+  −", "Nearer and farther"),
    ("Space", "Hold it and drag to move everything"),
    ("Ctrl K", "Ask, or say what to do. Just typing works too"),
    (
        "Shift Enter",
        "While asking: what goes with the chosen thing",
    ),
    ("F8", "Go through what needs you"),
    ("Ctrl Z", "Undo what was just done"),
    ("Shift Esc", "Leave a terminal"),
    ("?", "Show and close this page"),
];
const PAGE: &str = "help";

#[derive(Clone, Copy)]
pub struct Body;

/// The key that shows the page closes it again.
pub fn turn(world: World) {
    let here = world.at.get_untracked().thing;
    match here.and_then(|key| world.thing(key)) {
        Some(thing) if thing.id.with_value(|id| id == PAGE) => world.close(thing),
        _ => world.trail.during_draft(world, || open(world)),
    }
}

pub fn open(world: World) {
    let page = New {
        id: PAGE.into(),
        title: "Keys".into(),
        line: "What every key does".into(),
        body: areas::Body::Help(Body),
    };
    world.open(page, None);
}

impl Body {
    pub fn size(&self) -> Size {
        Size { w: 440.0, h: 0.0 }
    }

    pub fn draw(self, world: World, _thing: Thing) -> AnyView {
        let line = |&(names, does): &(&'static str, &'static str)| {
            let names = names.split("  ").flat_map(keys::all);
            let names = names.map(|name| view! { <kbd>{name}</kbd> " " });
            view! {
                <dt>{names.collect_view()}</dt>
                <dd>{does}</dd>
            }
        };
        view! {
            <dl class="w-keys" data-field="keys" data-first tabindex="0" aria-label="Keys">
                {move || {
                    let sample_day = world.sample_day.get().is_some();
                    KEYS.iter()
                        .filter(|(key, _)| !sample_day || *key != "Shift Esc")
                        .chain(areas::keys(sample_day))
                        .map(line)
                        .collect_view()
                }}
            </dl>
        }
        .into_any()
    }
}
