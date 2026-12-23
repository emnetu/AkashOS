//! What is kept, and how it stays kept: one `redb` database on one kernel volume.

use std::collections::HashMap;

use akash_kernel::{KernelError, Volume};
use akash_proto::{Item, ItemBody, ItemId};
use redb::{
    BackendError, Builder, Database, ReadableDatabase, ReadableTable, StorageBackend,
    TableDefinition, WriteTransaction,
};

use crate::{FsError, Result};

const ITEMS: TableDefinition<&str, &[u8]> = TableDefinition::new("items");
const RECORDS: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("records");
/// Every sample item ever planted, and whether the person has since made it theirs.
const SAMPLES: TableDefinition<&str, bool> = TableDefinition::new("samples");

const CACHE_BYTES: usize = 16 << 20;

pub(crate) struct Store {
    db: Database,
}

impl Store {
    pub fn open(volume: Box<dyn Volume>) -> Result<Self> {
        clear_unfinished_setup(&*volume)?;
        let db = Builder::new()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(OnVolume(volume))
            .map_err(broken)?;
        let store = Self { db };
        store.write(|change| {
            change.0.open_table(ITEMS).map_err(broken)?;
            change.0.open_table(RECORDS).map_err(broken)?;
            change.0.open_table(SAMPLES).map_err(broken)?;
            Ok(())
        })?;
        Ok(store)
    }

    /// Runs `work` as one change: afterwards all of it is on disk, or none of it.
    pub fn write<T>(&self, work: impl FnOnce(&Change) -> Result<T>) -> Result<T> {
        let change = Change(self.db.begin_write().map_err(broken)?);
        let done = work(&change)?;
        change.0.commit().map_err(broken)?;
        Ok(done)
    }

    /// Calls `each` with every stored item, still encoded.
    pub fn for_each_item(&self, mut each: impl FnMut(&str, &[u8])) -> Result<()> {
        let read = self.db.begin_read().map_err(broken)?;
        let items = read.open_table(ITEMS).map_err(broken)?;
        for entry in items.iter().map_err(broken)? {
            let (id, bytes) = entry.map_err(broken)?;
            each(id.value(), bytes.value());
        }
        Ok(())
    }

    /// Every sample item planted so far, and whether the person has made it theirs.
    pub fn samples(&self) -> Result<HashMap<ItemId, bool>> {
        let read = self.db.begin_read().map_err(broken)?;
        let samples = read.open_table(SAMPLES).map_err(broken)?;
        let entries = samples.iter().map_err(broken)?;
        entries
            .map(|entry| {
                let (id, theirs) = entry.map_err(broken)?;
                Ok((ItemId::from(id.value()), theirs.value()))
            })
            .collect()
    }

    pub fn record(&self, space: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let read = self.db.begin_read().map_err(broken)?;
        let records = read.open_table(RECORDS).map_err(broken)?;
        let found = records.get((space, key)).map_err(broken)?;
        Ok(found.map(|value| value.value().to_vec()))
    }

    pub fn records(&self, space: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let read = self.db.begin_read().map_err(broken)?;
        let records = read.open_table(RECORDS).map_err(broken)?;
        let mut found = Vec::new();
        for entry in records.range((space, "")..).map_err(broken)? {
            let (key, value) = entry.map_err(broken)?;
            let (in_space, key) = key.value();
            if in_space != space {
                break;
            }
            found.push((key.to_owned(), value.value().to_vec()));
        }
        Ok(found)
    }
}

/// A change in progress. Dropping it without finishing leaves the store as it was.
pub(crate) struct Change(WriteTransaction);

impl Change {
    pub fn put_item(&self, item: &Item) -> Result<()> {
        if !is_finite(item) {
            return Err(FsError::NotFinite(item.id.clone()));
        }
        let bytes = serde_json::to_vec(item)?;
        let mut items = self.0.open_table(ITEMS).map_err(broken)?;
        items
            .insert(item.id.as_str(), bytes.as_slice())
            .map_err(broken)?;
        Ok(())
    }

    pub fn remove_item(&self, id: &ItemId) -> Result<()> {
        let mut items = self.0.open_table(ITEMS).map_err(broken)?;
        items.remove(id.as_str()).map_err(broken)?;
        Ok(())
    }

    pub fn plant_sample(&self, item: &Item) -> Result<()> {
        self.put_item(item)?;
        let mut samples = self.0.open_table(SAMPLES).map_err(broken)?;
        samples.insert(item.id.as_str(), false).map_err(broken)?;
        Ok(())
    }

    /// Takes back a sample item as if it had never been planted.
    pub fn uproot_sample(&self, id: &ItemId) -> Result<()> {
        self.remove_item(id)?;
        let mut samples = self.0.open_table(SAMPLES).map_err(broken)?;
        samples.remove(id.as_str()).map_err(broken)?;
        Ok(())
    }

    /// If `id` is a sample item, it belongs to the person from now on.
    pub fn claim_sample(&self, id: &ItemId) -> Result<()> {
        let mut samples = self.0.open_table(SAMPLES).map_err(broken)?;
        let ours = samples
            .get(id.as_str())
            .map_err(broken)?
            .is_some_and(|theirs| !theirs.value());
        if ours {
            samples.insert(id.as_str(), true).map_err(broken)?;
        }
        Ok(())
    }

    pub fn set_record(&self, space: &str, key: &str, value: &[u8]) -> Result<()> {
        let mut records = self.0.open_table(RECORDS).map_err(broken)?;
        records.insert((space, key), value).map_err(broken)?;
        Ok(())
    }

