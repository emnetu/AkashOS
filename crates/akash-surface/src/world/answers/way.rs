//! What leads on from an answer, and what its pieces share.

use akash_proto::{Ask, DrillTarget, Item, ItemAction};
use leptos::prelude::*;

use super::question::{Question, act};
use crate::{
    canvas::cards::format::{Clock, capital, typeset},
    world::state::{Thing, World},
};
/// Where something in an answer leads. It opens beside the answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    to: DrillTarget,
    title: String,
}

impl Way {
    pub fn item(item: &Item) -> Self {
        Self {
            to: DrillTarget::from(&item.id),
            title: typeset(&item.title),
        }
    }

    pub fn related(item: &Item) -> Self {
        Self {
            to: DrillTarget::Related {
                id: item.id.clone(),
            },
            title: format!("What goes with {}", typeset(&item.title)),
        }
    }

    pub fn ask(request: &str) -> Self {
        Self {
            to: DrillTarget::Ask {
                request: request.to_owned(),
            },
            title: capital(&typeset(request)),
        }
    }

    /// What kind of way it is, and to which item, for whoever tests the window.
    pub fn named(&self) -> (&'static str, Option<String>) {
        match &self.to {
            DrillTarget::Item { id } => ("item", Some(id.to_string())),
            DrillTarget::Related { id } => ("related", Some(id.to_string())),
            DrillTarget::Ask { .. } => ("ask", None),
        }
    }
}

/// What the pieces of an answer share.
#[derive(Clone, Copy)]
pub struct Here {
    pub world: World,
    pub thing: Thing,
    pub clock: Signal<Clock>,
}

impl Here {
    pub fn expect() -> Self {
        expect_context()
    }

    /// An item as it is now. It may have changed since the answer was made.
    pub fn now(&self, item: &Item) -> Item {
        let changed = self.world.answers.latest.with(|latest| {
            let latest = latest.get(&item.id)?;
            (latest.updated_ms >= item.updated_ms).then(|| latest.clone())
        });
        changed.unwrap_or_else(|| item.clone())
    }

    pub fn follow(&self, way: Way) {
        let Way { to, title } = way;
        let key = self.thing.key;
        let id = match &to {
            DrillTarget::Item { id } => format!("item-{id}"),
            DrillTarget::Related { id } => format!("with-{id}"),
            DrillTarget::Ask { request } => format!("ask-{key}-{request}"),
        };
        Question {
            id,
            title,
            ask: Ask::Drill { target: to },
            about: Some(key),
            place: None,
        }
        .put(self.world);
    }

    pub fn act(&self, item: &Item, action: ItemAction) {
        act(self.world, item.id.clone(), action);
    }
}

/// What leads on in an answer.
#[component]
pub fn Drill(
    way: Way,
    #[prop(default = "link")] class: &'static str,
    /// What it says without the words around it.
    #[prop(optional, into)]
    label: Option<String>,
    children: Children,
) -> impl IntoView {
    let here = Here::expect();
    let (kind, target) = way.named();
    view! {
        <button
            type="button"
            class=class
            data-testid="drill"
            data-to=kind
            data-item-id=target
            aria-label=label
            on:click=move |_| here.follow(way.clone())
        >
            {children()}
        </button>
    }
}
