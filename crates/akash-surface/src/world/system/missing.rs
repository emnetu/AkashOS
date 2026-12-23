//! What the words in the asking field say about something that was deleted: to see all of it,
//! or to have one thing back.
//!
//! With "restore", "bring back" or "deleted", a part of its name is enough, or what kind of
//! thing it is. Otherwise only the whole name counts: "Who is Mika?" is a question, and not
//! the wish to have a note about Mika back.

use std::cmp::Reverse;

use akash_proto::{Deed, HistoryTarget, ItemKind, Offer, PastChange};
use leptos::prelude::*;

use super::{
    asked::{ASKING, has, only, words},
    bin::Bin,
    past, recall,
    saving::Saving,
};
use crate::{
    canvas::cards::format::Clock,
    world::{areas::Words, state::World},
};

const SEE: &str = "See what's deleted";
/// How many things are offered at once.
const MOST: usize = 3;

#[rustfmt::skip]
const AROUND: &[&str] = &[
    "a", "about", "again", "an", "any", "anything", "by", "called", "find", "for", "from", "go",
    "happened", "have", "i", "in", "it", "its", "just", "last", "lately", "latest", "list",
    "look", "me", "my", "named", "now", "of", "old", "on", "one", "open", "our", "please",
    "recent", "recently", "recycle", "revert", "see", "show", "some", "something", "still",
    "that", "the", "there", "thing", "things", "this", "to", "today", "undo", "we", "went",
    "were", "wheres", "with", "yesterday", "you", "your",
];
const BACK: &[&str] = &["recover", "restore", "return", "undelete"];
const BY_MISTAKE: &[&str] = &["accident", "accidentally", "mistake", "oops"];
const DELETED: &[&str] = &["bin", "deleted", "deletion", "deletions", "trash"];
const HAVE: &[&str] = &[
    "bring", "get", "give", "have", "need", "put", "take", "want",
];
const LOST: &[&str] = &["disappeared", "gone", "lose", "lost", "missing", "removed"];

#[derive(Debug, Clone, PartialEq)]
enum Meant {
    /// See everything that is deleted.
    All,
    /// Have back what was deleted last.
    Newest,
    /// Have back what goes by these words.
    Like(Words),
    /// Everything that was said. It may be the name of something that is gone.
    Named(Vec<String>),
}

/// Looks into the bin when someone begins to type, and again when they ask for it.
pub fn watch(world: World) {
    let text = world.asking.text;
    let asks = Memo::new(move |_| {
        let meant = text.with(|text| meant(&Words::new(text)))?;
        Some(!matches!(meant, Meant::Named(_)))
    });
    Effect::new(move |_| {
        if asks
            .get()
            .is_some_and(|asks| asks || Bin::of(world).is_new())
        {
            Saving::of(world).look_in_bin();
        }
    });
}

pub fn offers(world: World, typed: &Words) -> Vec<Offer> {
    let Some(meant) = meant(typed) else {
        return Vec::new();
    };
    let clock = Clock {
        now_ms: world.shell.now_ms.get(),
        offset_min: world.shell.offset_min,
    };
    let bin = Bin::of(world);
    let is_known = bin.is_known.get();
    bin.items.with(|items| {
        let mut gone: Vec<_> = items.values().collect();
        gone.sort_by_key(|change| Reverse(change.seq));
        offered(&meant, is_known.then_some(gone.as_slice()), &clock)
    })
}

