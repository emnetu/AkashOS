//! The browser prepares each way of painting when it first needs it, and everything on the
//! screen waits: a quarter of a second for the surface that an answer's main piece stands on.
//! One is painted in the corner of the window at the start, so nobody waits for it with the
//! first answer.

use leptos::prelude::*;

#[component]
pub fn Prepared() -> impl IntoView {
    view! { <i class="plane w-answer-prepared" aria-hidden="true"></i> }
}
