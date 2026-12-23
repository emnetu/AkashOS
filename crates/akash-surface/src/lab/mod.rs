//! `#lab`: every card in every state, from made-up data. Not part of the product.

use leptos::prelude::*;

use crate::{field::Wall, light, shell::Shell};

#[component]
pub fn Lab() -> impl IntoView {
    let shell = Shell::new();
    provide_context(shell);
    light::follow(shell);
    view! { <Wall /> }
}
