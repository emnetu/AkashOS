//! The bar of an open file: its name, whether it is saved, and what can be done with it.

use akash_proto::Deed;
use leptos::{either::Either, prelude::*};
use web_sys::MouseEvent;

use super::{
    draft::{Standing, Undo},
    state::{File, State, Work},
};

/// A button pressed with the mouse leaves the caret in the lines, so that going back finds it.
pub fn stay(event: MouseEvent) {
    event.prevent_default();
}

#[component]
pub fn Head(work: Work, file: File, current: Memo<bool>) -> impl IntoView {
    let path = file.path.get_value();
    let name = {
        let path = path.clone();
        move || match current.get() {
            true => Either::Left(view! { <h3><code>{path.clone()}</code></h3> }),
            false => Either::Right(view! {
                <button
                    data-field=format!("turn-{}", file.key)
                    on:mousedown=stay
                    on:click=move |_| work.turn_to(file)
                >
                    <code class="link">{path.clone()}</code>
                </button>
            }),
        }
    };
    let said = Memo::new(move |_| said(file, current.get()));
    let waits = move || {
        let told = file.draft.note.with(Option::is_some) && current.get();
        file.draft.standing.get() == Standing::Two && !told
    };
    view! {
        <header class="line">
            {name}
            <small>{move || file.long()}</small>
            <p class="w-work-said" class:needs=waits role="status">{said}</p>
            <span class="line tail">
                <Show when=move || current.get()>
                    <Acts work file />
                    <button
                        class="link"
                        on:mousedown=stay
                        on:click=move |_| work.area.world.escape()
                    >
                        "Back " <kbd>"Esc"</kbd>
                    </button>
                </Show>
                <button
                    class="link"
                    aria-label=format!("Close {path}")
                    data-field=format!("close-{}", file.key)
                    on:mousedown=stay
                    on:click=move |_| work.close(file)
                >
                    "Close"
                </button>
            </span>
        </header>
    }
}

/// What just happened to the file, or else how it stands. The files below only say what
/// isn't saved.
fn said(file: File, is_current: bool) -> String {
    let draft = file.draft;
    let note = draft.note.with(|note| Some(note.as_ref()?.text.clone()));
    if let Some(note) = note.filter(|_| is_current) {
        return note;
    }
    let is_there = file.state.get() == State::Ready && !file.gone.get();
    match draft.standing.get() {
        Standing::Two => "Two versions",
        Standing::Draft => "Draft · not saved",
        Standing::Saved if is_current && is_there => "Saved",
        Standing::Saved => "",
    }
    .to_owned()
}

#[component]
fn Acts(work: Work, file: File) -> impl IntoView {
    let draft = file.draft;
    let undo = Memo::new(move |_| draft.note.with(|note| note.as_ref()?.undo.clone()));
    let undo = move || {
        let undo = undo.get()?;
        let label = match undo {
            Undo::Save(_) => "Undo save",
            Undo::Choice => "Undo choice",
        };
        Some(view! {
            <button
                class="link"
                on:mousedown=stay
                on:click=move |_| work.take_back(file, undo.clone())
            >
                {label}
            </button>
        })
    };
    let compare = move |_| {
        if let Some(project) = work.project() {
            let path = Some(file.path.get_value());
            work.area.world.run(Deed::Compare { project, path });
        }
    };
    let save = move || {
        let label = match draft.standing.get() {
            Standing::Saved if file.gone.get() => "Save again ",
            Standing::Saved => return None,
            Standing::Draft => "Save ",
            Standing::Two => "Choose ",
        };
        Some(view! {
            <button class="link" on:mousedown=stay on:click=move |_| work.save()>
                {label} <kbd>"Ctrl S"</kbd>
            </button>
        })
    };
    view! {
        <Show when=move || file.state.get() == State::Ready>
            {undo}
            <Show when=move || work.start.has_commits()>
                <button class="link" on:mousedown=stay on:click=compare>"Compare"</button>
            </Show>
            {save}
        </Show>
    }
}
