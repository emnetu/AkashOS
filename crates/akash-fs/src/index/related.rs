//! What belongs with an item: its links, its company, and what is like it.

use std::collections::HashMap;

use akash_proto::{Hit, Item, ItemBody, ItemId, Person, Relation};

use super::{Entry, Index, USUAL};
use crate::meaning::closeness;

impl Index {
    pub fn related(&self, id: &ItemId, limit: usize, now_ms: i64) -> Vec<Hit> {
        let limit = if limit == 0 { USUAL } else { limit };
        let Some(this) = self.entries.get(id) else {
            return Vec::new();
        };
        let mut found: HashMap<&ItemId, (f32, &Entry, String)> = HashMap::new();
        for (entry, relation, is_out) in self.links(&this.item) {
            let (score, why) = linked(relation, is_out);
            let known = found
                .entry(&entry.item.id)
                .or_insert_with(|| (0.0, entry, String::new()));
            if score > known.0 {
                *known = (score, entry, why.into());
            }
        }
        for entry in self.entries.values() {
            let id = &entry.item.id;
            if id == &this.item.id || found.contains_key(id) {
                continue;
            }
            let company = in_company(&this.item, &entry.item);
            let near = this.likeness(entry);
            let like = 0.6 * ((near - 0.16) / 0.49).clamp(0.0, 1.0);
            let (score, why) = match company {
                Some((score, why)) => (score + (0.7 - score) * like, why),
                None => (like, "Similar in meaning".into()),
            };
            if score >= 0.2 {
                found.insert(id, (score, entry, why));
            }
        }
        let mut found: Vec<(f32, &Entry, String)> = found.into_values().collect();
        // Of equals, what is closest to now.
        found.sort_by(|(a_score, a, _), (b_score, b, _)| {
            let fresh = |entry: &Entry| entry.freshness(now_ms, 14.0);
            b_score
                .total_cmp(a_score)
                .then_with(|| fresh(b).total_cmp(&fresh(a)))
                .then_with(|| a.item.id.cmp(&b.item.id))
        });
        found
            .into_iter()
            .take(limit)
            .map(|(score, entry, why)| entry.hit(score, Some(why)))
            .collect()
    }
}

impl Entry {
    /// How well two items cover what the other says. The average over their passages,
    /// because one word in both titles does not make them alike.
    fn likeness(&self, other: &Entry) -> f32 {
        let mut theirs = vec![0.0f32; other.directions.len()];
        let mut ours = 0.0;
        for passage in &self.directions {
            let mut nearest = 0.0f32;
            for (direction, their) in other.directions.iter().zip(&mut theirs) {
                let near = closeness(passage, direction);
                nearest = nearest.max(near);
                *their = their.max(near);
            }
            ours += nearest;
        }
        let ours = ours / self.directions.len().max(1) as f32;
        let theirs = theirs.iter().sum::<f32>() / theirs.len().max(1) as f32;
        (ours + theirs) / 2.0
    }
}

fn linked(relation: Relation, is_out: bool) -> (f32, &'static str) {
    match (relation, is_out) {
        (Relation::Attachment, true) => (1.0, "Attached here"),
        (Relation::Attachment, false) => (1.0, "Has this attached"),
        (Relation::PartOf, true) => (0.95, "This is a part of it"),
        (Relation::PartOf, false) => (0.95, "Part of this"),
        (Relation::About, true) => (0.95, "What this is about"),
        (Relation::About, false) => (0.95, "About this"),
        (Relation::FollowsUp, true) => (0.9, "Came before this"),
        (Relation::FollowsUp, false) => (0.9, "Follows up on this"),
        (Relation::Mentions, true) => (0.85, "Mentioned here"),
        (Relation::Mentions, false) => (0.8, "Mentions this"),
    }
}

/// What two items share besides their words.
fn in_company(this: &Item, other: &Item) -> Option<(f32, String)> {
    let same = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
    match (&this.body, &other.body) {
        (ItemBody::Email(a), ItemBody::Email(b)) if same(&a.thread, &b.thread) => {
            return Some((0.7, "Same conversation".into()));
        }
        (ItemBody::Media(a), ItemBody::Media(b)) if same(&a.album, &b.album) => {
            return Some((0.6, "Same album".into()));
        }
        (ItemBody::Todo(a), ItemBody::Todo(b)) if same(&a.project, &b.project) => {
            return Some((0.4, "Same project".into()));
        }
        _ => {}
    }
    let theirs = people(&other.body);
    let shared = people(&this.body)
        .into_iter()
        .find(|person| person.name != "You" && theirs.iter().any(|p| p.name == person.name))?;
    let why = match other.body {
        ItemBody::Email(_) => "Also from",
        ItemBody::File(_) => "Also by",
        _ => "Also with",
    };
    Some((0.45, format!("{why} {}", shared.name)))
}

fn people(body: &ItemBody) -> Vec<&Person> {
    match body {
        ItemBody::Email(email) => vec![&email.from],
        ItemBody::Event(event) => event.people.iter().collect(),
        ItemBody::File(file) => file.author.iter().collect(),
        _ => Vec::new(),
    }
}
