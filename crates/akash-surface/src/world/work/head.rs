//! The bar of an open file: its name, whether it is saved, and what can be done with it.

use akash_proto::Deed;
use leptos::{either::Either, prelude::*};
use web_sys::MouseEvent;

use super::{
    super::keys::Keys,
    draft::Standing,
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
            true => Either::Left(view! {
                <h3 class="w-work-path" aria-label=path.clone()>{parts(&path)}</h3>
            }),
            false => Either::Right(view! {
                <button
                    class="w-work-path link"
                    aria-label=path.clone()
                    data-field=format!("turn-{}", file.key)
                    on:mousedown=stay
                    on:click=move |_| work.turn_to(file)
                >
                    {parts(&path)}
                </button>
            }),
        }
    };
    let said = Memo::new(move |_| said(file, current.get()));
    let waits = move || file.draft.standing.get() == Standing::Two;
    view! {
        <header class="line">
            {name}
            <small>{move || file.long()}</small>
            <small class="w-work-said" class:needs=waits role="status">{said}</small>
            <span class="line tail">
                <Show when=move || current.get()>
                    <Acts work file />
                    <button
                        class="link"
                        on:mousedown=stay
                        on:click=move |_| work.area.world.escape()
                    >
                        "Back "
                        <Show when=move || !work.area.needed.is_next(work)>
                            <Keys of="Esc" />
                        </Show>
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

/// The folder gives way where there is little room, and the name of the file stays.
pub fn parts(path: &str) -> impl IntoView + use<> {
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    let (folder, name) = path.split_at(name);
    view! { <code>{folder.to_owned()}</code> <code>{name.to_owned()}</code> }
}

/// How the file stands. The files below only say what isn't saved.
fn said(file: File, is_current: bool) -> &'static str {
    let is_there = file.state.get() == State::Ready && !file.gone.get();
    match file.draft.standing.get() {
        Standing::Two => "Two versions",
        Standing::Draft => "Draft · not saved",
        Standing::Saved if is_current && is_there => "Saved",
        Standing::Saved => "",
    }
}

#[component]
fn Acts(work: Work, file: File) -> impl IntoView {
    let draft = file.draft;
    let last_save = Memo::new(move |_| file.last_save());
    let undo = move || {
        let revision = last_save.get()?;
        Some(view! {
            <button
                class="link"
                on:mousedown=stay
                on:click=move |_| work.take_back(file, revision.clone())
            >
                "Undo save"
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
        let press = move |_| {
            work.save();
            work.go_on(file);
        };
        Some(view! {
            <button class="link" on:mousedown=stay on:click=press>
                {label} <kbd>"Ctrl S"</kbd>
            </button>
        })
    };
    // What isn't saved yet has something to be compared with even without a commit.
    let can_compare =
        move || work.start.has_commits() || file.draft.standing.get() != Standing::Saved;
    view! {
        <Show when=move || file.state.get() == State::Ready>
            {undo}
            <Show when=can_compare>
                <button class="link" on:mousedown=stay on:click=compare>"Compare"</button>
            </Show>
            {save}
        </Show>
    }
}
