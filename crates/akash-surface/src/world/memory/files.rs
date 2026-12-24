//! A download or a file picker starts only from its own button. The preview
//! lives in the open sheet, never in the asking field or a saved answer.

use std::{sync::Arc, time::Duration};

use akash_proto::{Deed, Memory, MemoryImport, MemoryStatus, Remember, Remembered};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, BlobPropertyBag, File, HtmlAnchorElement, Url};

use super::{
    Book, Draft, Filter, Pending, Transfer, World, count, page::Reading, paused, place,
};
use crate::live;

const INVALID: &str = "That isn't a valid AkashOS memory file.";
const DOWNLOAD: &str = "The browser couldn't start the download.";

pub(super) fn controls(
    book: Book,
    first: Option<Transfer>,
    status: Reading<MemoryStatus>,
) -> impl IntoView {
    let picker = NodeRef::<html::Input>::new();
    let choose = move |_| {
        let Some(Ok(state)) = status.get_untracked() else {
            return book.world.trouble("Check the memory setting first.");
        };
        if !state.enabled {
            book.pending.set(Some(Pending::Consent(Draft {
                fact: None,
                resume: paused(&state).then_some(state.automatic),
            })));
        } else if let Some(input) = picker.get_untracked() {
            input.click();
        } else {
            book.world
                .trouble("The browser couldn't open the file picker.");
        }
    };
    let selected = move |_| {
        let Some(input) = picker.get_untracked() else {
            return;
        };
        let Some(file) = input.files().and_then(|files| files.item(0)) else {
            return;
        };
        input.set_value("");
        book.write(async move {
            let preview = preview(file).await?;
            if input.is_connected() {
                book.pending.set(Some(Pending::Preview(Arc::new(preview))));
            }
            Ok(())
        });
    };
    view! {
        <div class="w-system-filters">
            <button class="secondary" data-first=first == Some(Transfer::Export)
                disabled=move || book.saving.get()
                on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                on:click=move |_| book.write(export(book.world))>
                "Export"
            </button>
            <button class="secondary" data-first=first == Some(Transfer::Import)
                disabled=move || book.saving.get() || !matches!(status.get(), Some(Ok(_)))
                on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                on:click=choose>
                "Import"
            </button>
            <input hidden type="file" accept=".json,application/json" node_ref=picker on:change=selected />
            <small>"Exports aren't encrypted."</small>
        </div>
    }
}

async fn export(world: World) -> Result<(), live::Refused> {
    let all: Vec<Memory> = live::post("/api/memory/export", &serde_json::json!({}), None).await?;
    if all.is_empty() {
        world.say("There's nothing to save.", None);
        return Ok(());
    }
    let local = world.shell.now_ms.get_untracked() + i64::from(world.shell.offset_min) * 60_000;
    let date = js_sys::Date::new(&(local as f64).into());
    let name = format!(
        "akash-memories-{:04}-{:02}-{:02}.json",
        date.get_utc_full_year(),
        date.get_utc_month() + 1,
        date.get_utc_date()
    );
    let json = serde_json::to_string(&all).map_err(|_| DOWNLOAD)?;
    let options = BlobPropertyBag::new();
    options.set_type("application/json");
    let parts = js_sys::Array::of1(&json.into());
    let blob = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(|_| DOWNLOAD)?;
    let link = document()
        .create_element("a")
        .map_err(|_| DOWNLOAD)?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|_| DOWNLOAD)?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|_| DOWNLOAD)?;
    link.set_href(&url);
    link.set_download(&name);
    link.click();
    set_timeout(
        move || {
            let _ = Url::revoke_object_url(&url);
        },
        Duration::from_secs(1),
    );
    world.say(
        format!(
            "{} in the download. The file isn't encrypted.",
            count(all.len())
        ),
        None,
    );
    Ok(())
}

#[derive(Default)]
pub(super) struct Preview {
    new: Vec<Memory>,
    existing: Vec<Remember>,
    conflicts: Vec<(Remember, Remember)>,
}

