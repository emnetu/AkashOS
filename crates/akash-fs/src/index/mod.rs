//! Every item in memory, arranged to be found by words, by meaning and by links.

mod find;
mod related;
mod why;

use std::collections::{BTreeMap, HashMap};

use akash_proto::{Hit, Item, ItemId, Relation};

use crate::{
    Result,
    describe::{Field, moment, passages, pieces},
    meaning::{Direction, Meaning, closeness},
    vocabulary::Vocabulary,
    words::{is_filler, words},
};

/// How many hits there are when nobody says.
const USUAL: usize = 12;
const DAY: f32 = 86_400_000.0;

pub(crate) struct Index {
    meaning: Meaning,
    vocabulary: Vocabulary,
    /// Ordered, so that sums over all of them come out the same after a restart.
    entries: BTreeMap<ItemId, Entry>,
    /// What links to an item. The item itself may be missing.
    linked_from: HashMap<ItemId, Vec<(ItemId, Relation)>>,
    /// Goes up with every change.
    pub revision: u64,
}

struct Entry {
    item: Item,
    /// When it matters, from and until.
    moment: (i64, i64),
    /// Its words in reading order.
    said: Vec<(u32, Field)>,
    /// What its passages mean.
    directions: Vec<Direction>,
}

impl Index {
    pub fn new(items: Vec<Item>) -> Result<Self> {
        let mut index = Self {
            meaning: Meaning::load()?,
            vocabulary: Vocabulary::default(),
            entries: BTreeMap::new(),
            linked_from: HashMap::new(),
            revision: 0,
        };
        index.insert(items);
        Ok(index)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &ItemId) -> Option<&Item> {
        self.entries.get(id).map(|entry| &entry.item)
    }

    pub fn insert(&mut self, items: Vec<Item>) {
        self.revision += 1;
        let texts: Vec<Vec<String>> = items.iter().map(passages).collect();
        let mut directions = self.meaning.of_all(&texts.concat()).into_iter();
        for (item, texts) in items.into_iter().zip(texts) {
            self.remove(&item.id);
            for link in &item.links {
                let from = self.linked_from.entry(link.to.clone()).or_default();
                from.push((item.id.clone(), link.relation));
            }
            let entry = Entry {
                moment: moment(&item),
                said: self.learn(&item),
                directions: directions.by_ref().take(texts.len()).collect(),
                item,
            };
            self.entries.insert(entry.item.id.clone(), entry);
        }
    }

    pub fn remove(&mut self, id: &ItemId) {
        let Some(entry) = self.entries.remove(id) else {
            return;
        };
        self.revision += 1;
        for (word, field) in entry.said {
            self.vocabulary.forget(word, field);
        }
        for link in &entry.item.links {
            if let Some(from) = self.linked_from.get_mut(&link.to) {
                from.retain(|(source, _)| source != id);
                if from.is_empty() {
                    self.linked_from.remove(&link.to);
                }
            }
        }
    }

    fn learn(&mut self, item: &Item) -> Vec<(u32, Field)> {
        let mut said = Vec::new();
        let mut say = |plain: &str, field| {
            let word = self.vocabulary.learn(plain, field, &self.meaning);
            said.push((word, field));
        };
        for piece in pieces(item) {
            let words = words(&piece.text);
            for (i, word) in words.iter().enumerate() {
                let field = match piece.field {
                    field if field.is_person() && word.at.start >= piece.name.len() => Field::Role,
                    field => field,
                };
                if !is_filler(&word.plain) {
                    say(&word.plain, field);
                }
                // "Check-in" is also "checkin".
                if let Some(next) = words.get(i + 1)
                    && piece.text[word.at.end..next.at.start] == *"-"
                {
                    say(&format!("{}{}", word.plain, next.plain), field);
                }
            }
        }
        said
    }

    /// Everything this links to, then everything that links to it.
    fn links<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = (&'a Entry, Relation, bool)> {
        let out = item
            .links
            .iter()
            .map(|link| (&link.to, link.relation, true));
        let back = self.linked_from.get(&item.id).into_iter().flatten();
        let back = back.map(|(from, relation)| (from, *relation, false));
        out.chain(back).filter_map(|(id, relation, is_out)| {
            let entry = self.entries.get(id)?;
            (entry.item.id != item.id).then_some((entry, relation, is_out))
        })
    }
}

impl Entry {
    /// 1 now, and half as much for every `days` away from it, before or after.
    fn freshness(&self, now_ms: i64, days: f32) -> f32 {
        let (from, until) = self.moment;
        let away = from
            .saturating_sub(now_ms)
            .max(now_ms.saturating_sub(until));
        0.5f32.powf(away.max(0) as f32 / DAY / days)
    }

    /// How close its closest passage is to a direction.
    fn nearest(&self, direction: &Direction) -> f32 {
        self.directions
            .iter()
            .map(|passage| closeness(direction, passage))
            .fold(0.0, f32::max)
    }

    fn hit(&self, score: f32, why: Option<String>) -> Hit {
        Hit {
            item: self.item.clone(),
            score,
            why,
        }
    }
}
