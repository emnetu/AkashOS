//! What a model says about an answer that stands already. It has its room from the first
//! frame and keeps it, so nothing moves when the words come, or when they don't.

use akash_proto::{Room, Words};
use leptos::prelude::*;

use super::question::name;

#[component]
pub fn Said(words: RwSignal<Option<Words>>) -> impl IntoView {
    let room = words.with_untracked(|words| words.as_ref().map(|words| words.room));
    room.map(|room| {
        let room = match room {
            Room::Short => "short",
            Room::Long => "long",
        };
        let read = move |f: fn(&Words) -> String| {
            words.with(|words| words.as_ref().map(f).unwrap_or_default())
        };
        let state = move || {
            read(|words| {
                let state = match (&words.stopped, words.sentences.is_empty()) {
                    (Some(_), _) => "stopped",
                    (None, true) => "coming",
                    (None, false) => "said",
                };
                state.into()
            })
        };
        let said = move || {
            read(|words| {
                let texts = words.sentences.iter().map(|one| one.text.as_str());
                texts.collect::<Vec<_>>().join(" ")
            })
        };
        let who = move || {
            read(|words| match (&words.stopped, words.sentences.is_empty()) {
                (Some(why), _) => format!("{}: {why}", name(words.provider)),
                (None, true) => format!("{} is reading this\u{2026}", name(words.provider)),
                (None, false) => format!("{} \u{b7} {}", name(words.provider), words.model),
            })
        };
        view! {
            <div class="w-answer-words" data-room=room data-state=state aria-live="polite">
                <p>{said}</p>
                <small class="tail">{who}</small>
            </div>
        }
    })
}
