//! What files, notes and photos say about themselves.

use akash_proto::{Item, ItemBody};

use super::{
    say::Said,
    text::{count, join, list, quoted, shorten, size, stopped, uncapital, unstopped},
};
use crate::{
    gather::{
        Answer, Group,
        facts::{sentences, split},
    },
    intent::{Asks, Clause, Order, words},
};

/// What people do when a file comes about, by stem.
const MAKING: &[&str] = &[
    "make", "write", "writ", "draw", "design", "creat", "send", "shar", "build", "author",
];

/// Two or three things are named. More are only counted.
fn named(items: &[&Item]) -> Option<String> {
    let titles: Vec<String> = items.iter().map(|i| quoted(&i.title)).collect();
    (titles.len() <= 3).then(|| join(&titles))
}

impl Answer {
    pub(super) fn media(&self, group: &Group, items: &[&Item]) -> Said {
        let mut albums: Vec<String> = vec![];
        for item in items {
            if let ItemBody::Media(m) = &item.body
                && let Some(album) = m.album.as_deref().map(quoted)
                && !albums.contains(&album)
            {
                albums.push(album);
            }
        }
        let Some((item, ItemBody::Media(m))) = items.first().map(|i| (i, &i.body)) else {
            return Said::default();
        };
        let at = m.place.as_deref().map(|p| {
            let place = p.strip_prefix("The ").map(|rest| format!("the {rest}"));
            format!(" at {}", place.unwrap_or_else(|| p.into()))
        });
        let day = self.day_of(item.updated_ms);
        let taken = format!("Taken {day}{}", at.unwrap_or_default());
        if items.len() == 1 {
            if group.clause.asks(Asks::When) || group.clause.asks(Asks::Where) {
                return Said::new(taken, m.caption.clone());
            }
            let yes = if self.intent.yes_no { "Yes: " } else { "" };
            return Said::new(format!("{yes}{}", m.caption), taken);
        }
        let yes = if self.intent.yes_no { "Yes, " } else { "" };
        let n = count(items.len(), "photo");
        match albums.as_slice() {
            [] => Said::new(format!("{yes}{n}"), None),
            [album] => Said::new(format!("{yes}{n} from {album}"), taken),
            many => {
                let albums = count(many.len(), "album");
                Said::new(format!("{yes}{n} in {albums}"), list(many))
            }
        }
    }

    pub(super) fn files(&self, group: &Group, items: &[&Item]) -> Said {
        let Some((item, ItemBody::File(f))) = items.first().map(|i| (i, &i.body)) else {
            return Said::default();
        };
        let clause = &group.clause;
        if items.len() > 1 {
            let newest = items.iter().max_by_key(|i| i.updated_ms).unwrap_or(item);
            let edited = self.day_of(newest.updated_ms);
            let n = count(items.len(), "file");
            let latest = format!("{} is the newest, edited {edited}", quoted(&newest.title));
            return if self.intent.yes_no {
                Said::new(format!("Yes, {n}"), latest)
            } else if let Some(names) = named(items).filter(|_| !clause.asks(Asks::HowMany)) {
                Said::new(names, format!("{n}, the newest edited {edited}"))
            } else {
                Said::new(n, latest)
            };
        }
        let deck = f.format.to_lowercase().contains("deck");
        let pages = f.pages.filter(|n| *n > 1);
        let pages = pages.map(|n| format!("{n} {}", if deck { "slides" } else { "pages" }));
        let author = f.author.as_ref().map(|p| self.called(&p.name));
        let from = author.as_ref().filter(|name| *name != "You");
        let from = from.map(|name| format!("from {name}"));
        let edited = format!("edited {}", self.day_of(item.updated_ms));
        let title = unstopped(&item.title);
        let about = shorten(&f.summary);
        if let Some(quantity) = self.quantity_in(clause, item) {
            return Said::new(quantity, format!("From {}", quoted(&item.title)));
        }
        let sized = matches!(clause.order, Some(Order::Biggest | Order::Smallest));
        if clause.asks(Asks::HowBig) || sized {
            let big = size(f.size_bytes);
            return Said::new(format!("{} is {big}", quoted(&item.title)), about)
                .headed(big, title.to_owned());
        }
        if clause.asks(Asks::When) {
            return Said::new(edited, about);
        }
        if (clause.asks(Asks::HowMany) || clause.asks(Asks::HowLong))
            && let Some(pages) = pages
        {
            return Said::new(pages, format!("{}, {edited}", quoted(&item.title)));
        }
        // "Who made it" is about its author. "Who has ordered" is about what is in it.
        let mut asked = words::read(&self.request).into_iter();
        let bare = clause.topics().next().is_none();
        let making = bare || asked.any(|w| MAKING.contains(&w.stem.as_str()));
        if clause.asks(Asks::Who)
            && making
            && let Some(author) = &author
        {
            return Said::new(format!("{author} made it"), about);
        }
        let facts: Vec<String> = pages.into_iter().chain(from).chain([edited]).collect();
        let facts = stopped(&facts.join(", "));
        let yes = if self.intent.yes_no { "Yes: " } else { "" };
        // The thing itself is the answer, so it is named large.
        Said::new(format!("{yes}{about}"), facts.clone()).headed(format!("{yes}{title}"), facts)
    }

