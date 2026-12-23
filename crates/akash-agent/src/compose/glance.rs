//! The launcher's answer while someone is still typing.
//!
//! It has to be useful early and then settle. A word in progress is read as the most
//! likely word it could become. That choice depends only on what still fits, so more
//! letters can rule a guess out but never bring back one that was dropped.

use std::sync::Arc;

use akash_proto::{Glance, Hit};

use crate::{
    gather::{Recent, Scope, Selection, world::World},
    intent::{
        Day,
        lexicon::{Sense, lexicon},
    },
};

const HITS: usize = 5;
const HEADLINE: usize = 110;

/// Words people start with. While one of these is still possible, wait.
const OPENERS: &[&str] = &[
    "what", "which", "when", "where", "who", "whose", "why", "how", "show", "find", "open", "give",
    "get", "can", "could", "please", "is", "are", "do", "does", "did", "have", "has", "any",
    "anything", "the", "my", "tell", "pull", "bring", "look", "list", "see", "let", "hey", "hello",
    "all", "am", "was", "will", "would", "should", "put", "need", "want", "this", "that", "there",
];

fn useful(sense: &Sense) -> f32 {
    match sense {
        Sense::Kind(_) => 0.97,
        Sense::Format => 0.96,
        Sense::State(_) => 0.93,
        Sense::Leans(_) | Sense::Shape(_) => 0.6,
        Sense::Pressing | Sense::Missed | Sense::Order(_) => 0.5,
        _ => 0.0,
    }
}

impl Selection {
    pub fn glance(
        world: &Arc<World>,
        query: &str,
        day: Day,
        recent: Option<&Recent>,
        seq: u32,
    ) -> Glance {
        let found = guess(world, query, day, recent)
            .unwrap_or_else(|| Self::read(world, "What needs me today?", day, None));
        found.into_glance(seq)
    }

    fn into_glance(self, seq: u32) -> Glance {
        let mut lines = self.lines().into_iter();
        let headline = lines.next().map(|line| {
            if line.chars().count() <= HEADLINE {
                line
            } else {
                super::text::shorten_to(&line, HEADLINE)
            }
        });
        let detail = lines.next();
        let suggestions = self.followups();
        Glance {
            seq,
            headline,
            detail,
            hits: self.best_hits(),
            suggestions,
            took_us: 0,
        }
    }

    /// The first of each kind before the second of any.
    fn best_hits(&self) -> Vec<Hit> {
        let mut hits = vec![];
        let most = self.groups.iter().map(|g| g.items.len()).max().unwrap_or(0);
        let mixed = matches!(
            self.scope,
            Scope::Briefing | Scope::Missed | Scope::Overview
        );
        if !mixed {
            return self.hits.iter().take(HITS).cloned().collect();
        }
        for rank in 0..most {
            for group in &self.groups {
                if let Some(&i) = group.items.get(rank)
                    && let Some(hit) = self.hits.iter().find(|h| h.item.id == self.item(i).id)
                    && hits.len() < HITS
                {
                    hits.push(hit.clone());
                }
            }
        }
        hits
    }
}

/// What a request in progress is about, or `None` when it is too early to say.
fn guess(world: &Arc<World>, query: &str, day: Day, recent: Option<&Recent>) -> Option<Selection> {
    let read = |request: &str| Selection::read(world, request, day, recent);
    let fits = |found: &Selection| !found.hits.is_empty() && found.gap.is_none();
    let query = query.trim_start();
    let typing = query.ends_with(|c: char| c.is_alphanumeric());
    if !typing {
        return Some(read(query)).filter(says_something);
    }
    let (head, last) = match query.rfind(|c: char| !c.is_alphanumeric()) {
        Some(at) => query.split_at(at + query[at..].chars().next().map_or(1, char::len_utf8)),
        None => ("", query),
    };
    let word = last.to_lowercase();
    let letters = word.chars().count();
    let before = read(head);
    let started = !head.trim().is_empty() && says_something(&before);
    // Whole words speak for themselves.
    let whole = lexicon()
        .exact(&word)
        .is_some_and(|senses| senses.iter().any(|s| useful(s) > 0.0))
        || letters > 2 && world.wrote(&word)
        || word.bytes().all(|b| b.is_ascii_digit());
    if whole {
        let found = read(query);
        if fits(&found) || letters > 3 {
            return Some(found);
        }
    }
    let naming = head
        .trim_end()
        .rsplit(' ')
        .next()
        .is_some_and(|w| matches!(w.to_lowercase().as_str(), "from" | "with" | "by" | "about"));
    let enough = if started && !naming { 3 } else { 2 };
    if letters >= enough {
        let opening = head.trim().is_empty() && OPENERS.iter().any(|w| w.starts_with(&word));
        if opening {
            return None;
        }
        for (candidate, _) in completions(world, &word).into_iter().take(6) {
            let found = read(&format!("{head}{candidate}"));
            if fits(&found) {
                return Some(found);
            }
        }
        // Long enough to mean something, and nothing fits: say so.
        let known = lexicon().starts(&word);
        if letters > 3 && !known {
            return Some(read(query)).filter(says_something);
        }
    }
    started.then_some(before)
}

/// Whether there is an answer, or at least a reason for not having one.
fn says_something(found: &Selection) -> bool {
    !found.hits.is_empty()
        || found
            .intent
            .clauses
            .iter()
            .any(|c| c.anchored() || c.when().is_some() || c.states().next().is_some())
}

fn completions(world: &World, typed: &str) -> Vec<(String, f32)> {
    let mut found = world.completions(typed);
    for (word, senses) in lexicon().words() {
        if word.starts_with(typed) {
            let worth = senses.iter().map(useful).fold(0.0, f32::max);
            found.push((word.to_owned(), worth));
        }
    }
    for (day, worth) in [
        ("today", 0.99),
        ("tomorrow", 0.98),
        ("yesterday", 0.9),
        ("this week", 0.7),
    ] {
        if day.starts_with(typed) {
            found.push((day.to_owned(), worth));
        }
    }
    found.retain(|(_, worth)| *worth > 0.0);
    found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found.dedup_by(|a, b| a.0 == b.0);
    found
}
