//! Like What changed, a field and a list that scrolls by itself. The sentences live
//! only in this page, not in the world's short forms or in a saved answer. While memory
//! is off, opening the page asks for consent. Export stays available without turning memory on.

use std::sync::Arc;

use akash_proto::{
    ConfirmGuess, Deed, Forget, Memory, MemoryQuery, MemorySource, MemoryStatus, Offer, Remembered,
};
use leptos::{
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use serde::{Serialize, de::DeserializeOwned};
use web_sys::AbortController;

use super::{Book, Draft, Filter, Pending, TITLE, Transfer, files, paused, place};
use crate::{
    canvas::cards::format::Clock,
    live,
    world::{
        deeds::Offers,
        focus, keys,
        state::{Thing, World},
    },
};

pub(super) type Reading<T> = ReadSignal<Option<Result<Arc<T>, String>>>;

#[component]
pub fn SettingLine() -> impl IntoView {
    let world = World::expect();
    (!world.sample).then(|| {
        let book = Book::of(world);
        let status: Reading<MemoryStatus> =
            read(book, "/api/memory/status", || serde_json::json!({}));
        let focused = RwSignal::new(false);
        let sentence = move || match status.get() {
            None => "Checking memory…".to_owned(),
            Some(Ok(state)) => match (state.enabled, state.automatic) {
                (true, true) => "AkashOS also remembers useful things you type.".into(),
                (true, false) => "AkashOS remembers only when you ask.".into(),
                (false, _) if paused(&state) => "Memory is paused.".into(),
                _ => "Memory is off.".into(),
            },
            Some(Err(message)) => message,
        };
        view! {
            <section class="w-system-group" aria-label="Memory">
                <h4>"Memory"</h4>
                <div class="w-system-row">
                    <p class="w-system-sentence">
                        <button
                            class="link word"
                            title=TITLE
                            on:focus=move |_| focused.set(true)
                            on:blur=move |_| focused.set(false)
                            on:click=move |_| book.open(Filter::default(), None)
                        >
                            {sentence}
                        </button>
                        <Show when=move || focused.get()>
                            <keys::Keys of="Enter" attr:class="w-system-key" />
                        </Show>
                    </p>
                </div>
            </section>
        }
    })
}

/// A new search, a change or closing the page supersedes the old reply.
fn read<T: DeserializeOwned + Send + Sync + 'static, Q: Serialize + 'static>(
    book: Book,
    path: &'static str,
    query: impl Fn() -> Q + 'static,
) -> Reading<T> {
    let (answer, show) = signal(None);
    Effect::new(move |_| {
        book.changes.track();
        let question = query();
        let Ok(controller) = AbortController::new() else {
            show.set(Some(Err("The browser couldn't start the request.".into())));
            return;
        };
        let signal = controller.signal();
        let stop = StoredValue::new_local(controller);
        on_cleanup(move || stop.with_value(AbortController::abort));
        show.set(None);
        spawn_local(async move {
            let result = live::post(path, &question, Some(&signal)).await;
            if !signal.aborted() {
                show.try_set(Some(result.map(Arc::new).map_err(|error| error.message)));
            }
        });
    });
    answer
}

pub(super) fn draw(book: Book, thing: Thing) -> AnyView {
    let world = book.world;
    let status: Reading<MemoryStatus> = read(book, "/api/memory/status", || serde_json::json!({}));
    // While it's read again, what was known holds.
    let is_off = Memo::new(move |before: Option<&Option<bool>>| match status.get() {
        Some(Ok(state)) => Some(!state.enabled && !paused(&state)),
        Some(Err(_)) => Some(false),
        None => before.copied().flatten(),
    });
    // What an answer was given is looked for here even then.
    let is_cited = Memo::new(move |_| book.filter.with(|filter| !filter.cited.is_empty()));
    Effect::new(move |_| {
        book.pending.track();
        is_off.track();
        refocus(world, thing);
    });
    on_cleanup(move || {
        if book.page().is_none_or(|page| page.key == thing.key) {
            book.pending.set(None);
            book.filter.set(Filter::default());
        }
    });
    view! {
        <div class="w-system-changes">
            {move || match (book.pending.get(), is_off.get()) {
                (Some(Pending::Consent(draft)), _) => consent(book, thing, Some(draft)),
                (Some(Pending::Preview(file)), _) => files::review(book, file),
                (_, None) => looking(),
                // Only a press on Export requests the download.
                // A fresh store has neither a list to search nor anything to resume.
                (Some(Pending::Focus(Transfer::Export)), Some(true)) => view! {
                    <p class="w-system-note">"Memory is off."</p>
                    {files::controls(book, Some(Transfer::Export), status)}
                }.into_any(),
                (Some(Pending::Focus(Transfer::Import)), Some(true)) => {
                    consent(book, thing, Some(Draft::default()))
                }
                (None, Some(true)) if !is_cited.get() => consent(book, thing, None),
                (Some(Pending::Focus(first)), _) => list(book, thing, status, Some(first)),
                (None, _) => list(book, thing, status, None),
            }}
        </div>
    }
    .into_any()
}

/// The caret goes to what the page has open now, once that is drawn.
fn refocus(world: World, thing: Thing) {
    spawn_local(async move {
        tick().await;
        if world.at.get_untracked().thing == Some(thing.key) && !world.asking.is_open() {
            thing.last.set_value(None);
            focus::into(world, thing);
        }
    });
}

fn looking() -> AnyView {
    view! { <p class="w-system-note" role="status">"Looking…"</p> }.into_any()
}

/// The question before memory is turned on: with a sentence to remember, for a file, or by itself.
fn consent(book: Book, thing: Thing, draft: Option<Draft>) -> AnyView {
    let world = book.world;
    let resume = draft.as_ref().and_then(|draft| draft.resume);
    let first = resume.is_none();
    let has_fact = draft.as_ref().map(|draft| draft.fact.is_some());
    let question = match (has_fact, first) {
        (None, _) => "Memory is off. Turn it on?",
        (Some(true), true) => "Turn on memory and remember this?",
        (Some(true), false) => "Resume memory and remember this?",
        (Some(false), true) => "Turn on memory to import a file?",
        (Some(false), false) => "Resume memory to import a file?",
    };
    let yes = match (has_fact, first) {
        (_, true) => "Only when I say so",
        (Some(true), false) => "Resume and remember",
        (_, false) => "Resume memory",
    };
    let has_draft = draft.is_some();
    let about = draft.map(|draft| match draft.fact {
        Some(fact) => view! {
            <p dir="auto" style:overflow-wrap="anywhere">{fact.sentence}</p>
            <small>{move || place(world, &fact.scope)}</small>
        }
        .into_any(),
        None => view! {
            <p>"Then choose Import to pick a file. You can review it before saving anything."</p>
        }
        .into_any(),
    });
    view! {
        <div class="w-system-lines">
            <section class="w-system-row" aria-labelledby="remember-question">
                <strong id="remember-question">{question}</strong>
                {about}
                <p class="w-system-beside">
                    "AkashOS keeps your words, the date and the project encrypted on this computer. Nothing "
                    "leaves it unless you use a connected AI, which may see relevant memories when it answers."
                </p>
                {(resume != Some(false)).then(|| view! {
                    <p class="w-system-beside">
                        "With automatic memory, AkashOS also saves useful things you type as guesses without "
                        "asking each time. After a pause, your connected AI may see short lines you typed "
                        "to help choose what to keep."
                    </p>
                })}
                <p class="w-system-beside">
                    "You can undo a save, correct or forget a memory, or pause memory."
                </p>
                <div class="w-system-filters">
                    {first.then(|| view! {
                        <button
                            class="secondary"
                            disabled=move || book.saving.get()
                            on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                            on:click=move |_| book.enable(true)
                        >
                            "Remember automatically"
                        </button>
                    })}
                    <button
                        data-first=has_draft
                        class="primary"
                        disabled=move || book.saving.get()
                        on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                        on:click=move |_| book.enable(false)
                    >
                        {yes}
                    </button>
                    {has_draft.then(|| view! {
                        <button class="link" disabled=move || book.saving.get() on:click=move |_| world.close(thing)>
                            "Not now"
                        </button>
                    })}
                </div>
            </section>
        </div>
    }
    .into_any()
}

fn list(
    book: Book,
    thing: Thing,
    status: Reading<MemoryStatus>,
    first: Option<Transfer>,
) -> AnyView {
    let rows: Reading<Vec<Memory>> = read(book, "/api/memory/search", move || MemoryQuery {
        words: book.filter.with(|filter| filter.words.clone()),
        scope: None,
    });
    // Without any memory there is nothing to narrow down. While they're read again, what was
    // known holds.
    let has_field = Memo::new(move |before: Option<&bool>| match rows.get() {
        Some(Ok(rows)) => {
            !rows.is_empty() || book.filter.with(|filter| *filter != Filter::default())
        }
        Some(Err(_)) => true,
        None => before.copied().unwrap_or(true),
    });
    Effect::new(move |before: Option<bool>| {
        let now = has_field.get();
        if before.is_some_and(|before| before != now) {
            refocus(book.world, thing);
        }
        now
    });
    let reset = move |_| book.filter.set(Filter::default());
    let typing = StoredValue::new(false);
    Effect::new(move |_| {
        book.changes.track();
        typing.set_value(false);
    });
    let reading = move || {
        let (Some(status), Some(rows)) = (status.get(), rows.get()) else {
            return looking();
        };
        match (status, rows) {
            (Ok(status), Ok(rows)) => {
                let filter = book.filter.get();
                let matches = rows
                    .iter()
                    .filter(|m| filter.cited.is_empty() || filter.cited.contains(&m.id));
                let lines = matches
                    .map(|m| row(book, m, status.enabled))
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    let nothing = if !filter.cited.is_empty() {
                        "The memories for that answer are no longer here."
                    } else if !filter.words.trim().is_empty() {
                        "No memories match those words."
                    } else {
                        "Nothing remembered yet. Type “remember this” and a sentence in the asking field."
                    };
                    return view! { <p class="w-system-note" role="status">{nothing}</p> }
                        .into_any();
                }
                lines.into_any()
            }
            (Err(message), _) | (_, Err(message)) => view! {
                <p class="w-system-note" role="alert">
                    {message} " "
                    <button class="link" on:click=move |_| book.changed()>"Try again"</button>
                </p>
            }
            .into_any(),
        }
    };
    view! {
        <Show when=move || has_field.get()>
            <input
                class="field"
                data-first=first.is_none()
                data-field="memories"
                type="text"
                autocomplete="off"
                spellcheck="false"
                aria-label="Search memories"
                placeholder="Type to narrow this down"
                maxlength=akash_cards::MAX_REQUEST
                prop:value=move || book.filter.with(|filter| filter.words.clone())
                on:input=move |event| {
                    typing.set_value(true);
                    book.filter.set(Filter {
                        words: event_target_value(&event),
                        ..Filter::default()
                    });
                }
                on:keydown=move |event| {
                    if !typing.get_value() && keys::pressed("Ctrl Z", &event) {
                        event.prevent_default();
                        if !event.repeat() {
                            book.world.undo();
                        }
                    }
                }
            />
        </Show>
        <div class="w-system-filters">
            {move || {
                let state = status.get()?.ok()?;
                let enabled = state.enabled;
                let automatic = state.automatic;
                Some(view! {
                    <button
                        class="secondary"
                        disabled=move || book.saving.get()
                        on:click=move |_| book.consent(!enabled, automatic, None)
                    >
                        {if enabled { "Pause memory" } else { "Resume memory" }}
                    </button>
                    <small>{match (enabled, automatic) {
                        (true, true) => "Automatic memory is on.",
                        (true, false) => "Only when you ask.",
                        (false, _) => "Paused. Nothing is saved or used.",
                    }}</small>
                })
            }}
            <Show when=move || book.filter.with(|f| !f.words.is_empty() || !f.cited.is_empty())>
                <button class="link" on:click=reset>"Show all memories"</button>
            </Show>
        </div>
        {files::controls(book, first, status)}
        <div class="w-system-lines" aria-label="Memories">
            {reading}
            {move || {
                let state = status.get()?.ok()?;
                let offer = state.offer.as_ref()?;
                (book.filter.get() == Filter::default()
                    && matches!(offer.deed, Deed::ForgetMemories { target: Forget::All, .. }))
                    .then(|| view! { <Offers offers=vec![offer.clone()] /> })
            }}
        </div>
    }
    .into_any()
}

