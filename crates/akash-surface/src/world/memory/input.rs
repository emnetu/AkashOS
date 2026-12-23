//! Only the field can say that a line was typed. An edit after a paste does not
//! turn the rest of the line into the person's own words.

use akash_proto::{Ask, AskMemory, MemoryInput, MemoryScope, Remember};
use leptos::{ev, prelude::*, task::spawn_local};

use super::{Book, World};
use crate::live;

pub(crate) fn edited(was: MemoryInput, trusted: bool, kind: Option<&str>) -> MemoryInput {
    match kind {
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

pub(super) fn remember(world: World, sentence: String) {
    let typed = world.asking.submitted.with_value(|sent| {
        sent.as_ref()
            .is_some_and(|(line, input)| own_words(line, *input, &sentence))
    });
    if world.sample || !typed {
        return world.trouble("I can only remember words you type in the asking field.");
    }
    if !akash_cards::typed_text(&sentence, 280) {
        return world.trouble("Use one plain sentence of up to 280 characters.");
    }
    let fact = Remember {
        sentence,
        scope: scope(world),
        related: Vec::new(),
        expires_ms: None,
    };
    let book = Book::of(world);
    book.write(book.remember(fact));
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
            Some("historyUndo"),
            None,
        ] {
            let line = edited(Typed, true, kind);
            assert_eq!(edited(line, true, Some("insertText")), Pasted);
            assert_eq!(edited(line, true, Some("deleteContentBackward")), Pasted);
        }
        assert_eq!(edited(Typed, false, Some("insertText")), Pasted);
        assert_eq!(edited(Typed, true, Some("insertCompositionText")), Typed);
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
}
