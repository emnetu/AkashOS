//! "Delete", for whoever shows one whole item: the way into the bin, and back out of it.

use akash_proto::{Deed, ItemId};
use leptos::prelude::*;
use web_sys::MouseEvent;

use super::{gone, past};
use crate::{canvas::cards::format::Clock, world::state::World};

/// Deletes the item. Once it is in the bin, this says until when it's kept and puts it back.
#[component]
pub fn Deletion(id: ItemId) -> impl IntoView {
    let world = World::expect();
    let gone = gone(world);
    let id = StoredValue::new(id);
    let deletion = Memo::new(move |_| gone.with(|gone| id.with_value(|id| gone.get(id).cloned())));
    let is_gone = Memo::new(move |_| deletion.with(Option::is_some));
    let press = move |event: MouseEvent| {
        // The second half of a double click would take back what the first one did.
        if event.detail() > 1 {
            return;
        }
        let id = id.get_value();
        world.run(match is_gone.get_untracked() {
            true => Deed::BringBack { id },
            false => Deed::Delete { id },
        });
    };
    let kept = move || {
        let clock = Clock {
            now_ms: world.shell.now_ms.get(),
            offset_min: world.shell.offset_min,
        };
        let state = deletion.with(|change| past::state(change.as_ref()?, &clock));
        state.map(|state| view! { <span>"Deleted. " {state}</span> })
    };
    view! {
        {kept}
        // One button for both, so the caret stays where it is.
        <button
            type="button"
            class="link"
            data-testid="delete"
            on:click=press
            on:keydown=move |event| {
                if event.repeat() && event.key() != "Tab" {
                    event.prevent_default();
                }
            }
        >
            {move || if is_gone.get() { "Put it back" } else { "Delete" }}
        </button>
    }
}
