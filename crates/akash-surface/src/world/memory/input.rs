//! Only the field can say that a line was typed. An edit after a paste does not
//! turn the rest of the line into the person's own words.

use akash_proto::{Ask, AskMemory, AskRequest, MemoryInput, MemoryScope, Remember};
use leptos::{ev, prelude::*, task::spawn_local};
use wasm_bindgen::JsCast;
use web_sys::{Event, InputEvent};

use super::{Book, World};
use crate::live;

/// A script can cause a trusted `input` without a `beforeinput`. A paste or
/// drop can have both and still be reported as `insertText`.
pub(crate) enum Edit {
    Unknown,
    Transfer,
    Before(String, Option<String>),
}

impl Edit {
    pub(crate) fn before(&mut self, event: &InputEvent, known: &str) {
        if !matches!(self, Self::Transfer) {
            *self = if event.is_trusted() && event_target_value(event) == known {
                Self::Before(event.input_type(), event.data())
            } else {
                Self::Unknown
            };
        }
    }

    pub(crate) fn after(
        &self,
        event: &Event,
        was: MemoryInput,
        old: &str,
        new: &str,
    ) -> MemoryInput {
        let (Self::Before(kind, data), Some(input)) = (self, event.dyn_ref::<InputEvent>()) else {
            return MemoryInput::Pasted;
        };
        let trusted = input.is_trusted()
            && input.input_type() == *kind
            && input.data() == *data
            && only_edit(old, new, data.as_deref().unwrap_or(""));
        edited(was, trusted, Some(kind), data.as_deref() == Some(new))
    }
}

/// Nothing else may have been written between the two events. Outside the
/// insertion (empty for a deletion), both ends must come from the old line.
fn only_edit(old: &str, new: &str, inserted: &str) -> bool {
    let Some(kept) = new.len().checked_sub(inserted.len()) else {
        return false;
    };
    kept <= old.len()
        && (0..=kept).any(|at| {
            let end = at + inserted.len();
            new.get(at..end) == Some(inserted)
                && old.starts_with(&new[..at])
                && old.ends_with(&new[end..])
        })
}

/// `whole` when nothing else is in the field, because the typing took the place of all that
/// stood there. `Ctrl K` brings the last words back marked, so that one can write over them.
fn edited(was: MemoryInput, trusted: bool, kind: Option<&str>, whole: bool) -> MemoryInput {
    match kind {
        Some("insertText" | "insertCompositionText") if trusted && whole => MemoryInput::Typed,
        Some("insertText" | "insertCompositionText" | "insertFromComposition") if trusted => was,
        Some(kind) if trusted && kind.starts_with("delete") => was,
        _ => MemoryInput::Pasted,
    }
}

pub(super) fn scope(world: World) -> MemoryScope {
    match world.here() {
        Some(place) if !place.desk && world.inside.get_untracked() => {
            MemoryScope::Project(place.id.get_value())
        }
        _ => MemoryScope::Everywhere,
    }
}

fn submitted(ask: &Ask, sent: Option<&(String, MemoryInput)>) -> Option<MemoryInput> {
    let Ask::Request { request } = ask else {
        return None;
    };
    let (line, input) = sent?;
    (line.trim() == request.trim()).then_some(*input)
}

pub(crate) fn context(world: World, ask: &Ask) -> Option<AskMemory> {
    if world.sample || live::preview() {
        return None;
    }
    let input = world
        .asking
        .submitted
        .with_value(|sent| submitted(ask, sent.as_ref()))?;
    if input == MemoryInput::Typed {
        Book::of(world).asked.set_value(true);
    }
    Some(AskMemory {
        input,
        scope: scope(world),
        related: Vec::new(),
    })
}

pub(crate) fn listen(world: World) {
    if world.sample || live::preview() {
        return;
    }
    let asked = Book::of(world).asked;
    let leaving = window_event_listener(ev::pagehide, move |_| {
        if asked.try_update_value(std::mem::take) == Some(true) {
            spawn_local(async move {
                if let Err(error) = live::leave().await {
                    world.trouble(error.message);
                }
            });
        }
    });
    on_cleanup(move || leaving.remove());
}

/// The two literal names of the action. Other phrasings come from the service.
pub(super) fn sentence(line: &str) -> Option<&str> {
    let line = line.trim();
    let (start, rest) = line.split_at_checked("remember this".len())?;
    if !(start.eq_ignore_ascii_case("remember this") || start.eq_ignore_ascii_case("remember that"))
        || !rest.starts_with([' ', ':', ','])
    {
        return None;
    }
    let words = rest.trim_start_matches([' ', ':', ',']);
    (!words.is_empty()).then_some(words)
}

fn own_words(line: &str, input: MemoryInput, words: &str) -> bool {
    // The service chooses the instruction, but not a word of the sentence.
    input == MemoryInput::Typed
        && !words.is_empty()
        && line
            .trim()
            .strip_suffix(words)
            .is_some_and(|prefix| !prefix.trim().is_empty() && prefix.ends_with([' ', ':', ',']))
}

/// An offer to turn memory on carries no draft. Only the original submission
/// can supply the words and the project, even if the person has since moved.
pub(super) fn requested(request: &AskRequest) -> Option<Remember> {
    let context = request.memory.as_ref()?;
    let Ask::Request { request: line } = &request.ask else {
        return None;
    };
    let words = sentence(line)?;
    (context.input == MemoryInput::Typed).then(|| Remember {
        sentence: words.into(),
        scope: context.scope.clone(),
        related: context.related.clone(),
        expires_ms: None,
    })
}

