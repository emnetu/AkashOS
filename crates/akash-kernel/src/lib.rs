//! The boundary between AkashOS and the kernel underneath it.
//!
//! Every AkashOS service reaches storage, time, randomness, the sealing key and
//! its listening socket through [`Kernel`]. Nothing above this crate may open a
//! file, read a clock or ask the system for entropy directly. Swapping Linux for
//! something else means writing one new implementation of this trait.

#[cfg(feature = "redb")]
mod database;
mod linux;
mod machine;
mod memory;
mod persons_git;
mod programs;
mod project;
#[cfg(target_os = "linux")]
mod pty;
mod recovery;
mod remotes;
mod room;
mod window;

#[cfg(feature = "redb")]
pub use database::OnVolume;
pub use linux::{LinuxKernel, PrivateScratch};
pub use machine::{MachineSubscription, Workload, Workloads};
pub use memory::MemoryKernel;
pub use project::{
    Entry, FolderRemoval, Project, ProjectEditor, ProjectReader, TERMINAL_INPUT_TIMEOUT, Terminal,
    check_project_path, private_project_folder, private_project_path,
};
#[cfg(all(target_os = "linux", feature = "pty-worker"))]
pub use pty::{identity::WorkspaceIds, worker::WorkerPty};
pub use recovery::{
    Fingerprint, ProjectRecovery, RecoveryBatch, RecoveryFile, RecoveryFolder, RecoveryKind,
};
pub use remotes::GitRemote;
pub use room::Room;

use std::{fmt::Debug, net::TcpListener, path::PathBuf, sync::Arc};

#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    #[error("storage: {0}")]
    Storage(#[from] std::io::Error),
    #[error("entropy unavailable: {0}")]
    Entropy(String),
    #[error("cannot start machine readings: {0}")]
    Machine(std::io::Error),
    #[error("no private memory filesystem configured")]
    ScratchUnavailable,
    #[error("AKASH_SCRATCH must be a private, user-owned directory on tmpfs")]
    UnsafeScratch,
    #[error("Each project needs a dedicated local directory separate from private state")]
    UnsafeProject,
    #[error("invalid volume name: {0}")]
    VolumeName(String),
    #[error("volume {0} is in use, probably by another running AkashOS")]
    VolumeBusy(String),
    #[error(
        "volume {name} cannot be locked, so a second AkashOS could damage it. \
         Keep it in a Docker volume or point AKASH_DATA at a local disk"
    )]
    VolumeLock {
        name: String,
        source: std::io::Error,
    },
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: String,
        source: std::io::Error,
    },
    #[error("{name} has an unusable value: {value}")]
    Setting { name: &'static str, value: String },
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
///
/// Dropping the volume gives it back, so someone else can open it.
pub trait Volume: Debug + Send + Sync + 'static {
    fn len(&self) -> Result<u64>;
    /// Bytes gained by growing read as zero.
    fn set_len(&self, len: u64) -> Result<()>;
    /// Fills all of `out`. Reaching past the end is an error, never a short read.
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()>;
    /// Writes all of `data`, growing the volume when it reaches past the end.
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()>;
    /// Returns once everything written so far would survive a power cut.
    fn sync(&self) -> Result<()>;
    /// An error where nobody can tell.
    fn room(&self) -> Result<Room> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into())
    }

    fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }
}

pub trait Kernel: Send + Sync + 'static {
    fn info(&self) -> KernelInfo;
    /// Milliseconds since the Unix epoch. Can jump when the clock is corrected.
    fn now_ms(&self) -> i64;
    /// Microseconds on a clock that only moves forward, for measuring how long
    /// something took. Where it starts counting means nothing.
    fn uptime_us(&self) -> u64;
    /// One sampler per kernel. Subscribers receive the latest reading, never a backlog.
    fn subscribe_machine(&self) -> Result<MachineSubscription> {
        Ok(MachineSubscription::unavailable(self.now_ms()))
    }
    /// For the code that starts a program. The handle does not keep the kernel alive.
    fn workloads(&self) -> Workloads {
        Workloads::default()
    }
    fn fill_random(&self, out: &mut [u8]) -> Result<()>;
    /// Opens a named volume, creating it when it does not exist. A volume has one
    /// holder at a time; anyone else gets [`KernelError::VolumeBusy`]. Where the system
    /// cannot keep others out, it is refused with [`KernelError::VolumeLock`].
    fn volume(&self, name: &str) -> Result<Box<dyn Volume>>;
    /// A key that never leaves this machine, used to seal provider credentials.
    fn sealing_key(&self) -> Result<[u8; 32]>;
    /// Atomically replace the launcher's private entry ticket, or remove it at shutdown.
    fn set_window_ticket(&self, ticket: Option<&str>) -> Result<()>;
    /// In memory, gone at shutdown, readable only by this process's user.
    /// Allocate a separate [`PrivateScratch`] here for each child process.
    fn private_scratch(&self) -> Result<PathBuf> {
        Err(KernelError::ScratchUnavailable)
    }
    /// Only the person starting AkashOS can grant a project. Never a path
    /// supplied by the surface, an item or an agent.
    fn projects(&self) -> &[Arc<dyn Project>] {
        &[]
    }
    /// Everything in the project with this [`Project::identity`], for saving it whole and
    /// bringing it back. Whatever shows, searches or edits files has no business here.
    fn recovery(&self, _project: &str) -> Option<ProjectRecovery> {
        None
    }
    /// `gh`, GitHub's own program, if the person has installed it. It can come and go while
    /// AkashOS runs. Never one that lies in a project: an agent could have put it there.
    fn github_program(&self) -> Option<PathBuf> {
        None
    }
    /// One file of a surface that is being worked on, as it is right now. A finished
    /// AkashOS has its surface built in and needs no files.
    fn surface_file(&self, _name: &str) -> Option<Vec<u8>> {
        None
    }
    /// The socket the surface connects to.
    fn surface_listener(&self) -> Result<TcpListener>;
}

pub type SharedKernel = Arc<dyn Kernel>;

fn check_volume_name(name: &str) -> Result<()> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if name.is_empty() || !name.bytes().all(plain) {
        return Err(KernelError::VolumeName(name.into()));
    }
    Ok(())
}

fn system_random(out: &mut [u8]) -> Result<()> {
    getrandom::fill(out).map_err(|e| KernelError::Entropy(e.to_string()))
}
