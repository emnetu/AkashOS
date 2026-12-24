//! The files that are open in a project, one below the other. One of them shows its lines.

use leptos::{either::Either, html, prelude::*};
use wasm_bindgen::JsCast;

use super::{
    areas,
    clash::Choice,
    draft::Standing,
    find::{FILE, FIND},
    first::First,
    head::{Head, stay},
    lines::Lines,
    pull::page::Page,
    spot::Refusal,
    state::{File, State, Work},
    text::{Text, characters},
    told::Told,
};

#[component]
pub fn Code(work: Work) -> impl IntoView {
    let day = move || work.area.world.sample_day.get().is_some();
    let has_file = Memo::new(move |_| !day() && work.current.with(Option::is_some));
    let is_empty = Memo::new(move |_| day() || work.is_empty());
    let has_pulls = move || is_empty.get() && work.pulls.which.with(Option::is_some);
    let node = NodeRef::<html::Div>::new();
    // The frame around the files looks different then. `:has()` could say so too, but it
    // looks at every row that comes or goes.
    Effect::new(move |_| {
        let shows = if is_empty.get() { "project" } else { "files" };
        let frame = node.get().and_then(|node| node.closest(".w-full").ok()?);
        if let Some(frame) = frame.and_then(|frame| frame.dyn_into::<web_sys::HtmlElement>().ok()) {
            let _ = frame.set_attribute("data-work", shows);
            // A project can be wider than the window. Let the review's own
            // container query see just the usable width, even at reading zoom.
            if day() {
                let width = format!("{}px", work.review_width());
                let _ = frame.style().set_property("max-width", &width);
            } else {
                let _ = frame.style().remove_property("max-width");
            }
        }
    });
    view! {
        <div
            node_ref=node
            class="w-work"
            data-empty=move || is_empty.get().then_some("")
            data-pulls=move || has_pulls().then_some("")
            on:keydown=move |event: web_sys::KeyboardEvent| {
                if !event.default_prevented() && !event.is_composing()
                    && event.key() == "Escape" && untrack(|| work.review_alone()) {
                    event.prevent_default();
                    work.back_to_pulls();
                    return;
                }
                work.area.needed.leads(work, &event);
                work.hears_yes(&event);
            }
        >
            <Show when=move || is_empty.get()>
                <First work />
            </Show>
            <Show when=move || has_file.get()>
                <div class="w-work-files">
                    <For each=move || work.files.get() key=|file| file.key let:file>
                        <Opened work file />
                    </For>
                </div>
                <footer class="line">
                    {move || {
                        let file = work.current.get()?;
                        let is_there = file.state.get() == State::Ready;
                        is_there.then(|| view! { <Position work file /> })
                    }}
                    <Ways work />
                </footer>
            </Show>
            <Show when=move || !day() && work.reading.open.get()>
                {work.thing().map(|thing| work.reading.draw(work.area.world, thing))}
            </Show>
            <For
                each=move || work.pulls.open.get().filter(|_| !day()).map(|open| open.number)
                key=|number| *number
                let:number
            >
                <Page work number />
            </For>
            <Show when=move || !day()>
                <super::page::Address work />
            </Show>
        </div>
    }
}

/// How to get to another file: below the code, or in the line with the project's name
/// while no file is open.
#[component]
pub fn Ways(work: Work) -> impl IntoView {
    let onward = Memo::new(move |_| work.onward());
    view! {
        <nav class="w-work-ways" aria-label="Files">
            <Show when=move || onward.get().is_some()>
                <button class="link" on:mousedown=stay on:click=move |_| { work.turn(1); }>
                    {move || onward.get()} <kbd>"F6"</kbd>
                </button>
            </Show>
            <button class="link" on:mousedown=stay on:click=move |_| work.ask(FILE)>
                "Find a file " <kbd>"Ctrl P"</kbd>
            </button>
            <super::page::Way work />
            <button class="link" on:mousedown=stay on:click=move |_| work.ask(FIND)>
                "Find in files " <kbd>"Ctrl Shift F"</kbd>
            </button>
            <areas::StartWay place=work.place />
        </nav>
    }
}

#[component]
fn Opened(work: Work, file: File) -> impl IntoView {
    let is_current = Memo::new(move |_| work.current.get() == Some(file));
    let refusal = Memo::new(move |_| match file.state.get() {
        State::Refused(refusal) => Some(refusal),
        State::Loading | State::Ready => None,
    });
    let is_blank = Memo::new(move |_| {
        file.turn.track();
        file.draft.edits.track();
        file.state.get() == State::Ready
            && file.draft.standing.get() == Standing::Saved
            && file.text.with_value(Text::is_empty)
    });
    view! {
        <article
            class="w-work-file"
            aria-label=file.path.get_value()
            data-current=move || is_current.get().then_some("")
            // The browser would move rows about, or leave for a file that was dropped.
            on:dragstart=|event| event.prevent_default()
            on:dragover=|event| event.prevent_default()
            on:drop=|event| event.prevent_default()
        >
            <Head work file current=is_current />
            <Show when=move || is_current.get()>
                {move || match refusal.get() {
                    Some(refusal) => Either::Left(view! { <Refused work file refusal /> }),
                    None => Either::Right(view! {
                        <Lines work file />
                        <Told work file />
                        <Choice work file />
                        <Show when=move || file.state.get() == State::Loading>
                            <p class="w-work-opening w-work-late">"Opening"</p>
                        </Show>
                        <Show when=move || is_blank.get()>
                            <p class="source w-work-blank">"Type to start a draft."</p>
                        </Show>
                    }),
                }}
            </Show>
        </article>
    }
}

/// "Line 8, col 21", and the way to another line.
#[component]
fn Position(work: Work, file: File) -> impl IntoView {
    view! {
        <button class="link" on:mousedown=stay on:click=move |_| work.ask_line()>
            {move || place(file)} " " <kbd>"Ctrl G"</kbd>
        </button>
    }
}

fn place(file: File) -> String {
    file.turn.track();
    file.draft.edits.track();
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
