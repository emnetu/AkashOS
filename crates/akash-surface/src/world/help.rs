//! The page about keys. It stands beside the work like anything else that is opened.

use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas,
    state::{New, Thing, World},
};

/// What the frame itself does with a key.
const KEYS: &[(&str, &str)] = &[
    ("Enter", "Go in, and on where you were"),
    ("Esc", "Go back"),
    ("1 – 9", "Go to a project"),
    ("0", "Look at everything, and back"),
    ("Arrows", "Go to what stands beside"),
    ("+  −", "Nearer and farther"),
    ("Space", "Hold it and drag to move everything"),
    ("Ctrl K", "Ask, or say what to do. Just typing works too"),
    ("F8", "Go through what needs you"),
    ("Alt Z", "Undo what was just done"),
    ("Shift Esc", "Leave a terminal"),
    ("F1  ?", "Show and close this page"),
];
const PAGE: &str = "help";

#[derive(Clone, Copy)]
pub struct Body;

/// The key that shows the page closes it again.
pub fn turn(world: World) {
    let here = world.at.get_untracked().thing;
    match here.and_then(|key| world.thing(key)) {
        Some(thing) if thing.id.with_value(|id| id == PAGE) => world.close(thing),
        _ => open(world),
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

    pub fn draw(self, _world: World, _thing: Thing) -> AnyView {
        let line = |&(key, does): &(&'static str, &'static str)| {
            view! {
                <dt>
                    <kbd>{key}</kbd>
                </dt>
                <dd>{does}</dd>
            }
        };
        view! {
            <dl class="w-keys" data-field="keys" data-first tabindex="0" aria-label="Keys">
                {KEYS.iter().chain(areas::keys()).map(line).collect_view()}
            </dl>
        }
        .into_any()
    }
}
