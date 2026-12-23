//! The asking field. It is always there, and every letter typed outside a text goes into it.

pub mod words;

use leptos::{html, prelude::*};
use web_sys::FocusOptions;

use super::{focus::Why, state::World};

#[derive(Clone, Copy)]
pub struct Asking {
    pub text: RwSignal<String>,
    open: RwSignal<bool>,
    field: NodeRef<html::Input>,
}

impl Asking {
    pub fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            open: RwSignal::new(false),
            field: NodeRef::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.get_untracked()
    }

    /// The caret is in the field when this returns, so the letter that led here goes into
    /// it.
    pub fn open(&self, world: World) {
        if !self.is_open() {
            world.trail.interrupt(world, Why::Asked);
            self.open.set(true);
        }
        world.trail.taken();
        if let Some(field) = self.field.get_untracked() {
            let options = FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = field.focus_with_options(&options);
        }
    }

    pub fn close(&self) {
        self.text.set(String::new());
        self.open.set(false);
    }
}

#[component]
pub fn Field() -> impl IntoView {
    let world = World::expect();
    let asking = world.asking;
    view! {
        <div class="w-ask" data-open=move || asking.open.get()>
            <input
                node_ref=asking.field
                type="text"
                data-testid="ask"
                aria-label="Ask AkashOS"
                placeholder="Ask, or say what to do"
                autocomplete="off"
                spellcheck="false"
                maxlength=akash_cards::MAX_REQUEST
                prop:value=move || asking.text.get()
                on:pointerdown=move |_| asking.open(world)
                on:focus=move |_| asking.open(world)
                on:input=move |event| asking.text.set(event_target_value(&event))
            />
            <kbd>"Ctrl K"</kbd>
        </div>
    }
}
