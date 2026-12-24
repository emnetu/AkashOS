//! What is said at the field when an answer has nothing to show. It takes no room in the world:
//! the question stands in the field already, and there would be nothing below it.

use akash_cards::{MAX_REQUEST, MAX_TITLE, plain_text, typed_text};
use akash_proto::{Ask, Deed, DrillTarget, Notice, NoticeReason, Offer, ViewSpec};
use leptos::prelude::*;

use super::{Asks, Body, State, said::Top};
use crate::{
    canvas::cards::format::{each, typeset},
    world::{areas, ask::words::Words, deeds::Said, state::World},
};

/// A file search offered before a refresh can outlive the project. Keep the
/// sentence, any other actions and the person's draft.
pub(super) fn watch(world: World) {
    Effect::new(move |_| {
        if world.sample_day.get().is_some() {
            for status in [world.asking.sent.missed, world.said] {
                status.maybe_update(|line| line.as_mut().is_some_and(remove_find));
            }
        }
    });
}

fn remove_find(line: &mut Said) -> bool {
    let count = line.more.len();
    line.more
        .retain(|(_, deed)| !matches!(deed, Deed::Find { .. }));
    count != line.more.len()
}

impl Body {
    /// The question, and the line that answers it, if a line is all there is.
    pub(super) fn miss(self, world: World) -> Option<(String, Said)> {
        let asked = self.asks.with_value(|asks| match asks {
            Asks::Service(
                Ask::Request { request }
                | Ask::Drill {
                    target: DrillTarget::Ask { request },
                },
            ) => Some(request.clone()),
            _ => None,
        })?;
        let mut said = self.state.with_untracked(|state| match state {
            State::Nothing(notice) => nothing(notice, &asked),
            State::There(view) => sentence(view, world.shell.offset_min),
            _ => None,
        })?;
        let next = said.more.into_iter();
        said.more = next.filter_map(|next| placed(world, next)).collect();
        Some((asked, said))
    }
}

fn nothing(notice: &Notice, asked: &str) -> Option<Said> {
    let title = stopped(typeset(&notice.title));
    match notice.reason {
        // What was remembered is an answer, and so is asking back.
        NoticeReason::Memory => None,
        NoticeReason::NothingFound => {
            let next = notice.next.iter().filter(|offer| useful(offer, asked));
            Some(Said {
                text: title,
                more: next
                    .map(|next| (typeset(&next.label), next.deed.clone()))
                    .collect(),
                ..Said::default()
            })
        }
        _ => Some(Said {
            text: format!("{title} {}", typeset(&notice.detail))
                .trim_end()
                .into(),
            more: vec![("Ask again".into(), ask(asked))],
            wrong: true,
            ..Said::default()
        }),
    }
}

/// An answer that is true without anything to show for it. Whoever is about to say more about it
/// needs a place in the world for that.
fn sentence(view: &ViewSpec, offset_min: i32) -> Option<Said> {
    let evidence = view.evidence.as_ref();
    let shows = view.cards.iter().any(|card| !card.items.is_empty())
        || evidence.is_some_and(|evidence| !evidence.records.is_empty());
    if shows || view.words.is_some() {
        return None;
    }
    let notes = view.cards.iter().filter_map(|card| card.note.as_deref());
    let mut lines: Vec<String> = notes.flat_map(each).map(typeset).collect();
    if lines.is_empty() {
        let Top { heading, rest, .. } = Top::of(view, offset_min);
        lines.extend(heading.into_iter().chain(rest));
    }
    let lines: Vec<String> = lines.into_iter().map(stopped).collect();
    Some(Said {
        text: lines.join(" "),
        no_needs: evidence.is_some_and(|proof| proof.no_needs),
        ..Said::default()
    })
}

fn ask(request: &str) -> Deed {
    Deed::Ask {
        request: request.to_owned(),
    }
}

/// A miss is never a confirmation. Only a different question or an explicit search can
/// be offered here, and only the person pressing it can start one.
fn useful(offer: &Offer, asked: &str) -> bool {
    if !offer.way_back || !plain_text(&offer.label, MAX_TITLE) {
        return false;
    }
    match &offer.deed {
        Deed::Ask { request } if typed_text(request, MAX_REQUEST) => {
            let words = Words::new(request);
            !words.is_empty() && !words.are(asked)
        }
        Deed::Find { words, .. } => typed_text(words, MAX_REQUEST),
        _ => false,
    }
}

/// Only the window knows which project a search looks in. Without an open one it leads nowhere.
fn placed(world: World, (label, deed): (String, Deed)) -> Option<(String, Deed)> {
    match deed {
        Deed::Ask { .. } => Some((label, deed)),
        Deed::Find { project, words }
            if !world.sample && world.sample_day.get_untracked().is_none() =>
        {
            let project = project.or_else(|| {
                let offers = untrack(|| areas::offers(world, &Words::default()));
                offers.into_iter().find_map(|offer| match offer.deed {
                    Deed::Find { project, .. } => project,
                    _ => None,
                })
            })?;
            let name = untrack(|| Some(world.place_of(&project)?.called()))?;
            let project = Some(project);
            Some((format!("Look in {name} too"), Deed::Find { project, words }))
        }
        _ => None,
    }
}

