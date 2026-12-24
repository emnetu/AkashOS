//! What the words in the asking field say about undoing, and about what happened.
//!
//! As with the settings, every single word has to be about that. "Undo the shift change"
//! names something else, and nobody should lose another change over it.

use akash_proto::{Deed, Offer, PastChange};
use leptos::prelude::*;

use super::{
    asked::{ASKING, has, only, words},
    past,
    saving::Saving,
    undo::Ahead,
};
use crate::{
    canvas::cards::format::Clock,
    world::{areas::Words, deeds::Said, state::World},
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Meant {
    /// Take back what was done last.
    Undo,
    /// Do again what was undone last.
    Redo,
    /// Have back what was just undone or deleted, or else how it was before.
    Back,
    /// See everything that happened.
    Changes,
}

const UNDO: &str = "Undo the last change";
pub const SEE: &str = "See what changed";

/// Finds out what undoing would do as soon as someone begins to ask for it, and again after
/// every change.
pub fn watch(world: World) {
    let saving = Saving::of(world);
    let text = world.asking.text;
    let asks = Memo::new(move |_| {
        let meant = text.with(|text| meant(&Words::new(text)));
        meant.is_some_and(|meant| meant != Meant::Changes)
    });
    Effect::new(move |_| {
        saving.follow();
        if asks.get() {
            saving.look_ahead();
        }
    });
}

pub fn offers(world: World, words: &Words) -> Option<Offer> {
    let meant = meant(words)?;
    let clock = Clock {
        now_ms: world.shell.now_ms.get(),
        offset_min: world.shell.offset_min,
    };
    let ahead = Saving::of(world).ahead();
    let said = world.said.get();
    offer(meant, said.as_ref(), ahead.as_ref(), &clock)
}

fn meant(typed: &Words) -> Option<Meant> {
    const AROUND: &[&str] = &[
        "again", "can", "could", "did", "do", "done", "has", "have", "how", "last", "latest",
        "more", "of", "once", "one", "step", "thing", "we", "what", "where",
    ];
    const BACK: &[&str] = &["back", "bring", "get", "recover", "restore", "take"];
    const CHANGED: &[&str] = &["changed", "changes", "happened", "history"];
    const SEEN: &[&str] = &[
        "lately",
        "list",
        "recent",
        "recently",
        "see",
        "show",
        "today",
        "yesterday",
    ];
    const UNDO: &[&str] = &["redo", "revert", "undo"];
    let text = typed.text.as_str();
    let words = words(text);
    let said: Vec<&str> = words.iter().map(String::as_str).collect();
    let (said, polite) = match said.as_slice() {
        ["can" | "could" | "would" | "will", "you", wish @ ..] => (wish, true),
        said => (said, false),
    };
    // Half a word is enough where it can hardly become another one.
    match said {
        [begun] if begun.len() > 2 && "undo".starts_with(begun) => return Some(Meant::Undo),
        [begun] if begun.len() > 3 && "history".starts_with(begun) => return Some(Meant::Changes),
        _ if text.len() > 2 && typed.fit(SEE) => return Some(Meant::Changes),
        _ => {}
    }
    if !only(said, &[AROUND, BACK, CHANGED, SEEN, UNDO]) {
        return None;
    }
    let undoes = has(said, &["undo", "revert"]) || has(said, &["take"]) && has(said, &["back"]);
    let returns = has(said, &["bring", "get", "put"]) && has(said, &["back"]);
    let twice = said.iter().filter(|word| **word == "undo").count() > 1;
    let wish = if twice || has(said, &["redo"]) {
        Meant::Redo
    } else if undoes {
        Meant::Undo
    } else if returns || has(said, &["recover", "restore"]) {
        Meant::Back
    } else {
        let mine = has(said, &["what"]) && has(said, &["i", "we"]) && has(said, &["did", "done"]);
        return (mine || has(said, CHANGED)).then_some(Meant::Changes);
    };
    // Who wants to know how, or means more than one step, chooses from the list.
    let first = said.first().is_some_and(|first| ASKING.contains(first));
    let asks = !polite && (first || text.contains('?'));
    let many = has(said, &["all", "changes", "everything"]);
    Some(if asks || many { Meant::Changes } else { wish })
}

/// The line for it, which says what would happen before anyone presses it.
fn offer(meant: Meant, said: Option<&Said>, ahead: Option<&Ahead>, clock: &Clock) -> Option<Offer> {
    let line = |label: &str, effect: String, deed: Deed| Offer {
        label: label.into(),
        effect,
        way_back: true,
        deed,
    };
    let undo = |label: &str, about: &PastChange, number: u64| {
        let change = Some(number);
        line(label, known_as(about, clock), Deed::Undo { change })
    };
    let nothing = |label: &str| line(label, SEE.into(), Deed::ShowHistory);
    Some(match meant {
        Meant::Changes => {
            let effect = "The newest first, with the way back";
            line(SEE, effect.into(), Deed::ShowHistory)
        }
        // The same as the button beside what was said.
        Meant::Undo if let Some((said, deed)) = said.and_then(|s| Some((s, s.undo.clone()?))) => {
            let what = said.before.as_ref().unwrap_or(&said.text);
            line(UNDO, what.trim_end_matches('.').into(), deed)
        }
        Meant::Undo => match ahead.map(|ahead| ahead.undo.as_ref()) {
            Some(Some(change)) => undo(UNDO, change, change.seq),
            Some(None) => nothing("Nothing left to undo"),
            None => {
                let effect = "Takes back what was done last";
                line(UNDO, effect.into(), Deed::Undo { change: None })
            }
        },
        Meant::Redo | Meant::Back => {
            let ahead = ahead?;
            // The service names what was undone only as long as nothing newer happened.
            let undone = ahead.again.as_ref();
            let deleted = |change: &&PastChange| meant == Meant::Back && change.removed;
            let last = undone.or_else(|| ahead.undo.as_ref().filter(deleted));
            match last.and_then(|change| Some((past::way_back(change)?, change))) {
                Some(((label, number), change)) => undo(label, change, number),
                None if meant == Meant::Back => {
                    return offer(Meant::Undo, said, Some(ahead), clock);
                }
                None => nothing("Nothing was undone just now"),
            }
        }
    })
}

/// "You deleted Lease draft", and with its day when that isn't today.
fn known_as(change: &PastChange, clock: &Clock) -> String {
    let told = past::told(change);
    let told = told.strip_suffix('.').unwrap_or(&told);
    match clock.days_away(change.at_ms) {
        0 => told.into(),
        _ => format!("{}: {told}", past::day(clock, change.at_ms)),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{Actor, HistoryTarget, ItemKind, Since};

    use super::*;

    const DAY: i64 = 86_400_000;
    /// Wednesday 23 December 2026, noon.
    const CLOCK: Clock = Clock {
        now_ms: 20_810 * DAY + DAY / 2,
        offset_min: 0,
    };

    fn change(seq: u64, sentence: &str) -> PastChange {
        PastChange {
            seq,
            at_ms: CLOCK.now_ms,
            by: Actor::Person,
            sentence: sentence.into(),
            name: Some("Lease draft".into()),
            target: HistoryTarget::Item {
                id: "lease".into(),
                kind: ItemKind::Note,
            },
            can_undo: true,
            removed: sentence.starts_with("Deleted"),
            since: None,
            undoes: None,
            bin_until_ms: None,
        }
    }

    /// Undone, by the change with this number.
    fn undone(change: PastChange, by: u64) -> PastChange {
        PastChange {
            since: Some(Since::Undone {
                at_ms: CLOCK.now_ms,
                by: Some(by),
            }),
            can_undo: false,
            ..change
        }
    }

    #[test]
    fn every_way_to_say_it_means_the_same() {
        let undo = "undo; und; Undo that; undo it, please; undo the last change; undo that again;
            undo what I just did; take it back; Can you undo that?; revert the last step";
        let redo = "redo; redo it; undo the undo";
        let back = "bring it back; put that back; could you get it back?; restore it";
        let changes = "what changed; what has changed; what did I change?; what did I do today;
            what happened yesterday; hist; history; show me the latest changes; see what ch;
            undo everything; undo my changes; how do I undo that?; what can I undo?;
            Can you show me what changed?; how can i get it back";
        for (said, expected) in [
            (undo, Meant::Undo),
            (redo, Meant::Redo),
            (back, Meant::Back),
            (changes, Meant::Changes),
        ] {
            for text in said.split(';').map(str::trim) {
                assert_eq!(meant(&Words::new(text)), Some(expected), "{text:?}");
            }
        }
    }

    #[test]
    fn whatever_is_about_something_else_undoes_nothing() {
        let others = "; un; red; the; under; don't undo that; undo the shift change;
            undo the last 3 changes; why did you undo that?; bring back my note about the lease;
            put the kettle on; take the bins out; what should I do today?; what do I have to do;
            what happened to the lease?; what can I change; again; back; go back; make a change";
        for text in others.split(';').map(str::trim) {
            assert_eq!(meant(&Words::new(text)), None, "{text:?}");
        }
    }

    fn offered(meant: Meant, said: Option<&Said>, ahead: Option<&Ahead>) -> Option<Offer> {
        offer(meant, said, ahead, &CLOCK)
    }

    fn number(offer: &Offer) -> Option<u64> {
        match offer.deed {
            Deed::Undo { change } => change,
            _ => None,
        }
    }

    #[test]
    fn undo_says_what_it_takes_back_and_does_what_the_key_does() {
        let ahead = Ahead {
            undo: Some(PastChange {
                at_ms: CLOCK.now_ms - DAY,
                ..change(4, "Deleted Lease draft")
            }),
            again: None,
        };
        let line = offered(Meant::Undo, None, Some(&ahead)).unwrap();
        assert_eq!(line.effect, "Yesterday: You deleted Lease draft");
        assert_eq!(number(&line), Some(4));

        let mut said = Said {
            text: "Text size is now 18. It was 15.".into(),
            undo: Some(Deed::Undo { change: Some(9) }),
            ..Said::default()
        };
        let line = offered(Meant::Undo, Some(&said), Some(&ahead)).unwrap();
        assert_eq!(line.effect, "Text size is now 18. It was 15");
        assert_eq!(number(&line), Some(9));
        said.before = Some("Before that: deleted Lease draft".into());
        let line = offered(Meant::Undo, Some(&said), Some(&ahead)).unwrap();
        assert_eq!(line.effect, "Before that: deleted Lease draft");

        // What was said may have no way back. Then the key takes the newest that has one.
        said.undo = None;
        let line = offered(Meant::Undo, Some(&said), Some(&ahead)).unwrap();
        assert_eq!(number(&line), Some(4));
        let line = offered(Meant::Undo, None, None).unwrap();
        assert_eq!(line.deed, Deed::Undo { change: None });
        let line = offered(Meant::Undo, None, Some(&Ahead::default())).unwrap();
        assert_eq!(line.label, "Nothing left to undo");
        assert_eq!(line.deed, Deed::ShowHistory);
    }

    #[test]
    fn back_means_what_just_went_and_otherwise_how_it_was() {
        let found = |meant: Meant, ahead: &Ahead| {
            let line = offered(meant, None, Some(ahead)).unwrap();
            (number(&line), line.label)
        };
        let is = |number: Option<u64>, label: &str| (number, label.to_owned());
        let mut ahead = Ahead {
            undo: Some(change(5, "Deleted Lease draft")),
            again: Some(undone(change(6, "Text size is now 18. It was 15"), 7)),
        };
        for meant in [Meant::Back, Meant::Redo] {
            assert_eq!(found(meant, &ahead), is(Some(7), "Bring it back"));
        }
        ahead.again = None;
        let nothing = is(None, "Nothing was undone just now");
        let label = "Put it back in your notes";
        assert_eq!(found(Meant::Back, &ahead), is(Some(5), label));
        assert_eq!(found(Meant::Redo, &ahead), nothing);
        ahead.undo = Some(change(7, "Changed Lease draft"));
        assert_eq!(found(Meant::Back, &ahead), is(Some(7), UNDO));
        assert_eq!(found(Meant::Redo, &ahead), nothing);
        // Nothing is offered before it's known what it would do.
        assert_eq!(offered(Meant::Back, None, None), None);
    }
}
