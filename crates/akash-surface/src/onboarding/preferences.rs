use akash_proto::{Appearance, MotionPreference};
use leptos::prelude::*;

use super::{Connection, Feedback, Panel, Providers, plan};
use crate::light::THEMES;

#[component]
pub(super) fn Preferences(panel: Panel) -> impl IntoView {
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    Effect::new(move |_| {
        if let Some(el) = dialog.get()
            && !el.open()
            && el.show_modal().is_err()
        {
            panel.close();
            panel.shell.canvas.trouble(
                "Couldn't open preferences",
                "Close any open dialog and try again.".into(),
            );
        }
    });
    let confirm = move || plan::first_use(panel.shell);
    let close = move || {
        if confirm() {
            panel.acknowledge()
        } else {
            panel.close()
        }
    };
    view! {
        <dialog class="preferences" node_ref=dialog
            aria-label=move || if confirm() { "Using ChatGPT plan" } else { "Appearance and connections" }
            on:cancel=move |event: web_sys::Event| { event.prevent_default(); untrack(close); }>
            <Show when=confirm fallback=move || view! { <Choices panel /> }>
                {plan::confirmation(panel)}
            </Show>
        </dialog>
    }
}

#[component]
fn Choices(panel: Panel) -> impl IntoView {
    let settings = panel.shell.settings;
    view! {
        <div>
            <button class="close-preferences pen-link" on:click=move |_| panel.close()>"Done"</button>
            <Show when=move || panel.selected.get().is_none() fallback=move || view! { <Connection panel /> }>
                <h2 class="say" data-size="head">"The surface"</h2>
                <fieldset disabled=move || panel.busy.get()>
                    <legend>"Colour"</legend>
                    <div class="paints">
                        {THEMES.into_iter().map(|(value, label)| view! {
                            <button aria-pressed=move || settings.with(|s| s.theme == value).to_string()
                                title=label on:click=move |_| panel.change(|s| s.theme = value.into())>
                                <span class="paint" data-theme=value data-mode="light" aria-hidden="true">
                                    <span data-theme=value data-mode="dark"></span>
                                </span>
                                <span>{label}</span>
                            </button>
                        }).collect_view()}
                    </div>
                </fieldset>
                <fieldset disabled=move || panel.busy.get()>
                    <legend>"Light"</legend>
                    {[(Appearance::Auto, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")]
                        .into_iter().map(|(appearance, label)| view! {
                            <button aria-pressed=move || settings.with(|s| s.appearance == appearance).to_string()
                                on:click=move |_| panel.change(|s| s.appearance = appearance)>{label}</button>
                        }).collect_view()}
                </fieldset>
                <fieldset disabled=move || panel.busy.get()>
                    <legend>"Motion"</legend>
                    {[(MotionPreference::Auto, "System"), (MotionPreference::Full, "Full"), (MotionPreference::Calm, "Calm")]
                        .into_iter().map(|(motion, label)| view! {
                            <button aria-pressed=move || settings.with(|s| s.motion == motion).to_string()
                                on:click=move |_| panel.change(|s| s.motion = motion)>{label}</button>
                        }).collect_view()}
                </fieldset>
                <fieldset disabled=move || panel.busy.get()>
                    <legend>"Connections"</legend>
                    <Providers panel />
                    <plan::InUse />
                    <Show when=crate::live::preview>
                        <p class="small">"In this preview, pins and settings last until you reload."</p>
                    </Show>
                    <Show when=move || settings.with(|s| s.provider.is_some()) fallback=move || view! {
                        <p class="small">"Using sample data without a model."</p>
                    }>
                        <button class="small pen-link" on:click=move |_| panel.use_provider(None)>"Work without a model"</button>
                    </Show>
                </fieldset>
            </Show>
            <Feedback panel />
        </div>
    }
}
