//! Only what the person deliberately saves. Nothing observes activity or the screen.

mod seal;

use std::sync::{Arc, Mutex, MutexGuard};

use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::MemoryConsent;
use seal::Book;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] akash_fs::FsError),
    #[error(transparent)]
    Kernel(#[from] akash_kernel::KernelError),
    #[error("AkashOS couldn't open your memories with this machine's key.")]
    Locked,
    #[error("AkashOS couldn't finish saving your memories. Restart before trying again.")]
    Interrupted,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One per store. Only keys stay in memory, not a second copy of the sentences.
pub struct Memories {
    fs: Arc<AkashFs>,
    kernel: SharedKernel,
    book: Mutex<Book>,
}

impl Memories {
    pub fn open(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        let (book, rotating) = Book::open(&fs, &*kernel)?;
        let store = Self {
            fs,
            kernel,
            book: Mutex::new(book),
        };
        if rotating {
            let book = store.lock()?;
            store.write(&book, None)?;
        }
        Ok(store)
    }

    pub fn consent(&self) -> Result<MemoryConsent> {
        Ok(self.lock()?.consent)
    }

    pub fn set_consent(&self, consent: MemoryConsent) -> Result<()> {
        let mut book = self.lock()?;
        if book.consent != consent {
            book.consent = consent;
            self.save(&mut book)?;
        }
        Ok(())
    }

    /// For an offline key change, never an HTTP request. After this succeeds the
    /// owner can switch the kernel key. Reopening with either key after a power
    /// cut keeps only that wrapping, without rewriting even the undo revisions.
    pub fn prepare_key_change(self, next: &[u8; 32]) -> Result<()> {
        let book = self.lock()?;
        if book.consent.enabled || !book.keys.is_empty() {
            self.write(&book, Some(next))?;
        }
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, Book>> {
        let book = self.book.lock().map_err(|_| Error::Interrupted)?;
        if book.interrupted {
            return Err(Error::Interrupted);
        }
        Ok(book)
    }

    fn save(&self, book: &mut Book) -> Result<()> {
        // After an I/O error either side may have reached the disk.
        book.interrupted = true;
        self.write(book, None)?;
        book.interrupted = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use akash_fs::LOGINS;
    use akash_kernel::MemoryKernel;

    use super::*;

    #[test]
    fn nothing_written_without_a_yes_and_consent_survives_restart() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
        let open = || Memories::open(fs.clone(), kernel.clone()).unwrap();
        let set = |enabled| open().set_consent(MemoryConsent { enabled }).unwrap();
        assert!(!open().consent().unwrap().enabled);
        set(false);
        assert!(fs.records(LOGINS).unwrap().is_empty());
        set(true);
        assert!(open().consent().unwrap().enabled);
        set(false);
        assert!(!open().consent().unwrap().enabled);
    }
}
