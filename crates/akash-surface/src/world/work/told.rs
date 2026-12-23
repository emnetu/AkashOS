//! What happened to an open file, said in a row below its lines.
//!
//! The row takes its room from the end of the lines, so the text never moves for a sentence.

use leptos::prelude::*;

use super::{
    back::Returned,
    head::stay,
    state::{File, Work},
};

const GONE: &str = "This file isn't in the project any more. What you see is its last text. \
                    Saving writes it again.";

#[component]
pub fn Told(work: Work, file: File) -> impl IntoView {
    let sentence = move || {
        let note = file.draft.note.get()?;
        let undo = note.is_choice.then(|| {
            let undo = move |_| {
                file.undo_choice();
                work.go_on(file);
            };
            view! {
                <button class="link" on:mousedown=stay on:click=undo>"Undo choice"</button>
            }
        });
        Some(view! { <p class="line">{note.text} {undo}</p> })
    };
    view! {
        <div class="w-work-told" role="status">
            <Returned work file />
            <Show when=move || file.gone.get()>
                <p>{GONE}</p>
            </Show>
            {sentence}
        </div>
    }
}
