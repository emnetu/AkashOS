//! The layers of the surface, back to front.

use leptos::prelude::*;

use crate::{
    canvas::CanvasLayer, field::Wall, launcher::Launcher, light, live, onboarding::Onboarding,
    shell::Shell,
};

#[component]
pub fn App() -> impl IntoView {
    let shell = Shell::new();
    provide_context(shell);
    light::follow(shell);
    live::boot(shell);

    view! {
        <Wall />
        <CanvasLayer />
        <Launcher />
        <Onboarding />
    }
}