    pub(super) fn notes(&self, group: &Group, items: &[&Item]) -> Said {
        let Some((item, ItemBody::Note(note))) = items.first().map(|i| (i, &i.body)) else {
            return Said::default();
        };
        let day = self.day_of(item.updated_ms);
        let clause = &group.clause;
        if items.len() > 1 {
            let n = count(items.len(), "note");
            let latest = format!("{} is the newest, written {day}", quoted(&item.title));
            return match named(items).filter(|_| !clause.asks(Asks::HowMany)) {
                Some(names) => Said::new(names, format!("{n}, the newest written {day}")),
                None => Said::new(n, latest),
            };
        }
        let from = format!("From {}, written {day}", quoted(&item.title));
        if clause.asks(Asks::When) {
            return Said::new(format!("Written {day}"), quoted(&item.title));
        }
        if let Some(quantity) = self.quantity_in(clause, item) {
            return Said::new(quantity, from);
        }
        let said = self
            .entries(clause, item, &note.text)
            .or_else(|| passage(clause, item, &note.text));
        match said {
            Some(said) => Said::new(said, from),
            None => Said::new(from, None),
        }
    }

    /// "Dusk, Second Window, Gloaming, Lampo and Moth": a note that is a list answers with
    /// what is on it, unless one entry in particular was asked about.
    fn entries(&self, clause: &Clause, item: &Item, text: &str) -> Option<String> {
        if !text.starts_with("- ") || says_more(clause, item, text) {
            return None;
        }
        let entries = text.lines().filter_map(|line| line.strip_prefix("- "));
        let names: Vec<String> = entries
            .enumerate()
            .filter_map(|(at, entry)| {
                let first = split(entry).into_iter().next()?;
                let name = unstopped(first.split(", ").next()?);
                let word = name.split_whitespace().next()?;
                let title = self.world.proper(word) || name.split(' ').skip(1).any(starts_big);
                Some(if at == 0 || title {
                    name.to_owned()
                } else {
                    uncapital(name)
                })
            })
            .collect();
        (names.len() > 1).then(|| list(&names))
    }
}

fn starts_big(word: &str) -> bool {
    word.starts_with(char::is_uppercase)
}

/// How often a sentence uses words that were asked about, leaving out what the title says
/// already.
fn worth(clause: &Clause, item: &Item, sentence: &str) -> f32 {
    let title = words::read(&item.title);
    let topics = clause.topics().filter(|p| {
        let says = |w: &words::Word| {
            p.echoes
                .iter()
                .any(|(e, sure)| *sure > 0.75 && *e == w.stem)
        };
        !title.iter().any(says)
    });
    let echoes: Vec<&(String, f32)> = topics.flat_map(|p| &p.echoes).collect();
    let sure = |w: &words::Word| {
        let hits = echoes.iter().filter(|(e, _)| *e == w.stem);
        hits.map(|(_, sure)| *sure).fold(0.0, f32::max)
    };
    words::read(sentence).iter().map(sure).sum()
}

fn says_more(clause: &Clause, item: &Item, text: &str) -> bool {
    let mut all = sentences(text).into_iter();
    all.any(|sentence| worth(clause, item, sentence) > 0.75)
}

/// The sentence that says the most about what was asked, or else how the note begins.
fn passage(clause: &Clause, item: &Item, text: &str) -> Option<String> {
    let mut best: Option<(f32, &str)> = None;
    for sentence in sentences(text) {
        let worth = worth(clause, item, sentence);
        if sentence.chars().count() < 160 && best.is_none_or(|(w, _)| worth > w) {
            best = Some((worth, sentence));
        }
    }
    best.map(|(_, sentence)| stopped(sentence))
}
