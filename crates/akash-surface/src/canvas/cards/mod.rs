//! The pieces a view is made of. Each kind has its own format, so a wall of them
//! never turns into a stack of equal boxes.

use std::collections::HashMap;

use akash_proto::{Card, CardKind, DrillTarget, Item, ItemAction, ItemId};
use leptos::{html, prelude::*};

use crate::motion::Rect;

mod email;
pub mod format;
mod ground;

use format::Clock;
use ground::Ground;

/// What every card on the wall shares.
#[derive(Clone, Copy)]
pub struct Desk {
    pub clock: Signal<Clock>,
    pub open: Callback<(DrillTarget, Rect)>,
    #[allow(dead_code)]
    pub act: Callback<(ItemId, ItemAction)>,
    /// Items changed since their view was made, so every view agrees.
    pub latest: RwSignal<HashMap<ItemId, Item>>,
}

impl Desk {
    pub fn expect() -> Self {
        expect_context::<Self>()
    }

    pub fn now(&self, item: &Item) -> Item {
        self.latest
            .with(|latest| latest.get(&item.id).cloned())
            .unwrap_or_else(|| item.clone())
    }
}

#[component]
pub fn CardView(card: Card) -> impl IntoView {
    let kind = card.kind;
    let name = format!("{kind:?}").to_lowercase();
    let variant = card.variant.clone();
    let emphasis = format!("{:?}", card.emphasis).to_lowercase();
    view! {
        <article
            class="card"
            data-testid="card"
            data-kind=name
            data-variant=variant
            data-emphasis=emphasis
        >
            {match kind {
                CardKind::Email => email::draw(card).into_any(),
                _ => ().into_any(),
            }}
        </article>
    }
}

/// The way from a piece to what is behind it.
#[component]
pub fn Drill(to: DrillTarget, class: &'static str, children: Children) -> impl IntoView {
    let desk = Desk::expect();
    let node = NodeRef::<html::Button>::new();
    let open = move |_| {
        if let Some(button) = node.get_untracked() {
            desk.open.run((to.clone(), Rect::of(&button)));
        }
    };
    view! {
        <button type="button" class=class data-testid="drill" node_ref=node on:click=open>
            {children()}
        </button>
    }
}

/// A corner turned down, the way you mark a page you have to come back to.
#[component]
pub fn Turned(why: &'static str) -> impl IntoView {
    view! {
        <span class="turned">
            <i aria-hidden="true"></i>
            <span class="unseen">{why}</span>
        </span>
    }
}
