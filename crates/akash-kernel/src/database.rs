//! Lets `redb` keep a database on a [`Volume`].

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use redb::{BackendError, StorageBackend};

use crate::{KernelError, Result, Volume};

/// For `Builder::create_with_backend`. It lets nothing through after a step that failed.
/// `redb` gives up then anyway, and nothing it still had to write may reach the volume once
/// the database has been opened again.
#[derive(Debug)]
pub struct OnVolume {
    volume: Arc<dyn Volume>,
    failed: Arc<AtomicBool>,
}

type Done<T> = std::result::Result<T, BackendError>;

impl OnVolume {
    /// When `redb` sets up a new volume it writes its signature last. If the power fails
    /// before that, nothing was ever stored, yet `redb` would refuse the volume for good.
    /// Such a volume is emptied so that setup can start over. One that holds anything
    /// beyond the header is left for `redb` to judge.
    pub fn new(volume: Arc<dyn Volume>) -> Result<Self> {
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
        Ok(Self {
            volume,
            failed: Arc::default(),
        })
    }

    /// True once a step has failed. Then the database has to be opened again.
    pub fn failed(&self) -> Arc<AtomicBool> {
        self.failed.clone()
    }

    fn step<T>(&self, step: impl FnOnce(&dyn Volume) -> Result<T>) -> Done<T> {
        if self.failed.load(Ordering::Acquire) {
            return Err(io::Error::other("an earlier step failed").into());
        }
        step(&*self.volume).map_err(|error| {
            self.failed.store(true, Ordering::Release);
            carried(error)
        })
    }
}

impl StorageBackend for OnVolume {
    fn len(&self) -> Done<u64> {
        self.step(|volume| volume.len())
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> Done<()> {
        self.step(|volume| volume.read_at(offset, out))
    }

    fn set_len(&self, len: u64) -> Done<()> {
        self.step(|volume| volume.set_len(len))
    }

    fn sync_data(&self) -> Done<()> {
        self.step(|volume| volume.sync())
    }

    fn write(&self, offset: u64, data: &[u8]) -> Done<()> {
        self.step(|volume| volume.write_at(offset, data))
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
    use super::*;
    use crate::{Kernel, MemoryKernel};

    #[test]
    fn nothing_gets_through_after_a_step_that_failed() {
        let kernel = MemoryKernel::new(0).unwrap();
        let volume: Arc<dyn Volume> = Arc::from(kernel.volume("test").unwrap());
        let on_volume = OnVolume::new(volume.clone()).unwrap();
        on_volume.set_len(4).unwrap();
        on_volume.write(0, b"kept").unwrap();

        let past_the_end = on_volume.read(2, &mut [0; 4]);
        assert!(past_the_end.is_err());
        assert!(on_volume.failed().load(Ordering::Acquire));
        assert!(on_volume.write(0, b"lost").is_err());
        assert!(on_volume.set_len(0).is_err());

        let mut kept = [0; 4];
        volume.read_at(0, &mut kept).unwrap();
        assert_eq!(&kept, b"kept");
        assert!(
            !OnVolume::new(volume)
                .unwrap()
                .failed()
                .load(Ordering::Acquire)
        );
    }
}
