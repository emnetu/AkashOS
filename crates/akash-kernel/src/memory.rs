use std::{
    collections::HashMap,
    io,
    net::TcpListener,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Instant,
};

use crate::{Kernel, KernelError, KernelInfo, Result, Volume, check_volume_name, system_random};

/// A kernel with nothing underneath: volumes live in memory and the clock moves only
/// when told to. For tests, including what a power cut would leave behind.
pub struct MemoryKernel {
    now_ms: AtomicI64,
    key: [u8; 32],
    ticket: Mutex<Option<String>>,
    disks: Mutex<HashMap<String, Arc<Disk>>>,
    started: Instant,
}

impl MemoryKernel {
    pub fn new(now_ms: i64) -> Result<Self> {
        let mut key = [0; 32];
        system_random(&mut key)?;
        Ok(Self {
            now_ms: AtomicI64::new(now_ms),
            key,
            ticket: Mutex::default(),
            disks: Mutex::default(),
            started: Instant::now(),
        })
    }

    pub fn set_now_ms(&self, now_ms: i64) {
        self.now_ms.store(now_ms, Ordering::Relaxed);
    }

    pub fn window_ticket(&self) -> Option<String> {
        locked(&self.ticket).clone()
    }

    /// This machine as it would come back if the power failed right now. Everything
    /// synced is there. Each later write made it to the disk or did not, on its own and
    /// in no particular order, as decided by `luck`.
    pub fn after_power_cut(&self, luck: u64) -> Self {
        let mut luck = luck;
        let disks = locked(&self.disks)
            .iter()
            .map(|(name, disk)| (name.clone(), Arc::new(disk.after_power_cut(&mut luck))))
            .collect();
        Self {
            now_ms: AtomicI64::new(self.now_ms()),
            key: self.key,
            ticket: Mutex::default(),
            disks: Mutex::new(disks),
            started: Instant::now(),
        }
    }
}

impl Kernel for MemoryKernel {
    fn info(&self) -> KernelInfo {
        KernelInfo {
            name: "memory".into(),
            release: env!("CARGO_PKG_VERSION").into(),
            vessel: "memory".into(),
        }
    }

    fn now_ms(&self) -> i64 {
        self.now_ms.load(Ordering::Relaxed)
    }

    fn uptime_us(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    fn fill_random(&self, out: &mut [u8]) -> Result<()> {
        system_random(out)
    }

    fn volume(&self, name: &str) -> Result<Box<dyn Volume>> {
        check_volume_name(name)?;
        let disk = locked(&self.disks).entry(name.into()).or_default().clone();
        if disk.held.swap(true, Ordering::AcqRel) {
            return Err(KernelError::VolumeBusy(name.into()));
        }
        Ok(Box::new(MemoryVolume(disk)))
    }

    fn sealing_key(&self) -> Result<[u8; 32]> {
        Ok(self.key)
    }

    fn set_window_ticket(&self, ticket: Option<&str>) -> Result<()> {
        *locked(&self.ticket) = ticket.map(str::to_owned);
        Ok(())
    }

    /// The one thing that cannot be pretended: a real socket on a free local port.
    fn surface_listener(&self) -> Result<TcpListener> {
        let address = "127.0.0.1:0";
        TcpListener::bind(address)
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|source| KernelError::Listen {
                address: address.into(),
                source,
            })
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Default)]
struct Disk {
    held: AtomicBool,
    content: Mutex<Content>,
}

#[derive(Debug, Default)]
struct Content {
    now: Vec<u8>,
    synced: Vec<u8>,
    since_sync: Vec<Change>,
}

#[derive(Debug)]
enum Change {
    Write(usize, Vec<u8>),
    Resize(usize),
}

impl Change {
    fn apply(&self, bytes: &mut Vec<u8>) {
        match self {
            Self::Resize(len) => bytes.resize(*len, 0),
            Self::Write(offset, data) => {
                let end = offset + data.len();
                if bytes.len() < end {
                    bytes.resize(end, 0);
                }
                bytes[*offset..end].copy_from_slice(data);
            }
        }
    }
}

impl Content {
    fn change(&mut self, change: Change) {
        change.apply(&mut self.now);
        self.since_sync.push(change);
    }
}

impl Disk {
    fn after_power_cut(&self, luck: &mut u64) -> Self {
        let content = locked(&self.content);
        let mut survived = content.synced.clone();
        for change in &content.since_sync {
            if next_random(luck) & 1 == 1 {
                change.apply(&mut survived);
            }
        }
        Self {
            held: AtomicBool::new(false),
            content: Mutex::new(Content {
                now: survived.clone(),
                synced: survived,
                since_sync: Vec::new(),
            }),
        }
    }
}

/// SplitMix64: repeatable, which is the point.
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[derive(Debug)]
struct MemoryVolume(Arc<Disk>);

impl Drop for MemoryVolume {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}

impl Volume for MemoryVolume {
    fn len(&self) -> Result<u64> {
        Ok(locked(&self.0.content).now.len() as u64)
    }

    fn set_len(&self, len: u64) -> Result<()> {
        locked(&self.0.content).change(Change::Resize(len as usize));
        Ok(())
    }

    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        let content = locked(&self.0.content);
        let offset = offset as usize;
        let found = content
            .now
            .get(offset..offset + out.len())
            .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
        out.copy_from_slice(found);
        Ok(())
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        locked(&self.0.content).change(Change::Write(offset as usize, data.to_vec()));
        Ok(())
    }

    fn sync(&self) -> Result<()> {
        let content = &mut *locked(&self.0.content);
        for change in content.since_sync.drain(..) {
            change.apply(&mut content.synced);
        }
        Ok(())
    }
}