    pub fn remove_record(&self, space: &str, key: &str) -> Result<bool> {
        let mut records = self.0.open_table(RECORDS).map_err(broken)?;
        let removed = records.remove((space, key)).map_err(broken)?;
        Ok(removed.is_some())
    }
}

/// JSON has no infinite numbers and writes `null` for them, without an error. At the next
/// start a metric with such a reading could not be read, and such a goal would be gone.
fn is_finite(item: &Item) -> bool {
    let ItemBody::Metric(metric) = &item.body else {
        return true;
    };
    let readings = metric.points.iter().map(|point| point.value);
    readings.chain(metric.goal).all(f64::is_finite)
}

/// When `redb` sets up a new volume it writes its signature last. If the power fails
/// before that, nothing was ever stored, yet `redb` would refuse the volume for good.
/// Such a volume is emptied so that setup can start over. One that holds anything
/// beyond the header is left for `redb` to judge.
fn clear_unfinished_setup(volume: &dyn Volume) -> Result<()> {
    const SIGNATURE: u64 = 9;
    const HEADER: u64 = 4096;
    let len = volume.len()?;
    let blank = |from: u64, to: u64| -> Result<bool> {
        let mut chunk = vec![0; 64 << 10];
        let mut at = from;
        while at < to {
            let part = &mut chunk[..(to - at).min(64 << 10) as usize];
            volume.read_at(at, part)?;
            if part.iter().any(|byte| *byte != 0) {
                return Ok(false);
            }
            at += part.len() as u64;
        }
        Ok(true)
    };
    if len > 0 && blank(0, SIGNATURE.min(len))? && blank(HEADER, len)? {
        volume.set_len(0)?;
    }
    Ok(())
}

fn broken(error: impl std::fmt::Display) -> FsError {
    FsError::Store(error.to_string())
}

#[derive(Debug)]
struct OnVolume(Box<dyn Volume>);

impl StorageBackend for OnVolume {
    fn len(&self) -> std::result::Result<u64, BackendError> {
        self.0.len().map_err(carried)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> std::result::Result<(), BackendError> {
        self.0.read_at(offset, out).map_err(carried)
    }

    fn set_len(&self, len: u64) -> std::result::Result<(), BackendError> {
        self.0.set_len(len).map_err(carried)
    }

    fn sync_data(&self) -> std::result::Result<(), BackendError> {
        self.0.sync().map_err(carried)
    }

    fn write(&self, offset: u64, data: &[u8]) -> std::result::Result<(), BackendError> {
        self.0.write_at(offset, data).map_err(carried)
    }
}

fn carried(error: KernelError) -> BackendError {
    match error {
        KernelError::Storage(io) => io.into(),
        other => BackendError::Other(Box::new(other)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    use akash_kernel::{Kernel, MemoryKernel};

    use super::*;

    /// Runs a hook before anything that changes the volume.
    struct Watched {
        volume: Box<dyn Volume>,
        before: Box<dyn Fn() + Send + Sync>,
    }

    impl std::fmt::Debug for Watched {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.volume.fmt(f)
        }
    }

    impl Volume for Watched {
        fn len(&self) -> akash_kernel::Result<u64> {
            self.volume.len()
        }
        fn set_len(&self, len: u64) -> akash_kernel::Result<()> {
            (self.before)();
            self.volume.set_len(len)
        }
        fn read_at(&self, offset: u64, out: &mut [u8]) -> akash_kernel::Result<()> {
            self.volume.read_at(offset, out)
        }
        fn write_at(&self, offset: u64, data: &[u8]) -> akash_kernel::Result<()> {
            (self.before)();
            self.volume.write_at(offset, data)
        }
        fn sync(&self) -> akash_kernel::Result<()> {
            (self.before)();
            self.volume.sync()
        }
    }

    /// Cuts the power before every single step the store takes on its volume, from the
    /// very first start on, and checks what comes back.
    #[test]
    fn finished_changes_survive_a_power_cut_at_any_moment() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let finished = Arc::new(AtomicU64::new(0));
        let cuts = Arc::new(AtomicU64::new(0));
        let volume = Watched {
            volume: kernel.volume("store").unwrap(),
            before: Box::new({
                let (kernel, finished, cuts) = (kernel.clone(), finished.clone(), cuts.clone());
                move || {
                    let after = kernel.after_power_cut(cuts.fetch_add(1, Ordering::Relaxed));
                    let store = Store::open(after.volume("store").unwrap())
                        .expect("the store opens after a power cut");
                    let finished = finished.load(Ordering::Relaxed);
                    let latest = store.record("test", "latest").unwrap();
                    let latest = latest.map_or(0, |v| u64::from_le_bytes(v.try_into().unwrap()));
                    assert!(
                        latest == finished || latest == finished + 1,
                        "{finished} changes were finished but the store holds {latest}"
                    );
                    assert_eq!(store.records("log").unwrap().len() as u64, latest);
                }
            }),
        };

        let store = Store::open(Box::new(volume)).unwrap();
        for n in 1..=12u64 {
            store
                .write(|change| {
                    change.set_record("log", &n.to_string(), &vec![n as u8; 9_000])?;
                    change.set_record("test", "latest", &n.to_le_bytes())
                })
                .unwrap();
            finished.store(n, Ordering::Relaxed);
        }
        drop(store);
        assert!(cuts.load(Ordering::Relaxed) > 50);
    }
}
