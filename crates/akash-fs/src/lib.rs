//! The agent-first filesystem.
//!
//! There are no paths and no folders. Things are found by what they mean, who
//! they involve, how recent they are and what they are connected to.

mod describe;
mod history;
mod index;
mod logins;
mod meaning;
mod media;
mod sample;
mod store;
#[cfg(test)]
mod testing;
mod vocabulary;
mod words;

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

use akash_kernel::SharedKernel;
use akash_proto::{Actor, Hit, Item, ItemId, ItemKind, PastChange};
use describe::said;
pub use history::By;
use index::{Entry, Index};
use logins::Logins;
use sample::Today;
use store::Store;

/// Errors end up in the log. The parser quotes what it was reading, so none of these
/// passes on its words, only the kind of damage and where it is.
#[derive(thiserror::Error)]
pub enum FsError {
    #[error(transparent)]
    Kernel(#[from] akash_kernel::KernelError),
    #[error("store: {0}")]
    Store(String),
    #[error("damaged record: {:?} error at line {}, column {}", .0.classify(), .0.line(), .0.column())]
    Damaged(serde_json::Error),
    #[error("{0} has a reading or a goal that is not a finite number")]
    NotFinite(ItemId),
    #[error("an item of {bytes} bytes is over the limit of {MAX_ITEM_BYTES}")]
    TooLarge { id: ItemId, bytes: usize },
}

impl From<serde_json::Error> for FsError {
    fn from(error: serde_json::Error) -> Self {
        Self::Damaged(error)
    }
}

impl fmt::Debug for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FsError({self})")
    }
}

pub type Result<T> = std::result::Result<T, FsError>;

/// The most that one item can take up, written as JSON. This only stops new ones: what
/// is in the store already can be read, whatever its size.
pub const MAX_ITEM_BYTES: usize = 8_000_000;

/// The space for sealed logins. Once a record in here is changed or removed, nothing of
/// what it held before is left in the data files.
pub const LOGINS: &str = "provider-credentials";

/// Telling words for a local comparison, without putting the text in the index.
pub fn search_terms(text: &str) -> Vec<String> {
    words::words(text)
        .into_iter()
        .filter(|word| !words::is_filler(&word.plain))
        .map(|word| words::stem(&word.plain))
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Natural language. Blank, or without a telling word as in "show me everything",
    /// means all that passes the filters, what is closest to now first. With a period set
    /// below, "today" and other words for a time only repeat it and do not count.
    pub text: String,
    /// Empty means any kind.
    pub kinds: Vec<ItemKind>,
    /// Leaves out what only mattered before this moment. An email matters when it was
    /// sent, an event while it lasts, an open todo when it is due, media when it was
    /// made, a metric over all its points, and anything else when it last changed.
    pub since_ms: Option<i64>,
    /// Leaves out what only matters from this moment on.
    pub until_ms: Option<i64>,
    /// 0 means the default of 12.
    pub limit: usize,
}

pub struct Blob {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Safe to share between threads. Reading never waits for a change to reach the disk.
pub struct AkashFs {
    kernel: SharedKernel,
    store: Store,
    logins: Logins,
    index: RwLock<Index>,
    /// Held for a whole change, so memory follows the disk in the same order.
    changing: Mutex<()>,
}

impl AkashFs {
    /// Opens the store and builds the in-memory indexes. Only one `AkashFs` can hold
    /// the store at a time.
    pub fn open(kernel: SharedKernel) -> Result<Self> {
        let (store, logins) = store::open(|name| kernel.volume(name))?;
        let mut items = Vec::new();
        store.for_each_item(|id, bytes| match serde_json::from_slice::<Item>(bytes) {
            Ok(mut item) => {
                // The key decides. Under a damaged id it would take another item's place.
                if item.id.as_str() != id {
                    tracing::error!(id, "gave an item with a damaged id its own back");
                    item.id = id.into();
                }
                items.push(item);
            }
            // One unreadable item must not keep the person from everything else.
            Err(error) => {
                let error = FsError::from(error);
                tracing::error!(id, %error, "left out an item that cannot be read");
            }
        })?;
        let fs = Self {
            kernel,
            store,
            logins,
            index: RwLock::new(Index::new()?),
            changing: Mutex::default(),
        };
        let entries = fs.understand(items);
        fs.write().insert(entries);
        Ok(fs)
    }