fn meant(typed: &Words) -> Option<Meant> {
    let words = words(&typed.text);
    let said: Vec<&str> = words.iter().map(String::as_str).collect();
    let first = *said.first()?;
    // "Bin it" throws something away, and "delete" is what someone wants to do.
    if let ["bin" | "trash", "it" | "that" | "this", ..] = said.as_slice() {
        return None;
    }
    let deletes = said.len() == 1 && "delete".starts_with(first);
    if typed.text.len() > 2 && typed.fit(SEE) && !deletes {
        return Some(Meant::All);
    }
    let undoes = has(&said, &["revert", "undo"]);
    let has_deleted = has(&said, &["delete"]) && (undoes || has(&said, &["did"]));
    let deleted = has_deleted || has(&said, DELETED);
    let returns = has(&said, &["back"]) && has(&said, HAVE);
    let returns = returns || has(&said, BACK) || has(&said, BY_MISTAKE);
    let lost = said.len() > 1 && has(&said, LOST);
    if !(deleted || returns || lost) {
        return Some(Meant::Named(words));
    }
    let known = [AROUND, ASKING, BACK, BY_MISTAKE, DELETED, HAVE, LOST];
    let known = |word: &str| only(&[word], &known) || matches!(word, "back" | "delete");
    let rest: Vec<_> = said.iter().copied().filter(|word| !known(word)).collect();
    if !rest.is_empty() {
        return Some(Meant::Like(Words::new(&rest.join(" "))));
    }
    if !deleted && !has(&said, &["undelete"]) {
        return None;
    }
    // Who wants to know how, or means more than one thing, chooses from the list.
    let polite = matches!(
        said.as_slice(),
        ["can" | "could" | "would" | "will", "you", ..]
    );
    let asks = !polite && (ASKING.contains(&first) || typed.text.contains('?'));
    let many = has(&said, &["all", "everything", "things"]);
    let wish = (returns || undoes) && !asks && !many;
    Some(if wish { Meant::Newest } else { Meant::All })
}

/// The lines for it. `gone` is what is deleted, the newest first, once that is known.
fn offered(meant: &Meant, gone: Option<&[&PastChange]>, clock: &Clock) -> Vec<Offer> {
    let line = |label: &str, effect: String, deed: Deed| Offer {
        label: label.into(),
        effect,
        way_back: true,
        deed,
    };
    let put_back = |change: &PastChange| {
        let told = past::told(change);
        let told = told.strip_suffix('.').unwrap_or(&told);
        let effect = format!("{told} {}", past::when(clock, change.at_ms));
        let change = Some(change.seq);
        line("Put it back", effect, Deed::Undo { change })
    };
    let all = match gone.map(<[_]>::len) {
        Some(0) => line("Nothing is deleted", recall::SEE.into(), Deed::ShowHistory),
        Some(1) => line(SEE, "One thing, with its way back".into(), Deed::ShowBin),
        Some(count) => {
            let effect = format!("{count} things, each with its way back");
            line(SEE, effect, Deed::ShowBin)
        }
        None => line(SEE, "Each with its way back".into(), Deed::ShowBin),
    };
    let gone = gone.unwrap_or_default();
    let (fitting, all): (Vec<_>, _) = match meant {
        Meant::All => (Vec::new(), Some(all)),
        Meant::Newest => (gone.iter().take(1).collect(), Some(all)),
        Meant::Like(words) => {
            let fits = |change: &&&PastChange| words.fit(&called(change));
            let fitting: Vec<_> = gone.iter().filter(fits).collect();
            let more = fitting.len() > MOST;
            (fitting, more.then_some(all))
        }
        Meant::Named(said) => {
            let is_it = |change: &&&PastChange| is_named(change, said);
            (gone.iter().filter(is_it).collect(), None)
        }
    };
    let lines = fitting.into_iter().take(MOST);
    lines.map(|change| put_back(change)).chain(all).collect()
}

/// Its name, and what people call something like it.
fn called(change: &PastChange) -> String {
    let kind = match change.target {
        HistoryTarget::Item { kind, .. } => match kind {
            ItemKind::Email => "emails mails letters messages",
            ItemKind::Note => "notes",
            ItemKind::Metric => "numbers charts metrics",
            ItemKind::Media => "photos pictures images videos recordings",
            ItemKind::Todo => "todos tasks",
            ItemKind::File => "files documents",
            ItemKind::Event => "events appointments meetings",
        },
        HistoryTarget::Pin { .. }
        | HistoryTarget::Setting { .. }
        | HistoryTarget::Memory { .. } => "",
    };
    format!("{} {kind}", change.name.as_deref().unwrap_or_default())
}

/// Whether the whole name was said, and nothing else that matters.
fn is_named(change: &PastChange, said: &[String]) -> bool {
    let name = words(change.name.as_deref().unwrap_or_default());
    let is_known = |word: &String| {
        let around = [AROUND, ASKING];
        name.contains(word) || around.iter().any(|words| words.contains(&word.as_str()))
    };
    !name.is_empty() && name.iter().all(|word| said.contains(word)) && said.iter().all(is_known)
}