/// A heading has no full stop, and a sentence in a line does.
fn stopped(text: String) -> String {
    if text.is_empty() || text.ends_with(['.', '!', '?', '\u{2026}']) {
        text
    } else {
        text + "."
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn view(more: Value) -> ViewSpec {
        let mut view = json!({
            "version": 1, "id": "v", "request": "am I free on Thursday?", "title": "Thursday",
            "layout": "focus", "cards": [], "followups": ["What is on my calendar?"],
            "provenance": {"by": "local"}, "created_ms": 0,
        });
        let more = more.as_object().expect("fields").clone();
        view.as_object_mut().expect("a view").extend(more);
        serde_json::from_value(view).expect("a view")
    }

    fn card(kind: &str, more: Value) -> Value {
        let mut card = json!({"id": "c0", "kind": kind, "variant": "headline", "items": []});
        let more = more.as_object().expect("fields").clone();
        card.as_object_mut().expect("a card").extend(more);
        json!([card])
    }

    #[test]
    fn an_answer_that_is_only_a_sentence_is_said_and_one_that_shows_something_stands() {
        let note = json!({"note": "Yes, nothing on your calendar on Thursday"});
        let free = json!({"cards": card("answer", note)});
        let said = sentence(&view(free.clone()), 0).expect("a line");
        assert_eq!(said.text, "Yes, nothing on your calendar on Thursday.");
        assert!(said.more.is_empty(), "it suggests that after anything");

        let mut asked = free;
        asked["words"] =
            json!({"provider": "claude", "model": "", "room": "short", "sentences": []});
        assert!(sentence(&view(asked), 0).is_none(), "somebody adds to it");

        let task = json!({
            "id": "t1", "title": "Fly the lamps", "created_ms": 0, "updated_ms": 0,
            "body": {"kind": "todo", "done": false, "priority": "normal"},
        });
        let shown = json!({"cards": card("todo", json!({"variant": "list", "items": [task]}))});
        assert!(sentence(&view(shown), 0).is_none());
    }

    #[test]
    fn an_empty_result_does_not_choose_a_followup_for_the_person() {
        let known = json!({
            "title": "Nothing needs you right now. Two agents are at work.",
            "followups": ["What are the agents doing?", "Where did I stop?"],
            "evidence": {"from": [{"says": "sample mail", "read_ms": 0}]},
        });
        let said = sentence(&view(known.clone()), 0).expect("a line");
        assert_eq!(said.text, known["title"].as_str().expect("a title"));
        assert!(said.more.is_empty());

        let mut proven = known;
        proven["evidence"]["records"] = json!([{"id": "r1", "kind": "item", "name": "Larch"}]);
        assert!(sentence(&view(proven), 0).is_none());
    }

    #[test]
    fn a_change_of_day_retires_only_the_file_search() {
        let find = Deed::Find {
            project: None,
            words: "bridge".into(),
        };
        let next = ("Show mail".into(), ask("Show my mail"));
        let mut line = Said {
            text: "Nothing in the notes.".into(),
            more: vec![("Look in files".into(), find), next.clone()],
            undo: Some(Deed::Undo { change: Some(1) }),
            ..Said::default()
        };
        assert!(remove_find(&mut line));
        assert_eq!(line.text, "Nothing in the notes.");
        assert_eq!(line.more, [next]);
        assert_eq!(line.undo, Some(Deed::Undo { change: Some(1) }));
        assert!(!remove_find(&mut line));
    }

    #[test]
    fn only_what_went_wrong_can_be_asked_again() {
        let notice = |reason, next| Notice {
            reason,
            title: "Nothing found in your mail".into(),
            detail: "Try another name.".into(),
            can_compose_locally: false,
            next,
        };
        let shown = ask("zebra");
        let next = Offer {
            label: "Show what does".into(),
            effect: String::new(),
            way_back: true,
            deed: shown.clone(),
        };
        let found = notice(NoticeReason::NothingFound, Some(Box::new(next.clone())));
        let said = nothing(&found, "zebra crossing").expect("a line");
        assert_eq!(said.text, "Nothing found in your mail.");
        assert!(said.more == [("Show what does".to_owned(), shown)]);
        assert!(!said.wrong);

        for deed in [
            ask("  ZEBRA   crossing?"),
            ask(""),
            Deed::ShowWorld,
            Deed::Undo { change: None },
        ] {
            let unsafe_next = Offer {
                deed,
                ..next.clone()
            };
            let found = notice(NoticeReason::NothingFound, Some(Box::new(unsafe_next)));
            let said = nothing(&found, "zebra crossing").expect("a line");
            assert!(said.more.is_empty());
        }
        let find = Offer {
            deed: Deed::Find {
                project: None,
                words: "zebra crossing".into(),
            },
            ..next
        };
        assert!(useful(&find, "zebra crossing"));
        assert!(!useful(
            &Offer {
                way_back: false,
                ..find
            },
            "zebra crossing"
        ));

        let lost = notice(NoticeReason::Internal, None);
        let said = nothing(&lost, "zebra crossing").expect("a line");
        assert!(said.text.ends_with("in your mail. Try another name."));
        assert!(said.more == [("Ask again".to_owned(), ask("zebra crossing"))]);
        assert!(said.wrong);

        assert!(nothing(&notice(NoticeReason::Memory, None), "zebra").is_none());
    }
}