    /// Plants the bundled sample world in an empty store, around the person's local
    /// day. On a later day, moves untouched sample items forward by whole days so
    /// "today" in the sample world is always today. Returns whether anything changed.
    ///
    /// The world is written again for the day and only what differs is stored, so
    /// weekdays in the text keep up too, and so does a new version of AkashOS that
    /// ships other pictures or words. Whatever the person changed or removed is theirs
    /// and stays as they left it.
    pub fn prepare_sample_world(&self, utc_offset_min: i32) -> Result<bool> {
        let _changing = self.change();
        let planted = self.store.samples()?;
        let (changed, retired) = {
            let known = self.read();
            if planted.is_empty() && !known.is_empty() {
                return Ok(false);
            }
            let world = sample::world(&Today::new(self.kernel.now_ms(), utc_offset_min));
            let retired: Vec<ItemId> = planted
                .iter()
                .filter(|(id, theirs)| !**theirs && !world.iter().any(|item| item.id == **id))
                .map(|(id, _)| id.clone())
                .collect();
            let is_ours = |id: &ItemId| match planted.get(id) {
                Some(theirs) => !theirs,
                None => known.get(id).is_none(),
            };
            let changed: Vec<Item> = world
                .into_iter()
                .filter(|item| is_ours(&item.id) && known.get(&item.id) != Some(item))
                .collect();
            (changed, retired)
        };
        if changed.is_empty() && retired.is_empty() {
            return Ok(false);
        }
        self.store.write(|change| {
            changed
                .iter()
                .try_for_each(|item| change.plant_sample(item))?;
            retired.iter().try_for_each(|id| change.uproot_sample(id))
        })?;
        let entries = self.understand(changed);
        let mut index = self.write();
        index.insert(entries);
        for id in &retired {
            index.remove(id);
        }
        Ok(true)
    }

    /// Goes up whenever an item is saved, changed or removed, so that whoever keeps
    /// something worked out from the items knows when it is out of date. Ask for it
    /// before reading the items, not after. It starts over when the store is opened.
    pub fn revision(&self) -> u64 {
        self.read().revision
    }

    pub fn get(&self, id: &ItemId) -> Result<Option<Item>> {
        Ok(self.read().get(id).cloned())
    }

    /// Saves an item, replacing any with the same id. Once this returns, the item
    /// survives a power cut. A metric is refused when a reading or its goal is not a
    /// finite number, because that could not be read back. Anything over
    /// [`MAX_ITEM_BYTES`] is refused too, so whoever brings in mail shortens it first.
    ///
    /// An item is kept whole. For finding it, only its first 100 KB of text count, and
    /// only the first 200 of its tags and of its people.
    ///
    /// In the history this counts as done by AkashOS. What someone else does goes through
    /// [`AkashFs::by`].
    pub fn put(&self, item: Item) -> Result<()> {
        self.put_all(vec![item])
    }

    /// Saves several items as one change: all of them, or none. Where an id comes up
    /// more than once, the last item counts. Finding goes on meanwhile, but other
    /// changes wait, so thousands of items are better saved in several parts.
    pub fn put_all(&self, items: Vec<Item>) -> Result<()> {
        self.put_all_by(&Actor::AkashOs, items)
    }

    fn put_all_by(&self, actor: &Actor, items: Vec<Item>) -> Result<()> {
        let _changing = self.change();
        // Settled before leaving out what is stored already. Otherwise only the older
        // versions would be left, and one of them would be saved.
        let mut latest = BTreeMap::new();
        for item in items {
            latest.insert(item.id.clone(), item);
        }
        let items: Vec<Item> = {
            let known = self.read();
            let is_new = |item: &Item| known.get(&item.id) != Some(item);
            latest.into_values().filter(is_new).collect()
        };
        if items.is_empty() {
            return Ok(());
        }
        self.record_as(actor, |recording| {
            items.iter().try_for_each(|item| recording.put_item(item))
        })?;
        let entries = self.understand(items);
        self.write().insert(entries);
        Ok(())
    }

