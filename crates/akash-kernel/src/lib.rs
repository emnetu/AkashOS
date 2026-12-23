//! The boundary between AkashOS and the kernel underneath it.
//!
//! Every AkashOS service reaches storage, time, randomness, the sealing key and
//! its listening socket through [`Kernel`]. Nothing above this crate may open a
//! file, read a clock or ask the system for entropy directly. Swapping Linux for
//! something else means writing one new implementation of this trait.

mod linux;

pub use linux::LinuxKernel;

use std::{fmt::Debug, net::TcpListener, sync::Arc};

#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    #[error("storage: {0}")]
    Storage(#[from] std::io::Error),
    #[error("entropy unavailable: {0}")]
    Entropy(String),
    #[error("invalid volume name: {0}")]
    VolumeName(String),
}

pub type Result<T> = std::result::Result<T, KernelError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelInfo {
    pub name: String,
    pub release: String,
    /// How this userland was started: `docker`, `qemu`, `host`.
    pub vessel: String,
}

/// A flat, growable run of bytes. The agent-first filesystem is built on this,
/// not on the host's files and folders.
pub trait Volume: Debug + Send + Sync + 'static {
    fn len(&self) -> Result<u64>;
    fn set_len(&self, len: u64) -> Result<()>;
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()>;
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()>;
    fn sync(&self) -> Result<()>;

    fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }
}

pub trait Kernel: Send + Sync + 'static {
    fn info(&self) -> KernelInfo;
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
    fn fill_random(&self, out: &mut [u8]) -> Result<()>;
    /// Opens a named volume, creating it when it does not exist.
    fn volume(&self, name: &str) -> Result<Box<dyn Volume>>;
    /// A key that never leaves this machine, used to seal provider credentials.
    fn sealing_key(&self) -> Result<[u8; 32]>;
    /// The socket the surface connects to.
    fn surface_listener(&self) -> Result<TcpListener>;
}

pub type SharedKernel = Arc<dyn Kernel>;
