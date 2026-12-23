//! What is kept, and how it stays kept: one `redb` database on one kernel volume.

use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use akash_kernel::{OnVolume, Volume};
use akash_proto::{Item, ItemBody, ItemId};
use redb::{
    BackendError, Builder, CompactionMode, Database, ReadTransaction, ReadableDatabase,
    ReadableTable, StorageBackend, TableDefinition, TableHandle, WriteTransaction,
};

use crate::{FsError, LOGINS, MAX_ITEM_BYTES, Result, history, logins::Logins};

pub(crate) const ITEMS: TableDefinition<&str, &[u8]> = TableDefinition::new("items");
pub(crate) const RECORDS: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("records");
/// Every sample item ever planted, and whether the person has since made it theirs.
pub(crate) const SAMPLES: TableDefinition<&str, bool> = TableDefinition::new("samples");
/// Exists once no login is left anywhere in the volume, not even in its free parts.
const NO_LOGINS: TableDefinition<(), ()> = TableDefinition::new("no logins");
/// Takes up the free parts of the volume for a moment, to overwrite them.
const COVER: TableDefinition<u64, &[u8]> = TableDefinition::new("cover");

const CACHE_BYTES: usize = 16 << 20;

pub(crate) struct Store {
    opened: RwLock<Opened>,
    volume: Arc<dyn Volume>,
}

/// The database, from one time it is opened to the next.
struct Opened {
    db: Database,
    failed: Arc<AtomicBool>,
}

impl Opened {
    fn new(volume: &Arc<dyn Volume>) -> Result<Self> {
        let failed = Arc::new(AtomicBool::new(false));
        let volume = UntilFailure {
            volume: OnVolume::new(volume.clone())?,
            failed: failed.clone(),
        };
        let db = Builder::new()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(volume)
            .map_err(broken)?;
        Ok(Self { db, failed })
    }

    fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// Lets nothing through after a step that failed. `redb` gives up then anyway, and nothing
/// it still had to write may reach the volume once the database has been opened again.
#[derive(Debug)]
struct UntilFailure {
    volume: OnVolume,
    failed: Arc<AtomicBool>,
}

type Done<T> = std::result::Result<T, BackendError>;

impl UntilFailure {
    fn step<T>(&self, step: impl FnOnce(&OnVolume) -> Done<T>) -> Done<T> {
        if self.failed.load(Ordering::Acquire) {
            return Err(io::Error::other("an earlier step failed").into());
        }
        step(&self.volume).inspect_err(|_| self.failed.store(true, Ordering::Release))
    }
}

impl StorageBackend for UntilFailure {
    fn len(&self) -> Done<u64> {
        self.step(StorageBackend::len)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> Done<()> {
        self.step(|volume| volume.read(offset, out))
    }

    fn set_len(&self, len: u64) -> Done<()> {
        self.step(|volume| volume.set_len(len))
    }

    fn sync_data(&self) -> Done<()> {
        self.step(StorageBackend::sync_data)
    }

    fn write(&self, offset: u64, data: &[u8]) -> Done<()> {
        self.step(|volume| volume.write(offset, data))
    }
}

/// Opens both volumes. Earlier versions kept the logins with everything else, so they
/// move to their own on the first start.
pub(crate) fn open(
    volume: impl Fn(&str) -> akash_kernel::Result<Box<dyn Volume>>,
) -> Result<(Store, Logins)> {
    let mut store = Store::open(volume("akash")?)?;
    let logins = Logins::open(volume("logins")?)?;
    store.move_logins(&logins)?;
    if let Err(error) = store.clear_old_logins() {
        // It takes room for a moment. A full disk must not keep AkashOS from starting.
        tracing::warn!(%error, "could not clear old logins, the next start tries again");
    }
    Ok((store, logins))
}

impl Store {
    pub fn open(volume: Box<dyn Volume>) -> Result<Self> {
        let volume: Arc<dyn Volume> = volume.into();
        let opened = RwLock::new(Opened::new(&volume)?);
        let store = Self { opened, volume };
        store.write(|change| {
            let new = change.0.list_tables().map_err(broken)?.next().is_none();
            change.0.open_table(ITEMS).map_err(broken)?;
            change.0.open_table(RECORDS).map_err(broken)?;
            change.0.open_table(SAMPLES).map_err(broken)?;
            if new {
                change.0.open_table(NO_LOGINS).map_err(broken)?;
            }
            history::open_tables(change)
        })?;
        Ok(store)
    }

