//! A box that ticks something off, and takes it back the same way.

use leptos::prelude::*;

/// It shows what is saved, so it turns once the service has it.
#[component]
pub fn Tick(
    /// What gets done: "Pack for Tokyo".
    #[prop(into)]
    of: String,
    #[prop(into)] done: Signal<bool>,
    /// Called with what it should be.
    #[prop(into)]
    turn: Callback<bool>,
    /// Said next to the box where it stands alone.
    #[prop(optional)]
    word: Option<&'static str>,
) -> impl IntoView {
    // Whoever says what they see has to be understood, so the word comes first.
    let label = match word {
        Some(word) => format!("{word}: {of}"),
        None => of,
    };
    view! {
        <button
            type="button"
            class="check"
            role="checkbox"
            aria-checked=move || done.get().to_string()
            aria-label=label
            on:click=move |_| turn.run(!done.get_untracked())
        >
            <svg viewBox="0 0 18 18" aria-hidden="true">
                <path d="M4.7 9.4 7.7 12.4 13.3 5.9" pathLength="1" />
            </svg>
            {word}
        </button>
    }
}
