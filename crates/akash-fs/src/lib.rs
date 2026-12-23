//! The agent-first filesystem.
//!
//! There are no paths and no folders. Things are found by what they mean, who
//! they involve, how recent they are and what they are connected to.

use akash_kernel::SharedKernel;
use akash_proto::{Hit, Item, ItemId, ItemKind};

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

pub struct AkashFs {
    _kernel: SharedKernel,
}

impl AkashFs {
    /// Opens the store and builds the in-memory indexes.
    pub fn open(kernel: SharedKernel) -> Result<Self> {
        Ok(Self { _kernel: kernel })
    }

    /// Plants the bundled sample world in an empty store, around the person's local
    /// day. On a later day, moves untouched sample items forward by whole days so
    /// "today" in the sample world is always today. Returns whether anything changed.
    pub fn prepare_sample_world(&self, _utc_offset_min: i32) -> Result<bool> {
        Ok(false)
    }

    pub fn get(&self, _id: &ItemId) -> Result<Option<Item>> {
        Ok(None)
    }

    pub fn put(&self, _item: Item) -> Result<()> {
        Ok(())
    }

    pub fn remove(&self, _id: &ItemId) -> Result<bool> {
        Ok(false)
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
    pub fn record(&self, _space: &str, _key: &str) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    pub fn records(&self, _space: &str) -> Result<Vec<(String, Vec<u8>)>> {
        Ok(Vec::new())
    }

    pub fn set_record(&self, _space: &str, _key: &str, _value: &[u8]) -> Result<()> {
        Ok(())
    }

    pub fn remove_record(&self, _space: &str, _key: &str) -> Result<bool> {
        Ok(false)
    }
}