fn origin(source: &MemorySource) -> &'static str {
    match source {
        MemorySource::RememberThis => "You asked me to remember this",
        MemorySource::Correction => "You corrected this",
        MemorySource::Noticed { .. } => "A guess from your words",
        MemorySource::ConfirmedGuess => "You confirmed this",
        MemorySource::Import { guessed: true } => "A guess from a file",
        MemorySource::Import { guessed: false } => "From a file",
    }
}

#[derive(Clone)]
enum Action {
    Read,
    Correct,
    Forget(Offer),
}

fn row(book: Book, memory: &Memory, enabled: bool) -> AnyView {
    let world = book.world;
    let clock = Clock {
        now_ms: world.shell.now_ms.get_untracked(),
        offset_min: world.shell.offset_min,
    };
    let (date, month) = clock.date(memory.at_ms);
    let when = format!("{date} {month} at {}", clock.exact(memory.at_ms));
    let source = origin(&memory.source);
    let scope = memory.fact.scope.clone();
    let entry = StoredValue::new(memory.clone());
    let action = RwSignal::new(Action::Read);
    let guessed = memory.source.guessed();
    let confirm = move |_| {
        let yes = ConfirmGuess {
            id: entry.with_value(|m| m.id.clone()),
        };
        book.write(async move {
            let saved: Remembered = live::post("/api/memory/confirm-guess", &yes, None).await?;
            book.receipt(&saved.message, saved.undo);
            Ok(())
        });
    };
    let forget = move |_| {
        let target = Forget::One(entry.with_value(|m| m.id.clone()));
        book.write(async move {
            let offer: Offer = live::post("/api/memory/forget/preview", &target, None).await?;
            if !matches!(&offer.deed, Deed::ForgetMemories { target: seen, .. } if seen == &target)
            {
                return Err("This is not the memory you asked to forget.".into());
            }
            action.try_set(Action::Forget(offer));
            Ok(())
        });
    };
    let controls = move || {
        match action.get() {
            Action::Read => view! {
                <div class="change">
                    {(enabled && guessed).then(|| view! {
                        <button class="link" on:click=confirm>"Confirm"</button>
                    })}
                    {enabled.then(|| view! {
                        <button class="link" on:click=move |_| action.set(Action::Correct)>"Correct"</button>
                    })}
                    <button class="link" on:click=forget>"Forget"</button>
                </div>
            }
            .into_any(),
            Action::Correct => correct(book, entry, action),
            Action::Forget(offer) => confirm_forget(book, action, offer),
        }
    };
    view! {
        <section
            class="w-system-row"
            aria-current=move || (!matches!(action.get(), Action::Read)).then_some("true")
            on:keydown=move |event| {
                if event.key() == "Escape" && !matches!(action.get_untracked(), Action::Read) {
                    event.prevent_default();
                    action.set(Action::Read);
                }
            }
        >
            <p dir="auto" style:overflow-wrap="anywhere">{memory.fact.sentence.clone()}</p>
            <small>{source}" \u{b7} "{when}" \u{b7} "{move || place(world, &scope)}</small>
            {controls}
        </section>
    }
    .into_any()
}