    fn move_logins(&self, logins: &Logins) -> Result<()> {
        let found = self.records(LOGINS)?;
        if found.is_empty() {
            return Ok(());
        }
        logins.change(|kept| kept.extend(found.iter().cloned()))?;
        // One by one. A part that is changed twice in one go keeps remains.
        for (key, _) in &found {
            self.write(|change| {
                change.0.delete_table(NO_LOGINS).map_err(broken)?;
                change.remove_record(LOGINS, key)
            })?;
        }
        Ok(())
    }

    /// Overwrites what earlier versions left of changed and removed logins in the free
    /// parts of the volume.
    fn clear_old_logins(&mut self) -> Result<()> {
        /// Nearly fills a page, the smallest part there is, so that each entry takes one.
        const FILL: [u8; 3_000] = [0; 3_000];
        /// Enough to also close the gaps that writing the others leaves.
        const SPARE: usize = 64;
        let is_clear = {
            let read = self.read()?;
            let mut tables = read.list_tables().map_err(broken)?;
            tables.any(|table| table.name() == NO_LOGINS.name())
        };
        if is_clear {
            return Ok(());
        }
        let uncover = |change: &Change| change.0.delete_table(COVER).map_err(broken);
        self.write(uncover)?;
        let full = self.volume.len()?;
        self.write(|change| {
            let mut cover = change.0.open_table(COVER).map_err(broken)?;
            let (mut n, mut spare) = (0, SPARE);
            // The volume only grows once nothing in it is free.
            while spare > 0 {
                cover.insert(n, FILL.as_slice()).map_err(broken)?;
                n += 1;
                spare -= usize::from(self.volume.len()? > full);
            }
            Ok(())
        })?;
        // Moves the last pages into the gaps before them.
        self.compact()?;
        self.write(uncover)?;
        self.compact()?;
        self.write(|change| change.0.open_table(NO_LOGINS).map(drop).map_err(broken))
    }

    fn compact(&mut self) -> Result<()> {
        let opened = self
            .opened
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let done = opened.db.compact(CompactionMode::Balanced);
        done.map(drop).map_err(broken)
    }

    /// The database as it is open now. After a step on the volume has failed, as on a full
    /// disk, it does nothing any more, even once there is room again. So it is opened anew
    /// then, once the changes in progress are done with the old one.
    fn opened(&self) -> Result<RwLockReadGuard<'_, Opened>> {
        let opened = self.opened.read().unwrap_or_else(PoisonError::into_inner);
        if !opened.has_failed() {
            return Ok(opened);
        }
        drop(opened);
        let mut opened = self.opened.write().unwrap_or_else(PoisonError::into_inner);
        // Someone else may have been faster.
        if opened.has_failed() {
            *opened = Opened::new(&self.volume)?;
            tracing::warn!("opened the store again after a step on its volume failed");
        }
        Ok(RwLockWriteGuard::downgrade(opened))
    }

    /// Runs `work` as one change: afterwards all of it is on disk, or none of it. `work` has
    /// to do with the change alone and not come back to the store.
    pub fn write<T>(&self, work: impl FnOnce(&Change) -> Result<T>) -> Result<T> {
        let opened = self.opened()?;
        let change = Change(opened.db.begin_write().map_err(broken)?);
        let done = work(&change)?;
        change.0.commit().map_err(broken)?;
        Ok(done)
    }

    /// Everything as it is now, whatever changes meanwhile.
    pub fn read(&self) -> Result<ReadTransaction> {
        self.opened()?.db.begin_read().map_err(broken)
    }

    /// Calls `each` with every stored item, still encoded.
    pub fn for_each_item(&self, mut each: impl FnMut(&str, &[u8])) -> Result<()> {
        let read = self.read()?;
        let items = read.open_table(ITEMS).map_err(broken)?;
        for entry in items.iter().map_err(broken)? {
            let (id, bytes) = entry.map_err(broken)?;
            each(id.value(), bytes.value());
        }
        Ok(())
    }

