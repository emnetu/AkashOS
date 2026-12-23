//! The wall. A colour, the light falling on it, and the grain it is made of.

use leptos::prelude::*;

#[component]
pub fn Wall() -> impl IntoView {
    view! {
        <div class="wall" aria-hidden="true">
            <div class="wall-light"></div>
            <div class="wall-plaster"></div>
            <div class="wall-grain"></div>
        </div>
    }
}
