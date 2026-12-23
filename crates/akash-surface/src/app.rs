//! The layers of the surface, back to front.

use leptos::prelude::*;

use crate::{
    canvas::CanvasLayer,
    field::Wall,
    launcher::Launcher,
    light, live,
    onboarding::{Onboarding, plan::ReturnPage},
    shell::Shell,
    swarm::Swarm,
};

#[component]
pub fn App() -> impl IntoView {
    let shell = Shell::new();
    provide_context(shell);
    light::follow(shell);

    let returned = match window().location().hash().as_deref() {
        Ok("#connected") => Some(true),
        Ok("#connection-failed") => Some(false),
        _ => None,
    };
    if returned.is_none() {
        live::boot(shell);
    }
    view! {
        <Wall />
        <Swarm />
        {match returned {
            Some(connected) => view! { <ReturnPage connected /> }.into_any(),
            None => view! {
                <Show when=live::window_open fallback=live::Reopen>
                    <CanvasLayer /> <Launcher /> <Onboarding />
                </Show>
            }.into_any(),
        }}
    }
}
