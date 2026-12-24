//! Hold just the ids between the last event and the first drawing of this answer.
//! The request slot, not its contents, identifies even a local notice with no view id.

use std::collections::HashMap;

use akash_proto::{AskRequest, Deed, MemoryAnswer, MemoryId, NoticeReason, Provenance};
use leptos::prelude::*;

use super::{Book, Filter, World, input};
use crate::live::Answer;

type Question = StoredValue<Option<web_sys::AbortController>, LocalStorage>;
pub(super) type Waiting = HashMap<Question, Citation>;

pub(super) struct Citation {
    ids: Vec<MemoryId>,
    shared: bool,
}

pub(crate) fn came(world: World, question: Question, request: &AskRequest, answer: &Answer) {
    // The person can choose Ask instead of the field's direct Remember action.
    if let Answer::Notice(notice, Some(memory)) = answer
        && notice.reason == NoticeReason::Memory
    {
        match memory {
            MemoryAnswer::Saved { undo, .. } => {
                return Book::of(world).receipt(&notice.detail, *undo);
            }
            MemoryAnswer::Off { offer } if offer.deed == Deed::EnableMemory => {
                if let Some(fact) = input::requested(request) {
                    Book::of(world).request(fact);
                }
                return;
            }
            _ => {}
        }
    }
    if let Some(citation) = citation(answer) {
        Book::of(world).citations.update_value(|waiting| {
            waiting.insert(question, citation);
        });
    }
}

fn citation(answer: &Answer) -> Option<Citation> {
    let (ids, shared) = match answer {
        Answer::View(
            view,
            Some(MemoryAnswer::Matched {
                ids,
                sent_to: Some(to),
                ..
            }),
        ) if view.evidence.is_none()
            && (matches!(view.provenance, Provenance::Model { provider, .. } if provider == *to)
                || view
                    .words
                    .as_ref()
                    .is_some_and(|words| words.provider == *to)) =>
        {
            (ids, true)
        }
        Answer::Notice(
            notice,
            Some(MemoryAnswer::Matched {
                ids, sent_to: None, ..
            }),
        ) if notice.reason == NoticeReason::Memory => (ids, false),
        _ => return None,
    };
    (!ids.is_empty()).then(|| Citation {
        ids: ids.clone(),
        shared,
    })
}

pub(crate) fn cited(world: World, question: Question) -> Option<AnyView> {
    let book = Book::of(world);
    let Citation { ids, shared } = book
        .citations
        .try_update_value(|waiting| waiting.remove(&question))??;
    let count = match ids.len() {
        1 => "1 memory".to_owned(),
        n => format!("{n} memories"),
    };
    let label = if shared {
        format!("{count} shared")
    } else {
        format!("From {count}")
    };
    let open = move |_| {
        book.open(
            Filter {
                cited: ids.clone(),
                words: String::new(),
            },
            None,
        )
    };
    let link = view! { <button type="button" class="link" on:click=open>{label}</button> };
    Some(if shared {
        view! { " \u{b7} " {link} }.into_any()
    } else {
        view! { <small>{link}</small> }.into_any()
    })
}

#[cfg(test)]
mod tests {
    use akash_proto::{
        Coming, Confidence, Layout, ProviderId, Room, VIEW_VERSION, ViewSpec, Words,
    };

    use super::*;

    #[test]
    fn only_the_named_provider_can_be_shown_as_having_received_memories() {
        let view = ViewSpec {
            version: VIEW_VERSION,
            id: "answer".into(),
            request: "What colour?".into(),
            title: "Blue".into(),
            summary: None,
            layout: Layout::Focus,
            cards: vec![],
            evidence: None,
            followups: vec![],
            words: None,
            provenance: Provenance::Model {
                provider: ProviderId::Copilot,
                model: "test".into(),
            },
            created_ms: 0,
        };
        let answer = |view: ViewSpec, sent_to| {
            Answer::View(
                view.into(),
                Some(MemoryAnswer::Matched {
                    ids: vec![MemoryId("labels".into())],
                    confidence: Confidence::Clear,
                    sent_to,
                }),
            )
        };
        let to = Some(ProviderId::Copilot);
        assert!(citation(&answer(view.clone(), to)).unwrap().shared);
        assert!(citation(&answer(view.clone(), None)).is_none());
        assert!(citation(&answer(view.clone(), Some(ProviderId::Claude))).is_none());
        let mut records = view.clone();
        records.evidence = Some(Box::default());
        assert!(citation(&answer(records, to)).is_none());
        let mut local = view;
        local.provenance = Provenance::Local;
        assert!(citation(&answer(local.clone(), to)).is_none());
        local.words = Some(Box::new(Words::new(Coming {
            provider: ProviderId::Copilot,
            room: Room::Short,
        })));
        assert!(citation(&answer(local, to)).unwrap().shared);
    }
}
