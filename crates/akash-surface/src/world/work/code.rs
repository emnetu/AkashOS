//! The files that are open in a project, one below the other. One of them shows its lines.

use leptos::{either::Either, prelude::*};

use super::{
    find::{FILE, FIND},
    lines::Lines,
    spot::{Refusal, quantity},
    start::Brief,
    state::{FIRST, File, State, Work},
    text::{Text, characters},
};

/// How many changed files show before the rest is counted.
const CHANGES: usize = 8;

#[component]
pub fn Code(work: Work) -> impl IntoView {
    let is_empty = Memo::new(move |_| work.current.get().is_none());
    view! {
        <div class="w-work" data-empty=move || is_empty.get().then_some("")>
            <Ways work />
            {move || {
                if is_empty.get() {
                    Either::Left(view! { <Brief work room=CHANGES /> })
                } else {
                    Either::Right(view! {
                        <div class="w-work-files">
                            <For each=move || work.files.get() key=|file| file.key let:file>
                                <Opened work file />
                            </For>
                        </div>
                    })
                }
            }}
        </div>
    }
}

/// How to get to a file, always in the same place.
#[component]
fn Ways(work: Work) -> impl IntoView {
    let is_empty = move || work.current.get().is_none().then_some("");
    let many = move || work.files.with(|files| files.len() > 1);
    view! {
        <nav class="w-work-ways" aria-label="Files">
            <Show when=many>
                <button class="link" on:click=move |_| work.turn(1)>
                    "Next file " <kbd>"F6"</kbd>
                </button>
            </Show>
            <button
                class="link"
                data-field=FIRST
                data-first=is_empty
                on:click=move |_| work.ask(FILE)
            >
                "Find a file " <kbd>"Ctrl P"</kbd>
            </button>
            <button class="link" on:click=move |_| work.ask(FIND)>
                "Find in files " <kbd>"Ctrl Shift F"</kbd>
            </button>
        </nav>
    }
}

#[component]
fn Opened(work: Work, file: File) -> impl IntoView {
    let path = file.path.get_value();
    let is_current = Memo::new(move |_| work.current.get() == Some(file));
    let refusal = Memo::new(move |_| match file.state.get() {
        State::Refused(refusal) => Some(refusal),
        State::Loading | State::Ready => None,
    });
    let long = move || {
        file.turn.track();
        (file.state.get() == State::Ready).then(|| {
            file.text.with_value(|text| match text.is_empty() {
                true => "Empty file".to_owned(),
                false => quantity(text.count(), "line"),
            })
        })
    };
    let name = {
        let path = path.clone();
        move || match is_current.get() {
            true => Either::Left(view! { <h4><code>{path.clone()}</code></h4> }),
            false => Either::Right(view! {
                <button data-field=file.field() on:click=move |_| work.turn_to(file)>
                    <code class="link">{path.clone()}</code>
                </button>
            }),
        }
    };
    view! {
        <article
            class="w-work-file"
            aria-label=path.clone()
            data-current=move || is_current.get().then_some("")
        >
            <header class="line">
                {name}
                <small>{long}</small>
                <button
                    class="link tail"
                    aria-label=format!("Close {path}")
                    on:click=move |_| work.close(file)
                >
                    "Close"
                </button>
            </header>
            <Show when=move || is_current.get()>
                {move || match refusal.get() {
                    Some(refusal) => Either::Left(view! { <Refused work file refusal /> }),
                    None => Either::Right(view! {
                        <Show when=move || file.gone.get()>
                            <p class="notice" role="status">
                                "This file isn't in the project any more. What you see is its last text."
                            </p>
                        </Show>
                        <Lines work file />
                        <Show when=move || file.state.get() == State::Loading>
                            <p class="w-work-opening">"Opening"</p>
                        </Show>
                        <footer class="line">
                            <button class="link" on:click=move |_| work.ask_line()>
                                {move || place(file)} " " <kbd>"Ctrl G"</kbd>
                            </button>
                        </footer>
                    }),
                }}
            </Show>
        </article>
    }
}

/// "Line 8, col 21".
fn place(file: File) -> String {
    file.turn.track();
    let head = file.span.get().head;
    let column = file
        .text
        .with_value(|text: &Text| characters(text.line(head.line), head.at));
    format!("Line {}, col {}", head.line + 1, column + 1)
}

/// Why a file doesn't show, and what can be done about it.
#[component]
fn Refused(work: Work, file: File, refusal: Refusal) -> impl IntoView {
    let (more, act) = match refusal.status {
        Some(403) => (
            Some("It would only show here. Nothing is sent to a model."),
            Some("Open it anyway"),
        ),
        Some(404 | 413 | 422) => (None, None),
        _ => (None, Some("Try again")),
    };
    let private = refusal.status == Some(403);
    let press = move |_| match private {
        true => work.open_anyway(file),
        false => work.try_again(file),
    };
    let find = act.is_none().then(|| file.field());
    view! {
        <div class="notice w-work-refused" role="alert">
            <p>{refusal.message}</p>
            {more.map(|more| view! { <p>{more}</p> })}
            <p class="line">
                {act.map(|act| view! {
                    <button class="secondary" data-first data-field=file.field() on:click=press>
                        {act}
                    </button>
                })}
                <button
                    class="link"
                    data-first=find.is_some().then_some("")
                    data-field=find
                    on:click=move |_| work.ask(FILE)
                >
                    "Find another file"
                </button>
            </p>
        </div>
    }
}
