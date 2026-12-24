//! The checkpoints of one project: one `redb` database on a volume of its own, which no
//! terminal and no agent can reach.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, TryLockError,
        atomic::{AtomicBool, AtomicI64, Ordering::SeqCst},
    },
};

use akash_kernel::{Kernel, OnVolume, Room, Volume};
use redb::{
    Builder, Database, Durability, ReadOnlyTable, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, TableDefinition, WriteTransaction,
};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result, drive,
    marks::Marks,
    room::{Next, room_for},
    seal::{Keys, Name},
    tree::{Listing, Whole},
};

const ABOUT: TableDefinition<&str, &[u8]> = TableDefinition::new("about");
const PIECES: TableDefinition<&[u8; 32], &[u8]> = TableDefinition::new("pieces");
/// How much room each piece takes. Going through the pieces themselves would read all of
/// them.
const SIZES: TableDefinition<&[u8; 32], u32> = TableDefinition::new("sizes");
/// A checkpoint exists once it is in here, so it is always written last.
const CHECKPOINTS: TableDefinition<u64, &[u8]> = TableDefinition::new("checkpoints");
/// What a file became, and the newest checkpoint of what it was before.
const BECAME: TableDefinition<&[u8; 32], u64> = TableDefinition::new("became");

const KEY: &str = "key";
const NEXT: &str = "next";
const GOING: &str = "going";
const DRAFTS: &str = "drafts";
const GONE: &str = "gone";

/// With its seal and its name, a full piece just fits into 1 MiB, one page of the database.
pub(crate) const PIECE: usize = (1 << 20) - 128;
const CACHE_BYTES: usize = 8 << 20;

/// A file as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct File {
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
    pub pieces: Vec<Name>,
}

/// The description of a checkpoint.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Row {
    pub at_ms: i64,
    pub note: String,
    /// By path. `None` is a file that wasn't there.
    pub files: Vec<(String, Option<File>)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub became: Option<Name>,
    /// The person made or kept it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// All of the project, instead of some of its files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<Whole>,
}

impl Row {
    /// Those of its single files.
    pub fn pieces(&self) -> impl Iterator<Item = &Name> {
        let files = self.files.iter().filter_map(|(_, file)| file.as_ref());
        files.flat_map(|file| &file.pieces)
    }
}

/// The way from one checkpoint to another. While this is stored, the project can be a mixture
/// of both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Going {
    pub from: u64,
    pub to: u64,
    pub history: bool,
}

pub(crate) struct Store {
    volume: Arc<dyn Volume>,
    db: Database,
    failed: Arc<AtomicBool>,
    pub keys: Keys,
    /// Held while a whole project is saved or goes back. What is saved belongs to no
    /// checkpoint until the end, so nobody may tidy up meanwhile.
    pub saving: Mutex<Marks>,
    going_back: AtomicBool,
    /// How much room all pieces take, also those that no checkpoint needs any more.
    used: AtomicI64,
    /// The checkpoints that somebody looks at or went back to last.
    pub in_use: Mutex<Vec<u64>>,
    /// When there can be too much again.
    pub next: Mutex<Option<Next>>,
}

/// While this lives, the project goes back, so a marker that is there says nothing about an
/// interruption.
pub(crate) struct GoingBack<'a>(&'a AtomicBool);

impl Drop for GoingBack<'_> {
    fn drop(&mut self) {
        self.0.store(false, SeqCst);
    }
}

impl Store {
    /// `None` when nothing was ever kept for this project and `create` is false.
    pub fn open(kernel: &dyn Kernel, project: &str, create: bool) -> Result<Option<Self>> {
        let volume = kernel.volume(&format!("checkpoints-{project}"))?;
        if !create && volume.is_empty()? {
            return Ok(None);
        }
        let volume: Arc<dyn Volume> = Arc::from(volume);
        let on_volume = OnVolume::new(volume.clone())?;
        let failed = on_volume.failed();
        let db = Builder::new()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(on_volume)?;
        let write = db.begin_write()?;
        write.open_table(PIECES)?;
        let mut used = 0;
        for entry in write.open_table(SIZES)?.iter()? {
            used += room_for(entry?.1.value());
        }
        write.open_table(CHECKPOINTS)?;
        write.open_table(BECAME)?;
        let keys = {
            let mut about = write.open_table(ABOUT)?;
            let sealed = about.get(KEY)?.map(|sealed| sealed.value().to_vec());
            match sealed {
                Some(sealed) => Keys::open(kernel, project, &sealed)?,
                None => {
                    let (keys, sealed) = Keys::create(kernel, project)?;
                    about.insert(KEY, sealed.as_slice())?;
                    keys
                }
            }
        };
        write.commit()?;
        Ok(Some(Self {
            volume,
            db,
            failed,
            keys,
            saving: Mutex::default(),
            going_back: AtomicBool::default(),
            used: AtomicI64::new(used as i64),
            in_use: Mutex::default(),
            next: Mutex::default(),
        }))
    }