fn confirm_forget(book: Book, action: RwSignal<Action>, offer: Offer) -> AnyView {
    let cancel = NodeRef::<html::Button>::new();
    Effect::new(move |_| {
        if let Some(button) = cancel.get() {
            let _ = button.focus();
        }
    });
    view! {
        <div class="notice" role="alert">
            <strong>"Forget this memory for good?"</strong>
            <p>{offer.effect}</p>
            <div class="change">
                <button node_ref=cancel class="link" on:click=move |_| action.set(Action::Read)>
                    "Not now"
                </button>
                <button
                    class="secondary"
                    disabled=move || book.saving.get()
                    on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                    on:click=move |event| {
                        if event.detail() < 2 {
                            book.world.run(offer.deed.clone());
                        }
                    }
                >
                    "Forget for good"
                </button>
            </div>
        </div>
    }
    .into_any()
}

fn correct(book: Book, entry: StoredValue<Memory>, action: RwSignal<Action>) -> AnyView {
    let field = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(field) = field.get() {
            let _ = field.focus();
            field.select();
        }
    });
    let save = move || {
        let Some(input) = field.get_untracked() else {
            return;
        };
        let Memory { id, mut fact, .. } = entry.get_value();
        fact.sentence = input.value().trim().to_owned();
        book.write(async move {
            let path = format!("/api/memory/correct/{}", id.0);
            let saved: Remembered = live::post(&path, &fact, None).await?;
            book.receipt(&saved.message, saved.undo);
            Ok(())
        });
    };
    view! {
        <input
            node_ref=field
            class="field"
            type="text"
            autocomplete="off"
            aria-label="Correct memory"
            maxlength=280
            prop:value=entry.with_value(|m| m.fact.sentence.clone())
            on:keydown=move |event| {
                if event.key() == "Enter" && !event.is_composing() {
                    event.prevent_default();
                    if !event.repeat() {
                        save();
                    }
                }
            }
        />
        <div class="change">
            <button class="primary" disabled=move || book.saving.get() on:click=move |_| save()>
                "Save correction"
            </button>
            <button class="link" on:click=move |_| action.set(Action::Read)>"Cancel"</button>
        </div>
    }
    .into_any()
}