pub(super) fn remember(world: World, sentence: String) {
    let typed = world.asking.submitted.with_value(|sent| {
        sent.as_ref()
            .is_some_and(|(line, input)| own_words(line, *input, &sentence))
    });
    if world.sample || !typed {
        return world.trouble("I can only remember words you type in the asking field.");
    }
    Book::of(world).request(Remember {
        sentence,
        scope: scope(world),
        related: Vec::new(),
        expires_ms: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use MemoryInput::{Pasted, Typed};

    #[test]
    fn only_the_field_submission_supplies_context_not_a_retry_drill_or_rewording() {
        let request = "I prefer blue labels.".to_owned();
        let ask = Ask::Request {
            request: request.clone(),
        };
        let line = (format!(" {request} "), Typed);
        assert_eq!(submitted(&ask, Some(&line)), Some(Typed));
        assert_eq!(
            submitted(&ask, Some(&(request.clone(), Pasted))),
            Some(Pasted)
        );
        assert_eq!(submitted(&ask, None), None);
        assert_eq!(
            submitted(&ask, Some(&("I prefer red labels.".into(), Typed))),
            None
        );
        let drill = Ask::Drill {
            target: akash_proto::DrillTarget::Ask { request },
        };
        assert_eq!(submitted(&drill, Some(&line)), None);
    }

    #[test]
    fn a_paste_or_unknown_input_stays_ineligible_after_typing_or_deleting() {
        for kind in [
            Some("insertFromPaste"),
            Some("insertFromDrop"),
            Some("insertReplacementText"),
            Some("historyUndo"),
            None,
        ] {
            for whole in [false, true] {
                let line = edited(Typed, true, kind, whole);
                assert_eq!(edited(line, true, Some("insertText"), false), Pasted);
                assert_eq!(
                    edited(line, true, Some("deleteContentBackward"), false),
                    Pasted
                );
            }
        }
        assert_eq!(edited(Typed, false, Some("insertText"), false), Pasted);
        assert_eq!(edited(Pasted, false, Some("insertText"), true), Pasted);
        assert_eq!(
            edited(Typed, true, Some("insertCompositionText"), false),
            Typed
        );
    }

    #[test]
    fn writing_over_all_that_stood_there_makes_it_ones_own_words() {
        for kind in ["insertText", "insertCompositionText"] {
            assert_eq!(edited(Pasted, true, Some(kind), false), Pasted);
            let first = edited(Pasted, true, Some(kind), true);
            assert_eq!(first, Typed);
            assert_eq!(edited(first, true, Some("insertText"), false), Typed);
        }
    }

    #[test]
    fn a_keystroke_cannot_cover_another_write_to_the_field() {
        assert!(only_edit("use red ink", "use blue ink", "blue"));
        assert!(only_edit("use blue ink", "use ink", ""));
        assert!(only_edit(
            "a\u{304b}z",
            "a\u{304b}\u{306a}z",
            "\u{304b}\u{306a}"
        ));
        assert!(!only_edit("use red ink", "use blue ink.", "."));
        assert!(!only_edit("use red ink", "use pen", ""));
    }

    #[test]
    fn a_suggestion_must_still_match_the_submitted_words_exactly() {
        let line = " Remember that I prefer  ink. ";
        assert!(own_words(line, Typed, "I prefer  ink."));
        assert!(!own_words(line, Pasted, "I prefer  ink."));
        assert!(!own_words(line, Typed, "I prefer ink."));
        assert!(!own_words(line, Typed, "I prefer  ink"));
        assert!(!own_words(line, Typed, "I prefer  paint."));
        assert!(!own_words(line, Typed, "nk."));
        assert!(!own_words("I prefer ink.", Typed, "I prefer ink."));
        assert!(own_words(
            "Please bear in mind that I use ink.",
            Typed,
            "I use ink."
        ));
        assert_eq!(sentence("The page says remember this: green."), None);
        assert!(own_words("Remember THIS: green.", Typed, "green."));
        assert_eq!(sentence("Remember that  "), None);
    }

    #[test]
    fn the_offer_after_ask_needs_a_real_typed_sentence_and_keeps_its_project() {
        let ask = |line: &str| Ask::Request {
            request: line.into(),
        };
        let scope = MemoryScope::Project(akash_proto::PlaceId("lake".into()));
        let mut request = AskRequest {
            ask: ask("Remember this: Use  blue ink."),
            utc_offset_min: 0,
            compose_locally: false,
            beside: None,
            memory: None,
        };
        assert!(requested(&request).is_none());
        request.memory = Some(AskMemory {
            input: Pasted,
            scope: scope.clone(),
            related: Vec::new(),
        });
        assert!(requested(&request).is_none());
        request.memory.as_mut().unwrap().input = Typed;
        let fact = requested(&request).unwrap();
        assert_eq!(fact.sentence, "Use  blue ink.");
        assert_eq!(fact.scope, scope);
        for line in [
            "Remember this:",
            "The page says remember this: Use blue ink.",
        ] {
            request.ask = ask(line);
            assert!(requested(&request).is_none());
        }
    }
}
