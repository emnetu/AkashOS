//! Lets `redb` keep a database on a [`Volume`].

use std::sync::Arc;

use redb::{BackendError, StorageBackend};

use crate::{KernelError, Result, Volume};

/// For `Builder::create_with_backend`.
#[derive(Debug)]
pub struct OnVolume(Arc<dyn Volume>);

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
        Ok(Self(volume))
    }
}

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