    /// After a disk error it does nothing any more until it is opened again.
    pub fn has_failed(&self) -> bool {
        self.failed.load(SeqCst)
    }

    /// The caller holds [`Self::saving`] all the while.
    pub fn go_back(&self) -> GoingBack<'_> {
        self.going_back.store(true, SeqCst);
        GoingBack(&self.going_back)
    }

    pub fn is_going_back(&self) -> bool {
        self.going_back.load(SeqCst)
    }

    /// `None` while someone saves the project or brings it back.
    pub fn try_saving(&self) -> Option<MutexGuard<'_, Marks>> {
        match self.saving.try_lock() {
            Ok(saving) => Some(saving),
            Err(TryLockError::Poisoned(saving)) => Some(saving.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// These stay until somebody looks at others.
    pub fn use_now(&self, checkpoints: [u64; 2]) {
        let mut in_use = self.in_use.lock().unwrap_or_else(PoisonError::into_inner);
        *in_use = checkpoints.into();
    }

    /// `None` where nobody can tell.
    pub fn room(&self) -> Option<Room> {
        self.volume.room().ok()
    }

    pub fn used(&self) -> u64 {
        self.used.load(SeqCst).try_into().unwrap_or(0)
    }

    /// How much one save may add now.
    pub fn may_add(&self) -> u64 {
        drive::may_add(self.room(), self.used())
    }

    /// The error for a save that would add this much, which is too much.
    pub fn short(&self, needs: u64) -> Error {
        self.room().map_or(Error::Full, |room| Error::Short {
            needs,
            free: room.free,
            last: drive::last(room),
        })
    }

    /// How many checkpoints there are.
    pub fn count(&self) -> Result<u64> {
        let rows = self.db.begin_read()?.open_table(CHECKPOINTS)?;
        Ok(rows.len()?)
    }

    /// Runs `work` as one atomic change. A failed final sync leaves durability
    /// unknown even if reopening the database shows the complete change.
    pub fn write<T>(&self, work: impl FnOnce(&Change) -> Result<T>) -> Result<T> {
        self.change(Durability::Immediate, work)
    }

    fn change<T>(
        &self,
        durability: Durability,
        work: impl FnOnce(&Change) -> Result<T>,
    ) -> Result<T> {
        let mut write = self.db.begin_write()?;
        write.set_durability(durability)?;
        let change = Change {
            write,
            keys: &self.keys,
            most: self.may_add(),
            grown: Cell::default(),
        };
        let done = work(&change)?;
        if !change.fits() {
            return Err(self.short(change.grown.get().unsigned_abs()));
        }
        let grown = change.grown.get();
        change.write.commit()?;
        self.used.fetch_add(grown, SeqCst);
        Ok(done)
    }

    /// Stores pieces ahead of the checkpoint that will need them. It makes them last.
    pub fn add(&self, pieces: &[(Name, Vec<u8>)]) -> Result<()> {
        self.change(Durability::None, |change| change.pieces(pieces))
    }

    /// The names of all pieces that are stored.
    pub fn names(&self) -> Result<HashSet<Name>> {
        let sizes = self.db.begin_read()?.open_table(SIZES)?;
        let names = sizes.iter()?;
        names.map(|entry| Ok(Name(*entry?.0.value()))).collect()
    }

    pub fn view(&self) -> Result<View<'_>> {
        let read = self.db.begin_read()?;
        Ok(View {
            keys: &self.keys,
            about: read.open_table(ABOUT)?,
            rows: read.open_table(CHECKPOINTS)?,
            pieces: read.open_table(PIECES)?,
            sizes: read.open_table(SIZES)?,
        })
    }

    /// The newest checkpoint of what `path` was before it became `now`.
    pub fn before(&self, path: &str, now: &[u8]) -> Result<Option<u64>> {
        let became = self.db.begin_read()?.open_table(BECAME)?;
        let found = became.get(&self.keys.name(&became_as(path, now)).0)?;
        Ok(found.map(|number| number.value()))
    }
}

/// All of it as it was at one moment, whatever is written or forgotten meanwhile.
pub(crate) struct View<'a> {
    keys: &'a Keys,
    about: ReadOnlyTable<&'static str, &'static [u8]>,
    rows: ReadOnlyTable<u64, &'static [u8]>,
    pieces: ReadOnlyTable<&'static [u8; 32], &'static [u8]>,
    sizes: ReadOnlyTable<&'static [u8; 32], u32>,
}

