//! Every item in memory, arranged to be found by words, by meaning and by links.

mod find;
mod related;
mod why;

use std::collections::{BTreeMap, HashMap};

use akash_proto::{Hit, Item, ItemId, Relation};

use crate::{
    Result,
    describe::{Field, moment, passages},
    meaning::{Direction, Meaning, closeness},
    vocabulary::Vocabulary,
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

/// An item with its words in reading order and what its passages mean.
pub(crate) type Understood = (Item, Vec<(String, Field)>, Vec<Direction>);

/// An item, ready to be found.
pub(crate) struct Entry {
    item: Item,
    /// When it matters, from and until.
    moment: (i64, i64),
    /// Its words in reading order.
    said: Vec<Said>,
    /// What its passages mean.
    directions: Vec<Direction>,
}

/// The number of a word and where it is said, in four bytes. Every search goes through
/// those of all items.
#[derive(Clone, Copy)]
struct Said(u32);

impl Said {
    fn new(word: u32, field: Field) -> Self {
        Self(word << 4 | field as u32)
    }

    fn word(self) -> u32 {
        self.0 >> 4
    }

    fn field(self) -> Field {
        Field::ALL[self.0 as usize & 15]
    }
}

impl Index {
    pub fn new() -> Result<Self> {
        Ok(Self {
            meaning: Meaning::load()?,
            vocabulary: Vocabulary::new(),
            entries: BTreeMap::new(),
            linked_from: HashMap::new(),
            revision: 0,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &ItemId) -> Option<&Item> {
        self.entries.get(id).map(|entry| &entry.item)
    }

    /// What the passages of each item mean.
    pub fn directions(&self, items: &[Item]) -> Vec<Vec<Direction>> {
        let texts: Vec<Vec<String>> = items.iter().map(passages).collect();
        let counts: Vec<usize> = texts.iter().map(Vec::len).collect();
        let texts: Vec<String> = texts.into_iter().flatten().collect();
        let mut directions = self.meaning.of_all(&texts).into_iter();
        let of_one = |count| directions.by_ref().take(count).collect();
        counts.into_iter().map(of_one).collect()
    }

    /// Takes note of the words that items say. They are not found before they are
    /// inserted.
    pub fn learn(&mut self, items: Vec<Understood>) -> Vec<Entry> {
        let mut learn = |(plain, field): (String, Field)| {
            Said::new(self.vocabulary.learn(&plain, field, &self.meaning), field)
        };
        items
            .into_iter()
            .map(|(item, said, directions)| Entry {
                moment: moment(&item),
                said: said.into_iter().map(&mut learn).collect(),
                directions,
                item,
            })
            .collect()
    }

    pub fn insert(&mut self, entries: Vec<Entry>) {
        self.revision += 1;
        for entry in entries {
            let id = &entry.item.id;
            self.remove(id);
            for link in &entry.item.links {
                let from = self.linked_from.entry(link.to.clone()).or_default();
                from.push((id.clone(), link.relation));
            }
            self.entries.insert(id.clone(), entry);
        }
    }

    pub fn remove(&mut self, id: &ItemId) {
        let Some(entry) = self.entries.remove(id) else {
            return;
        };
        self.revision += 1;
        for said in entry.said {
            self.vocabulary.forget(said.word(), said.field());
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
