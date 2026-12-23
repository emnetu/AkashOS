//! What happened to an open file, said in a row below its lines.
//!
//! The row takes its room from the end of the lines, so the text never moves for a sentence.

use leptos::prelude::*;

use super::{
    draft::Undo,
    head::stay,
    state::{File, Work},
};

const GONE: &str = "This file isn't in the project any more. What you see is its last text. \
                    Saving writes it again.";

#[component]
pub fn Told(work: Work, file: File) -> impl IntoView {
    let note = Memo::new(move |_| {
        let note = file.draft.note.get();
        note.filter(|note| !note.text.is_empty())
    });
    let sentence = move || {
        let note = note.get()?;
        let undo = (note.undo == Some(Undo::Choice)).then(|| {
            let undo = move |_| work.take_back(file, Undo::Choice);
            view! {
                <button class="link" on:mousedown=stay on:click=undo>"Undo choice"</button>
            }
        });
        Some(view! { <p class="line">{note.text} {undo}</p> })
    };
    view! {
        <div class="w-work-told" role="status">
            <Show when=move || file.gone.get()>
                <p>{GONE}</p>
            </Show>
            {sentence}
        </div>
    }
}