#[cfg(test)]
mod tests {
    use akash_proto::Actor;

    use super::*;

    const DAY: i64 = 86_400_000;
    /// Wednesday 23 December 2026, noon.
    const CLOCK: Clock = Clock {
        now_ms: 20_810 * DAY + DAY / 2,
        offset_min: 0,
    };

    fn deleted(seq: u64, kind: ItemKind, name: &str) -> PastChange {
        PastChange {
            seq,
            at_ms: CLOCK.now_ms - DAY,
            by: Actor::Person,
            sentence: format!("Deleted {name}"),
            name: Some(name.into()),
            target: HistoryTarget::Item {
                id: name.into(),
                kind,
            },
            can_undo: true,
            removed: true,
            since: None,
            undoes: None,
            bin_until_ms: Some(CLOCK.now_ms + 29 * DAY),
        }
    }

    /// The numbers of the changes that would be undone, and "all" for the list of them.
    fn offers_for(text: &str, gone: &[PastChange]) -> String {
        let gone: Vec<_> = gone.iter().collect();
        let meant = meant(&Words::new(text));
        let lines = meant.map(|meant| offered(&meant, Some(&gone), &CLOCK));
        let lines = lines.unwrap_or_default().into_iter();
        let said = lines.map(|line| match line.deed {
            Deed::Undo { change } => change.unwrap().to_string(),
            Deed::ShowBin => "all".into(),
            deed => panic!("{deed:?}"),
        });
        said.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_is_gone_is_found_by_asking_for_it_the_way_people_do() {
        let gone = [
            deleted(9, ItemKind::Note, "Lease draft"),
            deleted(7, ItemKind::Email, "Rent for January"),
            deleted(5, ItemKind::Note, "Mika's birthday"),
        ];
        let table = [
            (
                "all",
                "deleted; what did I delete?; what did i delete yesterday; show me the trash;
                what's in the bin; recycle bin; what; see what's; Where is the bin?;
                can I undo a delete?; restore everything I deleted;
                how do I get back what I deleted?",
            ),
            (
                "9 all",
                "undo the delete; undelete it; bring back what I deleted;
                Could you restore what I deleted?; I deleted it by mistake",
            ),
            (
                "9",
                "restore lease; put my lease draft back; I deleted the lease by accident;
                lease draft; where is my lease draft?; what happened to the lease draft",
            ),
            ("9 5", "restore the note; I lost my notes"),
            ("5", "bring back my note about Mika"),
            ("7", "undelete the mail; undo rent for january"),
            // Something else is meant, or nothing that is gone goes by these words.
            (
                "",
                "; del; delete; delete the lease draft; bin it; restore it; bring it back;
                mistake; what's missing; lease; undo the lease; make a lease draft;
                who is Mika?; don't restore the lease draft; put the kettle back;
                bin folder; empty the bin",
            ),
        ];
        for (expected, texts) in table {
            for text in texts.split(';').map(str::trim) {
                assert_eq!(offers_for(text, &gone), expected, "{text:?}");
            }
        }
        let notes = [9, 8, 7, 6].map(|seq| deleted(seq, ItemKind::Note, "Lease draft"));
        assert_eq!(offers_for("restore my notes", &notes), "9 8 7 all");
    }

    #[test]
    fn a_line_says_what_comes_back_and_nothing_before_it_is_known() {
        let lease = deleted(9, ItemKind::Note, "Lease draft");
        let lines = |meant: Meant, gone: Option<&[&PastChange]>| {
            let lines = offered(&meant, gone, &CLOCK).into_iter();
            let said = lines.map(|line| format!("{}: {}", line.label, line.effect));
            said.collect::<Vec<_>>()
        };
        assert_eq!(
            lines(Meant::Newest, Some(&[&lease])),
            [
                "Put it back: You deleted Lease draft yesterday at 12:00",
                "See what's deleted: One thing, with its way back"
            ]
        );
        assert_eq!(
            lines(Meant::Newest, None),
            ["See what's deleted: Each with its way back"]
        );
        assert_eq!(
            lines(Meant::Newest, Some(&[])),
            ["Nothing is deleted: See what changed"]
        );
    }
}
