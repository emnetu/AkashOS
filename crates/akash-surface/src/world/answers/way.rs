//! What leads on from an answer, and what its pieces share.

use akash_proto::{Ask, Deed, DrillTarget, Item, ItemAction, ItemId};
use leptos::prelude::*;

use super::{
    project,
    question::{Question, act},
};
use crate::{
    canvas::cards::format::{Clock, capital, typeset},
    world::{
        areas,
        state::{Thing, World},
    },
};

/// Where something in an answer leads.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    to: To,
    title: String,
}

#[derive(Debug, Clone, PartialEq)]
enum To {
    /// Another answer, which opens beside this one.
    Answer(DrillTarget),
    /// Something in the world: a line of code, a terminal, an agent's work.
    There(Deed),
}

impl Way {
    pub fn item(item: &Item) -> Self {
        Self::open(&item.id, &item.title)
    }

    pub fn open(id: &ItemId, title: &str) -> Self {
        Self {
            to: To::Answer(DrillTarget::from(id)),
            title: typeset(title),
        }
    }

    pub fn related(item: &Item) -> Self {
        Self {
            to: To::Answer(DrillTarget::Related {
                id: item.id.clone(),
            }),
            title: format!("What goes with {}", typeset(&item.title)),
        }
    }

    pub fn ask(request: &str) -> Self {
        Self {
            to: To::Answer(DrillTarget::Ask {
                request: request.to_owned(),
            }),
            title: capital(&typeset(request)),
        }
    }

    /// To what a record opens. There is none where this window can't show it yet.
    pub fn there(deed: &Deed) -> Option<Self> {
        areas::missing(deed).is_none().then(|| Self {
            to: To::There(deed.clone()),
            title: String::new(),
        })
    }

    /// What kind of way it is, and to which item, for whoever tests the window.
    pub fn named(&self) -> (&'static str, Option<String>) {
        match &self.to {
            To::Answer(DrillTarget::Item { id }) => ("item", Some(id.to_string())),
            To::Answer(DrillTarget::Related { id }) => ("related", Some(id.to_string())),
            To::Answer(DrillTarget::Ask { .. }) => ("ask", None),
            To::There(_) => ("there", None),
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
        let now = self.world.answers.now(item);
        now.unwrap_or_else(|| item.clone())
    }

    pub fn follow(&self, way: Way) {
        let Way { to, title } = way;
        let to = match to {
            To::Answer(to) => to,
            To::There(Deed::Find { .. } | Deed::OpenFile { .. } | Deed::Compare { .. })
                if project::unavailable(self.world) =>
            {
                return;
            }
            To::There(deed) => return self.world.run(deed),
        };
        let key = self.thing.key;
        let id = match &to {
            DrillTarget::Item { id } => format!("item-{id}"),
            DrillTarget::Related { id } => format!("with-{id}"),
            DrillTarget::Ask { request } => format!("ask-{key}-{request}"),
        };
        Question {
            id,
            title,
            asks: Ask::Drill { target: to }.into(),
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