    /// Returns whether there was such an item.
    pub fn remove(&self, id: &ItemId) -> Result<bool> {
        Ok(self.remove_by(&Actor::AkashOs, id)?.is_some())
    }

    fn remove_by(&self, actor: &Actor, id: &ItemId) -> Result<Option<PastChange>> {
        let _changing = self.change();
        let Some(kind) = self.read().get(id).map(Item::kind) else {
            return Ok(None);
        };
        let seq = self.record_as(actor, |recording| recording.remove_item(id, kind))?;
        self.write().remove(id);
        self.past_change(seq)
    }

    /// Meaning, words, near-misses, people, links and recency, blended into one ranking,
    /// best first. Finding nothing is an answer too.
    ///
    /// A score near 1 says every word of the request. Around 0.5, about half of it is
    /// there, or all of it in other words. When nothing in the store reaches that, the
    /// hits are guesses, and there are at most three. Nothing under 0.3 is returned.
    /// Each hit says why it was found, except when the request has no telling word.
    pub fn find(&self, query: &Query) -> Result<Vec<Hit>> {
        Ok(self.read().find(query, self.kernel.now_ms()))
    }

    /// What belongs with an item: its links in both directions, then the rest of its
    /// conversation, album, project and people, then what is much like it. A limit of 0
    /// means 12. Nothing is related to an unknown id.
    pub fn related(&self, id: &ItemId, limit: usize) -> Result<Vec<Hit>> {
        Ok(self.read().related(id, limit, self.kernel.now_ms()))
    }

    /// The bytes behind [`akash_proto::Media::blob`], by that name.
    pub fn blob(&self, name: &str) -> Result<Option<Blob>> {
        Ok(media::picture(name).map(|picture| Blob {
            mime: media::MIME.into(),
            bytes: picture.bytes.into(),
        }))
    }

    /// Small private records for the services: settings, canvas, and logins in [`LOGINS`].
    /// Not indexed and never returned by `find`.
    pub fn record(&self, space: &str, key: &str) -> Result<Option<Vec<u8>>> {
        if space == LOGINS {
            return Ok(self.logins.read(|kept| kept.get(key).cloned()));
        }
        self.store.record(space, key)
    }

    /// Every record in a space, ordered by key.
    pub fn records(&self, space: &str) -> Result<Vec<(String, Vec<u8>)>> {
        if space == LOGINS {
            return Ok(self.logins.read(|kept| kept.clone().into_iter().collect()));
        }
        self.store.records(space)
    }

    pub fn set_record(&self, space: &str, key: &str, value: &[u8]) -> Result<()> {
        if space == LOGINS {
            return self.logins.change(|kept| {
                kept.insert(key.into(), value.into());
            });
        }
        self.store
            .write(|change| change.set_record(space, key, value))
    }

    /// Returns whether there was such a record.
    pub fn remove_record(&self, space: &str, key: &str) -> Result<bool> {
        if space == LOGINS {
            return self.logins.change(|kept| kept.remove(key).is_some());
        }
        self.store.write(|change| change.remove_record(space, key))
    }

    /// Works out what items say and mean, which takes far longer than storing them. In
    /// parts, because whoever searches meanwhile has to wait while words are learned.
    fn understand(&self, items: Vec<Item>) -> Vec<Entry> {
        const MOST_WORDS: usize = 50_000;
        let directions: Vec<_> = items
            .chunks(1_000)
            .flat_map(|items| self.read().directions(items))
            .collect();
        let mut entries = Vec::with_capacity(items.len());
        let (mut part, mut words) = (Vec::new(), 0);
        for (item, directions) in items.into_iter().zip(directions) {
            let said = said(&item);
            words += said.len();
            part.push((item, said, directions));
            if words >= MOST_WORDS {
                entries.extend(self.write().learn(std::mem::take(&mut part)));
                words = 0;
            }
        }
        entries.extend(self.write().learn(part));
        entries
    }

    fn change(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Index> {
        self.index.write().unwrap_or_else(PoisonError::into_inner)
    }
}
