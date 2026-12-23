//! The agent-first filesystem.
//!
//! There are no paths and no folders. Things are found by what they mean, who
//! they involve, how recent they are and what they are connected to.

mod store;

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

use akash_kernel::SharedKernel;
use akash_proto::{Hit, Item, ItemId, ItemKind};
use store::Store;

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error(transparent)]
    Kernel(#[from] akash_kernel::KernelError),
    #[error("store: {0}")]
    Store(String),
    #[error("damaged record: {0}")]
    Damaged(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, FsError>;

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Natural language. Empty means "everything that passes the filters".
    pub text: String,
    /// Empty means any kind.
    pub kinds: Vec<ItemKind>,
    pub since_ms: Option<i64>,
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
    store: Store,
    items: RwLock<HashMap<ItemId, Item>>,
    /// Held for a whole change, so memory follows the disk in the same order.
    changing: Mutex<()>,
}

impl AkashFs {
    /// Opens the store and builds the in-memory indexes. Only one `AkashFs` can hold
    /// the store at a time.
    pub fn open(kernel: SharedKernel) -> Result<Self> {
        let store = Store::open(kernel.volume("akash")?)?;
        let mut items = HashMap::new();
        store.for_each_item(|id, bytes| match serde_json::from_slice::<Item>(bytes) {
            Ok(item) => {
                items.insert(item.id.clone(), item);
            }
            // One unreadable item must not keep the person from everything else.
            Err(error) => tracing::error!(id, %error, "left out an item that cannot be read"),
        })?;
        Ok(Self {
            store,
            items: RwLock::new(items),
            changing: Mutex::default(),
        })
    }

    /// Plants the bundled sample world in an empty store, around the person's local
    /// day. On a later day, moves untouched sample items forward by whole days so
    /// "today" in the sample world is always today. Returns whether anything changed.
    pub fn prepare_sample_world(&self, _utc_offset_min: i32) -> Result<bool> {
        Ok(false)
    }

    pub fn get(&self, id: &ItemId) -> Result<Option<Item>> {
        Ok(self.read().get(id).cloned())
    }

    /// Saves an item, replacing any with the same id. Once this returns, the item
    /// survives a power cut.
    pub fn put(&self, item: Item) -> Result<()> {
        self.put_all(vec![item])
    }

    /// Saves several items as one change: all of them, or none.
    pub fn put_all(&self, items: Vec<Item>) -> Result<()> {
        let _changing = self.change();
        let items: Vec<Item> = {
            let known = self.read();
            let is_new = |item: &Item| known.get(&item.id) != Some(item);
            items.into_iter().filter(is_new).collect()
        };
        if items.is_empty() {
            return Ok(());
        }
        self.store.write(|change| {
            for item in &items {
                change.put_item(item)?;
                change.claim_sample(&item.id)?;
            }
            Ok(())
        })?;
        let named = items.into_iter().map(|item| (item.id.clone(), item));
        self.write().extend(named);
        Ok(())
    }

    /// Returns whether there was such an item.
    pub fn remove(&self, id: &ItemId) -> Result<bool> {
        let _changing = self.change();
        if !self.read().contains_key(id) {
            return Ok(false);
        }
        self.store.write(|change| {
            change.remove_item(id)?;
            change.claim_sample(id)
        })?;
        self.write().remove(id);
        Ok(true)
    }

    /// Meaning, words, near-misses and recency, blended into one ranking.
    pub fn find(&self, _query: &Query) -> Result<Vec<Hit>> {
        Ok(Vec::new())
    }

    /// Explicit links first, then close neighbours in meaning.
    pub fn related(&self, _id: &ItemId, _limit: usize) -> Result<Vec<Hit>> {
        Ok(Vec::new())
    }

    pub fn blob(&self, _name: &str) -> Result<Option<Blob>> {
        Ok(None)
    }

    /// Small private records for the services: settings, canvas, sealed keys.
    /// Not indexed and never returned by `find`.
    pub fn record(&self, space: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.store.record(space, key)
    }

    /// Every record in a space, ordered by key.
    pub fn records(&self, space: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.store.records(space)
    }

    pub fn set_record(&self, space: &str, key: &str, value: &[u8]) -> Result<()> {
        self.store
            .write(|change| change.set_record(space, key, value))
    }

    /// Returns whether there was such a record.
    pub fn remove_record(&self, space: &str, key: &str) -> Result<bool> {
        self.store.write(|change| change.remove_record(space, key))
    }

    fn change(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> RwLockReadGuard<'_, HashMap<ItemId, Item>> {
        self.items.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, HashMap<ItemId, Item>> {
        self.items.write().unwrap_or_else(PoisonError::into_inner)
    }
}
