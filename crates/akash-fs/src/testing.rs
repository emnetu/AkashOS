//! For tests: a volume that asks before it changes, and logins that can be told apart.

use std::{collections::BTreeSet, fmt, sync::Arc};

use akash_kernel::{Kernel, MemoryKernel, Result, Volume};

pub(crate) enum Step {
    SetLen(u64),
    /// Up to this place.
    Write(u64),
    Sync,
}

/// Calls `before` ahead of every step that changes the volume. An error replaces the step.
pub(crate) struct Watched {
    pub volume: Box<dyn Volume>,
    pub before: Arc<dyn Fn(Step) -> Result<()> + Send + Sync>,
}

impl fmt::Debug for Watched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.volume.fmt(f)
    }
}

impl Volume for Watched {
    fn len(&self) -> Result<u64> {
        self.volume.len()
    }
    fn set_len(&self, len: u64) -> Result<()> {
        (self.before)(Step::SetLen(len))?;
        self.volume.set_len(len)
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        self.volume.read_at(offset, out)
    }
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        (self.before)(Step::Write(offset + data.len() as u64))?;
        self.volume.write_at(offset, data)
    }
    fn sync(&self) -> Result<()> {
        (self.before)(Step::Sync)?;
        self.volume.sync()
    }
}

/// A login of up to 3 KB, with its number in every part.
pub(crate) fn login(n: u32) -> Vec<u8> {
    let parts = 1 + n as usize * 37 % 240;
    format!("<login {n:04}>").repeat(parts).into()
}

/// Which logins these bytes hold any part of.
pub(crate) fn logins_in(bytes: &[u8]) -> BTreeSet<u32> {
    bytes
        .split(|byte| *byte == b'<')
        .filter_map(|part| {
            let number = part.strip_prefix(b"login ")?.get(..4)?;
            str::from_utf8(number).ok()?.parse().ok()
        })
        .collect()
}

/// Which logins a volume holds any part of, even while it is in use.
pub(crate) fn on_the_disk(kernel: &MemoryKernel, volume: &str) -> BTreeSet<u32> {
    let volume = kernel.after_power_cut(0).volume(volume).unwrap();
    let mut bytes = vec![0; volume.len().unwrap() as usize];
    volume.read_at(0, &mut bytes).unwrap();
    logins_in(&bytes)
}