async fn preview(file: File) -> Result<Preview, live::Refused> {
    if file.size() > f64::from(16 << 20) {
        return Err("Choose a memory file no larger than 16 MB.".into());
    }
    let buffer = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "The browser couldn't read that file.")?;
    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
    let entries: Vec<Memory> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if entries.is_empty() {
        return Err("There are no memories in that file.".into());
    }
    let matches: Vec<MemoryImport> =
        live::post("/api/memory/import/preview", &entries, None).await?;
    if matches.len() != entries.len() {
        return Err("AkashOS couldn't check every memory in that file.".into());
    }
    let mut file = Preview::default();
    for (entry, comparison) in entries.into_iter().zip(matches) {
        match comparison {
            MemoryImport::New => file.new.push(entry),
            MemoryImport::Existing => file.existing.push(entry.fact),
            MemoryImport::Conflict { current } => file.conflicts.push((entry.fact, current)),
        }
    }
    Ok(file)
}

pub(super) fn review(book: Book, file: Arc<Preview>) -> AnyView {
    let world = book.world;
    let new = file.new.len();
    let summary = format!(
        "New: {new}. Already here: {}. Conflicts: {}.",
        file.existing.len(),
        file.conflicts.len()
    );
    let changes = file
        .conflicts
        .iter()
        .map(|(incoming, current)| {
            view! {
                <section class="w-system-row">
                    {line(world, "From the file", incoming)}
                    {line(world, "Conflicts with", current)}
                </section>
            }
        })
        .collect_view();
    let additions = file
        .new
        .iter()
        .map(|entry| {
            let label = if entry.source.guessed() {
                "New guess"
            } else {
                "New"
            };
            view! { <section class="w-system-row">{line(world, label, &entry.fact)}</section> }
        })
        .collect_view();
    let known = file
        .existing
        .iter()
        .map(|entry| {
            view! {
                <section class="w-system-row">{line(world, "Already here", entry)}</section>
            }
        })
        .collect_view();
    let leave = move || book.pending.set(Some(Pending::Focus(Transfer::Import)));
    let decision = view! {
        <div class="w-system-filters" on:keydown=move |event| {
            if event.key() == "Escape" && !book.saving.get_untracked() {
                event.prevent_default();
                leave();
            }
        }>
            <button class="link" data-first disabled=move || book.saving.get() on:click=move |_| leave()>
                {if new == 0 { "Done" } else { "Cancel" }}
            </button>
            {(new > 0).then(|| view! {
                <button class="primary" disabled=move || book.saving.get()
                    on:keydown=move |event| if event.repeat() { event.prevent_default(); }
                    on:click=move |event| {
                        if event.detail() < 2 {
                            book.write(import(book, file.clone()));
                        }
                    }>
                    {format!("Import {}", count(new))}
                </button>
            })}
        </div>
    };
    view! {
        <div class="w-system-lines" aria-label="Review memories">
            <section class="w-system-row">
                <strong>{if new == 0 { "Nothing new to import." } else { "Import only the new memories?" }}</strong>
                <p>{summary}</p>
                <small>"Nothing you have will be replaced."</small>
                {decision}
            </section>
            {changes}
            {additions}
            {known}
        </div>
    }.into_any()
}

fn line(world: World, label: &'static str, fact: &Remember) -> impl IntoView + use<> {
    let scope = fact.scope.clone();
    view! {
        <small>{label}" \u{b7} "{move || place(world, &scope)}</small>
        <p dir="auto" style:overflow-wrap="anywhere">{fact.sentence.clone()}</p>
    }
}

async fn import(book: Book, file: Arc<Preview>) -> Result<(), live::Refused> {
    let result = live::post::<Vec<Remembered>>("/api/memory/import", &file.new, None).await;
    if book
        .pending
        .with_untracked(|p| matches!(p, Some(Pending::Preview(shown)) if Arc::ptr_eq(shown, &file)))
    {
        if result.is_ok() {
            book.filter.set(Filter::default());
        }
        book.pending.set(Some(Pending::Focus(Transfer::Import)));
    }
    let saved = result?;
    book.changed();
    let undo = match saved.as_slice() {
        [one] => Some(Deed::Undo {
            change: Some(one.undo),
        }),
        _ => None,
    };
    book.world.say(
        format!("Imported {} from a file.", count(saved.len())),
        undo,
    );
    Ok(())
}