impl View<'_> {
    pub fn row(&self, number: u64) -> Result<Row> {
        let sealed = self.rows.get(number)?.ok_or(Error::Gone)?;
        unseal_row(self.keys, number, sealed.value())
    }

    /// The newest first.
    pub fn rows(&self) -> Result<Vec<(u64, Row)>> {
        let rows = self.rows.iter()?.rev();
        rows.map(|entry| {
            let (number, sealed) = entry?;
            let number = number.value();
            Ok((number, unseal_row(self.keys, number, sealed.value())?))
        })
        .collect()
    }

    pub fn going(&self) -> Result<Option<Going>> {
        let going = self.about.get(GOING)?;
        let going = going.map(|going| serde_json::from_slice(going.value()));
        going.transpose().map_err(|_| Error::Damaged)
    }

    /// How the names start of what was perhaps left half done in the project.
    pub fn drafts(&self) -> Result<Vec<String>> {
        let drafts = self.about.get(DRAFTS)?;
        let drafts = drafts.map(|drafts| serde_json::from_slice(drafts.value()));
        Ok(drafts
            .transpose()
            .map_err(|_| Error::Damaged)?
            .unwrap_or_default())
    }

    /// The newest checkpoint that had to make room for others.
    pub fn gone(&self) -> Result<Option<u64>> {
        Ok(self
            .about
            .get(GONE)?
            .and_then(|gone| to_number(gone.value())))
    }

    /// How much room each piece takes.
    pub fn sizes(&self) -> Result<HashMap<Name, u64>> {
        let sizes = self.sizes.iter()?.map(|entry| {
            let (name, sealed) = entry?;
            Ok((Name(*name.value()), room_for(sealed.value())))
        });
        sizes.collect()
    }

    pub fn piece(&self, name: &Name) -> Result<Vec<u8>> {
        let sealed = self.pieces.get(&name.0)?.ok_or(Error::Damaged)?;
        self.keys.unseal(name, sealed.value())
    }

    pub fn listing(&self, name: &Name) -> Result<Listing> {
        serde_json::from_slice(&self.piece(name)?).map_err(|_| Error::Damaged)
    }

    pub fn contents(&self, bytes: u64, pieces: &[Name]) -> Result<Vec<u8>> {
        let mut contents = Vec::with_capacity(bytes as usize);
        for name in pieces {
            contents.extend(self.piece(name)?);
        }
        Ok(contents)
    }
}

/// Everything here belongs to one change.
pub(crate) struct Change<'a> {
    write: WriteTransaction,
    keys: &'a Keys,
    /// See [`Store::may_add`].
    most: u64,
    /// By how much [`Store::used`] will be more.
    grown: Cell<i64>,
}

