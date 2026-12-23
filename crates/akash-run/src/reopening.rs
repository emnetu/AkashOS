//! A database that opens again after a step on its volume failed, as on a full disk. `redb`
//! would do nothing any more until the next start, even once there is room again.

use std::{
    io,
    ops::Deref,
    sync::{
        Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use akash_kernel::{OnVolume, Volume};
use redb::{BackendError, Builder, Database, StorageBackend};

use crate::{Error, Result};

const CACHE_BYTES: usize = 16 << 20;

pub(crate) struct Reopening {
    opened: RwLock<Opened>,
    volume: Arc<dyn Volume>,
}

impl Reopening {
    pub fn new(volume: Box<dyn Volume>) -> Result<Self> {
        let volume = Arc::from(volume);
        let opened = RwLock::new(Opened::new(&volume)?);
        Ok(Self { opened, volume })
    }

    /// As it is open now. If a step has failed, it is opened anew first, once all who still
    /// hold the old one are done. So don't ask twice for it on one thread.
    pub fn get(&self) -> Result<RwLockReadGuard<'_, Opened>> {
        let opened = self.opened.read().unwrap_or_else(PoisonError::into_inner);
        if !opened.has_failed() {
            return Ok(opened);
        }
        drop(opened);
        let mut opened = self.opened.write().unwrap_or_else(PoisonError::into_inner);
        // Someone else may have been faster.
        if opened.has_failed() {
            *opened = Opened::new(&self.volume)?;
            tracing::warn!("opened the store of runs again after a step on its volume failed");
        }
        Ok(RwLockWriteGuard::downgrade(opened))
    }
}

/// The database, from one time it is opened to the next.
pub(crate) struct Opened {
    db: Database,
    failed: Arc<AtomicBool>,
}

impl Opened {
    fn new(volume: &Arc<dyn Volume>) -> Result<Self> {
        let failed = Arc::new(AtomicBool::new(false));
        let volume = UntilFailure {
            volume: OnVolume::new(volume.clone()).map_err(broken)?,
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

impl Deref for Opened {
    type Target = Database;

    fn deref(&self) -> &Database {
        &self.db
    }
}

/// Lets nothing through after a step that failed. Nothing the old database still had to
/// write may reach the volume once it has been opened again.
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

fn broken(error: impl std::fmt::Display) -> Error {
    Error::Store(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use akash_kernel::{Kernel, KernelError, MemoryKernel};

    use super::*;
    use crate::store::Store;

    /// A disk where a file can only grow to `room`.
    #[derive(Debug)]
    struct Small {
        volume: Box<dyn Volume>,
        room: Arc<AtomicU64>,
    }

    impl Small {
        fn fits(&self, end: u64) -> akash_kernel::Result<()> {
            let full = || KernelError::Storage(io::ErrorKind::StorageFull.into());
            let fits = end <= self.room.load(Ordering::Relaxed);
            fits.then_some(()).ok_or_else(full)
        }
    }

    impl Volume for Small {
        fn len(&self) -> akash_kernel::Result<u64> {
            self.volume.len()
        }

        fn set_len(&self, len: u64) -> akash_kernel::Result<()> {
            self.fits(len)?;
            self.volume.set_len(len)
        }

        fn read_at(&self, offset: u64, out: &mut [u8]) -> akash_kernel::Result<()> {
            self.volume.read_at(offset, out)
        }

        fn write_at(&self, offset: u64, data: &[u8]) -> akash_kernel::Result<()> {
            self.fits(offset + data.len() as u64)?;
            self.volume.write_at(offset, data)
        }

        fn sync(&self) -> akash_kernel::Result<()> {
            self.volume.sync()
        }
    }

    #[test]
    fn a_full_disk_stops_only_what_needs_room_and_only_until_there_is_some() {
        let kernel = MemoryKernel::new(0).unwrap();
        let room = Arc::new(AtomicU64::new(u64::MAX));
        let volume = || kernel.volume("runs").unwrap();
        let small = Small {
            volume: volume(),
            room: room.clone(),
        };
        let store = Store::open(Box::new(small)).unwrap();
        let save = |rule: &str| store.write(|write| write.rules("shop", &[rule.into()]));
        let rules = || store.rules("shop").unwrap();
        let long = "a".repeat(8 << 20);
        save("First.").unwrap();

        room.store(4 << 20, Ordering::Relaxed);
        for next in ["Second.", "Third."] {
            let before = rules();
            assert!(save(&long).is_err());
            assert_eq!(rules(), before);
            save(next).unwrap();
            assert_eq!(rules(), [next]);
        }
        assert!(save(&long).is_err());
        room.store(u64::MAX, Ordering::Relaxed);
        save(&long).unwrap();
        drop(store);
        let store = Store::open(volume()).unwrap();
        assert_eq!(store.rules("shop").unwrap(), [long]);
    }
}
