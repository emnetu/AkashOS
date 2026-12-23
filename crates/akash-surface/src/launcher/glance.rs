use std::time::Duration;

use akash_proto::{Glance, GlanceRequest, Item, ItemBody};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use super::{FIRST, LauncherState, ReturnMark};
use crate::live;

pub(super) fn actual(answer: &Glance) -> bool {
    answer.headline.is_some() || answer.detail.is_some() || !answer.hits.is_empty()
}

impl LauncherState {
    pub(super) fn edit(self, text: String) {
        self.request.update_value(|slot| {
            if let Some(request) = slot.take() {
                request.abort();
            }
        });
        self.seq.update_value(|n| *n = n.wrapping_add(1));
        self.selected.set(None);
        self.problem.set(None);
        self.text.set(text.clone());
        self.pending.set(!text.trim().is_empty());
        if text.trim().is_empty() {
            self.answer.set(None);
            return;
        }
        let seq = self.seq.get_value();
        set_timeout(
            move || {
                if self.seq.get_value() != seq {
                    return;
                }
                let Ok(controller) = AbortController::new() else {
                    self.answer.set(None);
                    self.pending.set(false);
                    self.problem.set(Some(
                        "The preview couldn't start. Press Enter to ask.".into(),
                    ));
                    return;
                };
                let signal = controller.signal();
                self.request.set_value(Some(controller));
                spawn_local(async move {
                    let request = GlanceRequest {
                        seq,
                        query: text,
                        utc_offset_min: self.shell.offset_min,
                        ..GlanceRequest::default()
                    };
                    let result = live::glance(request, &signal).await;
                    if signal.aborted() || self.seq.try_get_value() != Some(seq) {
                        return;
                    }
                    self.request.set_value(None);
                    self.pending.set(false);
                    match result {
                        Ok(glance) if glance.seq == seq => self.answer.set(Some(glance)),
                        other => {
                            self.answer.set(None);
                            self.problem.set(Some(match other {
                                Ok(_) => "That preview was out of date. Press Enter to ask.".into(),
                                Err(error) => error,
                            }));
                        }
                    }
                });
            },
            Duration::from_millis(36),
        );
    }
}

#[component]
pub(super) fn Results(state: LauncherState) -> impl IntoView {
    let empty = move || state.text.with(|s| s.trim().is_empty());
    let shortcut = if window()
        .navigator()
        .platform()
        .is_ok_and(|p| p.contains("Mac"))
    {
        "Open from anywhere with Command + K"
    } else {
        "Open from anywhere with Ctrl + Space or Ctrl + K"
    };
    view! {
        <Show when=empty>
            <nav class="ask-examples" aria-label="Try a question">
                {[FIRST, "What's on today?", "Find my Tokyo deck"].into_iter().map(|text| view! {
                    <button on:click=move |_| state.choose(text.into())>{text}</button>
                }).collect_view()}
            </nav>
            <p class="ask-shortcut">{shortcut}</p>
        </Show>
        {move || state.problem.get().map(|error| view! { <p class="ask-problem" role="alert">{error}</p> })}
        {move || state.answer.get().map(|answer| {
            let actual = actual(&answer);
            let headline = answer.headline.unwrap_or_else(|| {
                if answer.hits.is_empty() { "No matches yet".into() } else { answer.hits[0].item.title.clone() }
            });
            let size = if headline.chars().count() > 84 || !actual { "head" } else { "say" };
            let query = state.text.get_untracked();
            view! {
                <div class="glance" inert=move || state.pending.get()
                    data-testid=move || (actual && !state.pending.get()).then_some("glance") data-query=query>
                    <div role="status" aria-live="polite">
                        <h2 class="say" data-size=size>{headline}</h2>
                        {answer.detail.map(|line| view! { <p>{line}</p> })}
                    </div>
                    <div id="glance-items" role="listbox" aria-label="Matching items">
                        {answer.hits.into_iter().take(3).enumerate().map(|(i,hit)| {
                            let (name, caption) = describe(&hit.item);
                            let related = format!("Related to {name}");
                            let subject = matches!(hit.item.body, ItemBody::Email(_));
                            // Anybody can write under any name.
                            let address = match &hit.item.body {
                                ItemBody::Email(mail) => mail.from.address.clone(),
                                _ => None,
                            };
                            let selected = move || state.selected.get() == Some(i);
                            view! {
                                <div class="glance-row" class:chosen=selected>
                                    <button type="button" id=format!("glance-{i}") role="option"
                                        aria-selected=move || selected().to_string()
                                        on:click=move |_| state.drill(i, false)>
                                        <span class="name">{name}</span>
                                        {address.map(|address| view! { <span class="address">{address}</span> })}
                                        <span class:subject=subject>{caption}</span>
                                    </button>
                                    <button type="button" aria-label=related class="glance-related"
                                        title="See related things (Shift + Enter)" on:click=move |_| state.drill(i, true)>
                                        "See related"
                                    </button>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                    <div class="ask-bottom">
                        <button class="ask-more" on:click=move |_| {
                            state.selected.set(None);
                            state.submit(false);
                        }>"Open on canvas"<ReturnMark /></button>
                        {answer.suggestions.into_iter().filter(|s| !actual && !s.eq_ignore_ascii_case(&state.text.get_untracked()))
                            .take(2).map(|s| {
                                let label = s.clone();
                                view! { <button on:click=move |_| state.choose(s.clone())>{label}</button> }
                            }).collect_view()}
                    </div>
                    <Show when=move || actual && state.shell.first_question.get()>
                        <p class="small first-hint">"Views are temporary. Pin one to keep it."</p>
                    </Show>
                </div>
            }
        })}
    }
}

fn describe(item: &Item) -> (String, String) {
    let caption = match &item.body {
        ItemBody::Email(mail) => return (mail.from.name.clone(), item.title.clone()),
        ItemBody::File(file) => &file.format,
        ItemBody::Note(_) => "Note",
        ItemBody::Todo(todo) => todo.project.as_deref().unwrap_or("Task"),
        ItemBody::Metric(_) => "History",
        ItemBody::Media(media) => media.album.as_deref().unwrap_or("Photo"),
        ItemBody::Event(event) => event.place.as_deref().unwrap_or("Calendar"),
    };
    (item.title.clone(), caption.into())
}