impl Change<'_> {
    /// Stores what isn't there yet.
    pub fn file(&self, contents: &[u8], executable: bool) -> Result<File> {
        let mut pieces = Vec::with_capacity(contents.len().div_ceil(PIECE));
        for piece in contents.chunks(PIECE) {
            let name = self.keys.name(&[piece]);
            if self.write.open_table(SIZES)?.get(&name.0)?.is_none() {
                self.pieces(&[(name, self.keys.seal(&name, piece))])?;
            }
            pieces.push(name);
        }
        Ok(File {
            bytes: contents.len() as u64,
            executable,
            pieces,
        })
    }

    fn fits(&self) -> bool {
        u64::try_from(self.grown.get()).map_or(true, |grown| grown <= self.most)
    }

    /// Those that don't fit are only counted, so that the error can say how much is needed.
    pub fn pieces(&self, pieces: &[(Name, Vec<u8>)]) -> Result<()> {
        let mut stored = self.write.open_table(PIECES)?;
        let mut sizes = self.write.open_table(SIZES)?;
        for (name, sealed) in pieces {
            if sizes.get(&name.0)?.is_none() {
                let size = sealed.len() as u32;
                self.grown.set(self.grown.get() + room_for(size) as i64);
                if !self.fits() {
                    continue;
                }
                sizes.insert(&name.0, size)?;
            }
            stored.insert(&name.0, sealed.as_slice())?;
        }
        Ok(())
    }

    /// Returns its number, which is never used again.
    pub fn checkpoint(&self, kernel: &dyn Kernel, row: &Row) -> Result<u64> {
        let mut about = self.write.open_table(ABOUT)?;
        let next = about.get(NEXT)?.and_then(|next| to_number(next.value()));
        let next = next.unwrap_or(0);
        // Starting from the time also keeps it unique when someone deletes the volume.
        let number = next.max(row.at_ms.try_into().unwrap_or(0));
        about.insert(NEXT, (number + 1).to_le_bytes().as_slice())?;
        self.describe(kernel, number, row)?;
        if let Some(name) = row.became {
            self.write.open_table(BECAME)?.insert(&name.0, number)?;
        }
        Ok(number)
    }

    pub fn row(&self, number: u64) -> Result<Row> {
        let rows = self.write.open_table(CHECKPOINTS)?;
        let sealed = rows.get(number)?.ok_or(Error::Gone)?;
        unseal_row(self.keys, number, sealed.value())
    }

    /// The number of the newest one.
    pub fn newest(&self) -> Result<Option<u64>> {
        let rows = self.write.open_table(CHECKPOINTS)?;
        Ok(rows.last()?.map(|(number, _)| number.value()))
    }

    /// Also instead of what stood there about this checkpoint.
    pub fn describe(&self, kernel: &dyn Kernel, number: u64, row: &Row) -> Result<()> {
        let bytes = serde_json::to_vec(row).map_err(|_| Error::Damaged)?;
        let sealed = self.keys.seal_row(kernel, number, &bytes)?;
        let mut rows = self.write.open_table(CHECKPOINTS)?;
        rows.insert(number, sealed.as_slice())?;
        Ok(())
    }

    /// Notes that a project is on its way back, or with `None` that it isn't any more.
    pub fn going(&self, going: Option<&Going>) -> Result<()> {
        let mut about = self.write.open_table(ABOUT)?;
        match going {
            Some(going) => {
                let going = serde_json::to_vec(going).map_err(|_| Error::Damaged)?;
                about.insert(GOING, going.as_slice())?;
            }
            None => drop(about.remove(GOING)?),
        }
        Ok(())
    }

    /// See [`View::drafts`].
    pub fn drafts(&self, drafts: &[String]) -> Result<()> {
        let mut about = self.write.open_table(ABOUT)?;
        if drafts.is_empty() {
            about.remove(DRAFTS)?;
            return Ok(());
        }
        let drafts = serde_json::to_vec(drafts).map_err(|_| Error::Damaged)?;
        about.insert(DRAFTS, drafts.as_slice())?;
        Ok(())
    }

    pub fn became(&self, path: &str, next: &[u8]) -> Name {
        self.keys.name(&became_as(path, next))
    }

    /// What only this checkpoint needed stays until [`Self::clear`].
    pub fn remove(&self, number: u64) -> Result<()> {
        let mut rows = self.write.open_table(CHECKPOINTS)?;
        let Some(sealed) = rows.remove(number)?.map(|sealed| sealed.value().to_vec()) else {
            return Ok(());
        };
        let row = unseal_row(self.keys, number, &sealed)?;
        if let Some(name) = row.became {
            let mut became = self.write.open_table(BECAME)?;
            if became
                .get(&name.0)?
                .is_some_and(|newest| newest.value() == number)
            {
                became.remove(&name.0)?;
            }
        }
        Ok(())
    }

    /// See [`View::gone`].
    pub fn gone(&self, number: u64) -> Result<()> {
        let mut about = self.write.open_table(ABOUT)?;
        about.insert(GONE, number.to_le_bytes().as_slice())?;
        Ok(())
    }

    /// Removes these pieces, except for what a checkpoint from `since` on needs. The caller
    /// holds [`Store::saving`], so those are only of single files.
    pub fn clear(&self, pieces: &[Name], since: u64) -> Result<()> {
        let mut needed = HashSet::new();
        for entry in self.write.open_table(CHECKPOINTS)?.range(since..)? {
            let (number, sealed) = entry?;
            let row = unseal_row(self.keys, number.value(), sealed.value())?;
            needed.extend(row.pieces().copied());
        }
        let mut stored = self.write.open_table(PIECES)?;
        let mut sizes = self.write.open_table(SIZES)?;
        for name in pieces.iter().filter(|name| !needed.contains(name)) {
            stored.remove(&name.0)?;
            if let Some(size) = sizes.remove(&name.0)? {
                self.grown
                    .set(self.grown.get() - room_for(size.value()) as i64);
            }
        }
        Ok(())
    }
}

fn to_number(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

fn unseal_row(keys: &Keys, number: u64, sealed: &[u8]) -> Result<Row> {
    serde_json::from_slice(&keys.unseal_row(number, sealed)?).map_err(|_| Error::Damaged)
}

fn became_as<'a>(path: &'a str, contents: &'a [u8]) -> [&'a [u8]; 3] {
    [path.as_bytes(), &[0], contents]
}