    /// Every sample item planted so far, and whether the person has made it theirs.
    pub fn samples(&self) -> Result<HashMap<ItemId, bool>> {
        let read = self.read()?;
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
        let read = self.read()?;
        let records = read.open_table(RECORDS).map_err(broken)?;
        let found = records.get((space, key)).map_err(broken)?;
        Ok(found.map(|value| value.value().to_vec()))
    }

    pub fn records(&self, space: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let read = self.read()?;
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
pub(crate) struct Change(pub WriteTransaction);

impl Change {
    pub fn put_item(&self, item: &Item) -> Result<()> {
        if !is_finite(item) {
            return Err(FsError::NotFinite(item.id.clone()));
        }
        let bytes = serde_json::to_vec(item)?;
        if bytes.len() > MAX_ITEM_BYTES {
            return Err(FsError::TooLarge {
                id: item.id.clone(),
                bytes: bytes.len(),
            });
        }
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

pub(crate) fn broken(error: impl std::fmt::Display) -> FsError {
    FsError::Store(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        io,
        sync::atomic::{AtomicU64, Ordering},
    };

    use akash_kernel::{Kernel, MemoryKernel};
    use akash_proto::Note;

    use super::*;
    use crate::testing::{Step, Watched, login, logins_in, on_the_disk};

    /// Cuts the power before every single step the store takes on its volume, from the
    /// very first start on, and checks what comes back.
    #[test]
    fn finished_changes_survive_a_power_cut_at_any_moment() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let finished = Arc::new(AtomicU64::new(0));
        let cuts = Arc::new(AtomicU64::new(0));
        let volume = Watched {
            volume: kernel.volume("store").unwrap(),
            before: Arc::new({
                let (kernel, finished, cuts) = (kernel.clone(), finished.clone(), cuts.clone());
                move |_| {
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
                    Ok(())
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

    fn note(id: &str, len: usize) -> Item {
        Item {
            id: id.into(),
            title: "A note".into(),
            created_ms: 0,
            updated_ms: 0,
            tags: Vec::new(),
            links: Vec::new(),
            sample: false,
            body: ItemBody::Note(Note {
                text: "n".repeat(len),
            }),
        }
    }

    /// What a store of an earlier version should still hold after some busy days.
    #[derive(Debug, Default, PartialEq)]
    struct Kept {
        logins: BTreeMap<String, Vec<u8>>,
        items: BTreeMap<String, Vec<u8>>,
        canvas: Option<Vec<u8>>,
    }

    impl Kept {
        fn read(store: &Store, logins: &Logins) -> Self {
            let mut items = BTreeMap::new();
            store
                .for_each_item(|id, bytes| {
                    items.insert(id.into(), bytes.into());
                })
                .unwrap();
            Self {
                logins: logins.read(Clone::clone),
                items,
                canvas: store.record("canvas", "now").unwrap(),
            }
        }

        fn login_numbers(&self) -> BTreeSet<u32> {
            self.logins
                .values()
                .flat_map(|login| logins_in(login))
                .collect()
        }
    }

    /// A store that has only been used by an earlier version.
    fn earlier_version(kernel: &MemoryKernel, luck: u64) -> Kept {
        let store = Store::open(kernel.volume("akash").unwrap()).unwrap();
        store
            .write(|change| change.0.delete_table(NO_LOGINS).map_err(broken))
            .unwrap();
        let mut kept = Kept::default();
        work_for_a_while(&store, luck, 0, &mut kept);
        kept
    }

    /// As earlier versions did, this keeps the logins with everything else. They are
    /// numbered from `first`.
    fn work_for_a_while(store: &Store, mut luck: u64, first: u32, kept: &mut Kept) {
        let mut random = move |below: usize| {
            luck = luck
                .wrapping_mul(0x5851_f42d_4c95_7f2d)
                .wrapping_add(0x1405_7b7e_f767_814f);
            (luck >> 33) as usize % below
        };
        for n in first..first + 10 + random(50) as u32 {
            let provider = ["chatgpt-registration", "claude", "copilot", "gpt"][random(4)];
            let id = format!("note-{}", random(10));
            store
                .write(|change| match random(8) {
                    0..3 => {
                        kept.logins.insert(provider.into(), login(n));
                        change.set_record(LOGINS, provider, &login(n))
                    }
                    3 => {
                        kept.logins.remove(provider);
                        change.remove_record(LOGINS, provider).map(drop)
                    }
                    4 | 5 => {
                        let canvas = vec![b'c'; random(8_000)];
                        change.set_record("canvas", "now", &canvas)?;
                        kept.canvas = Some(canvas);
                        Ok(())
                    }
                    6 => {
                        let note = note(&id, random(8_000));
                        change.put_item(&note)?;
                        kept.items.insert(id, serde_json::to_vec(&note).unwrap());
                        Ok(())
                    }
                    _ => {
                        kept.items.remove(&id);
                        change.remove_item(&ItemId::from(id.as_str()))
                    }
                })
                .unwrap();
        }
    }

    #[test]
    fn the_first_start_leaves_no_trace_of_logins_kept_by_earlier_versions() {
        let mut with_traces = 0;
        for luck in 0..60 {
            let kernel = MemoryKernel::new(0).unwrap();
            let mut kept = earlier_version(&kernel, luck);
            let current = kept.login_numbers();
            with_traces += usize::from(!on_the_disk(&kernel, "akash").is_subset(&current));

            let (store, logins) = open(|name| kernel.volume(name)).unwrap();
            assert_eq!(Kept::read(&store, &logins), kept);
            assert_eq!(on_the_disk(&kernel, "akash"), BTreeSet::new());
            assert_eq!(on_the_disk(&kernel, "logins"), current);
            drop((store, logins));
            assert_eq!(on_the_disk(&kernel, "akash"), BTreeSet::new());

            // Someone goes back to the earlier version, which has none of the logins.
            let store = Store::open(kernel.volume("akash").unwrap()).unwrap();
            let moved = std::mem::take(&mut kept.logins);
            work_for_a_while(&store, luck, 100, &mut kept);
            drop(store);
            if kept.logins.is_empty() {
                continue;
            }
            kept.logins = moved.into_iter().chain(kept.logins).collect();
            let (store, logins) = open(|name| kernel.volume(name)).unwrap();
            assert_eq!(Kept::read(&store, &logins), kept);
            assert_eq!(on_the_disk(&kernel, "akash"), BTreeSet::new());
            assert_eq!(on_the_disk(&kernel, "logins"), kept.login_numbers());
        }
        assert!(with_traces > 10, "only {with_traces} stores had traces");
    }

    #[test]
    fn moving_the_logins_survives_a_power_cut_at_any_moment() {
        let cuts = Arc::new(AtomicU64::new(0));
        for luck in 0..2 {
            let kernel = Arc::new(MemoryKernel::new(0).unwrap());
            let kept = Arc::new(earlier_version(&kernel, luck));
            let steps = Arc::new(AtomicU64::new(luck));
            let watched = |name: &str| -> akash_kernel::Result<Box<dyn Volume>> {
                let (from, kept) = (kernel.clone(), kept.clone());
                let (steps, cuts) = (steps.clone(), cuts.clone());
                Ok(Box::new(Watched {
                    volume: kernel.volume(name)?,
                    before: Arc::new(move |step| {
                        let step_no = steps.fetch_add(1, Ordering::Relaxed);
                        // By now each write since the last time may have arrived or not.
                        if !matches!(step, Step::Sync) {
                            return Ok(());
                        }
                        cuts.fetch_add(1, Ordering::Relaxed);
                        let after = from.after_power_cut(step_no);
                        let (store, logins) = open(|name| after.volume(name)).unwrap();
                        assert_eq!(Kept::read(&store, &logins), *kept);
                        assert_eq!(on_the_disk(&after, "akash"), BTreeSet::new());
                        assert_eq!(on_the_disk(&after, "logins"), kept.login_numbers());
                        Ok(())
                    }),
                }))
            };
            drop(open(watched).unwrap());
        }
        assert!(cuts.load(Ordering::Relaxed) > 50);
    }

    #[test]
    fn a_full_disk_puts_off_clearing_old_logins_but_not_the_start() {
        let mut put_off = 0;
        for luck in 0..6 {
            let kernel = MemoryKernel::new(0).unwrap();
            let kept = earlier_version(&kernel, luck);
            let full = |name: &str| -> akash_kernel::Result<Box<dyn Volume>> {
                let volume = kernel.volume(name)?;
                let room = volume.len()?;
                let is_store = name == "akash";
                Ok(Box::new(Watched {
                    volume,
                    before: Arc::new(move |step| match step {
                        // Some file systems give a file any length and fail once it is used.
                        Step::SetLen(len) if is_store && len > room && luck % 2 == 0 => {
                            Err(io::Error::from(io::ErrorKind::StorageFull).into())
                        }
                        Step::Write(end) if is_store && end > room => {
                            Err(io::Error::from(io::ErrorKind::StorageFull).into())
                        }
                        _ => Ok(()),
                    }),
                }))
            };
            let (store, logins) = open(full).unwrap();
            assert_eq!(Kept::read(&store, &logins), kept);
            store
                .write(|change| change.set_record("canvas", "now", b"small"))
                .unwrap();
            drop((store, logins));
            put_off += usize::from(!on_the_disk(&kernel, "akash").is_empty());

            let (store, logins) = open(|name| kernel.volume(name)).unwrap();
            assert_eq!(Kept::read(&store, &logins).items, kept.items);
            assert_eq!(on_the_disk(&kernel, "akash"), BTreeSet::new());
            assert_eq!(on_the_disk(&kernel, "logins"), kept.login_numbers());
        }
        assert!(put_off > 0);
    }

    /// A store on a volume that asks `before` ahead of every step.
    fn watched(
        kernel: &MemoryKernel,
        before: impl Fn(Step) -> akash_kernel::Result<()> + Send + Sync + 'static,
    ) -> Store {
        let volume = kernel.volume("store").unwrap();
        let before = Arc::new(before);
        Store::open(Box::new(Watched { volume, before })).unwrap()
    }

    fn save(store: &Store, value: &[u8]) -> Result<()> {
        store.write(|change| change.set_record("test", "latest", value))
    }

    fn latest(store: &Store) -> Vec<u8> {
        store.record("test", "latest").unwrap().unwrap()
    }

    #[test]
    fn a_full_disk_stops_only_what_needs_room_and_only_until_there_is_some() {
        let kernel = MemoryKernel::new(0).unwrap();
        let room = Arc::new(AtomicU64::new(u64::MAX));
        let store = watched(&kernel, {
            let room = room.clone();
            move |step| match step {
                Step::SetLen(end) | Step::Write(end) if end > room.load(Ordering::Relaxed) => {
                    Err(io::Error::from(io::ErrorKind::StorageFull).into())
                }
                _ => Ok(()),
            }
        });
        let long = vec![7; 8 << 20];
        save(&store, b"first").unwrap();

        room.store(store.volume.len().unwrap(), Ordering::Relaxed);
        for text in [b"second", b"third."] {
            let before = latest(&store);
            assert!(save(&store, &long).is_err());
            assert_eq!(latest(&store), before);
            save(&store, text).unwrap();
            assert_eq!(latest(&store), text);
        }

        assert!(save(&store, &long).is_err());
        room.store(u64::MAX, Ordering::Relaxed);
        save(&store, &long).unwrap();
        assert_eq!(latest(&store), long);
    }

    #[test]
    fn whichever_step_fails_the_next_change_is_kept() {
        const NEVER: u64 = u64::MAX;
        let value = |n: u8| vec![n; 300 << 10];
        let mut failures = 0;
        for fails in 0.. {
            let kernel = MemoryKernel::new(0).unwrap();
            let left = Arc::new(AtomicU64::new(NEVER));
            let store = watched(&kernel, {
                let left = left.clone();
                move |_| match left.fetch_sub(1, Ordering::Relaxed) {
                    0 => Err(io::Error::from(io::ErrorKind::StorageFull).into()),
                    _ => Ok(()),
                }
            });
            save(&store, &value(1)).unwrap();
            left.store(fails, Ordering::Relaxed);
            let saved = save(&store, &value(2));
            if left.swap(NEVER, Ordering::Relaxed) <= fails {
                saved.unwrap();
                break;
            }
            failures += 1;
            let now = latest(&store);
            assert!(now == value(2) || saved.is_err() && now == value(1));
            save(&store, &value(3)).unwrap();
            assert_eq!(latest(&store), value(3));
            drop(store);
            let store = Store::open(kernel.volume("store").unwrap()).unwrap();
            assert_eq!(latest(&store), value(3));
        }
        assert!(failures > 5, "only {failures} steps");
    }
}
