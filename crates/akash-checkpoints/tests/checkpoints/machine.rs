//! A computer whose disk can fill up and break, that can lose power, and whose key can
//! change.

use std::{
    collections::{BTreeMap, HashSet},
    fmt, io,
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};

use akash_kernel::{
    Kernel, KernelInfo, LinuxKernel, MemoryKernel, ProjectRecovery, Result, Room, Volume,
};

pub const NOW: i64 = 1_760_000_000_000;
const BLOCK: u64 = 4 << 10;

pub struct Machine(Arc<Inner>);

struct Inner {
    kernel: MemoryKernel,
    /// Real folders, unlike the disk.
    projects: Mutex<Vec<Arc<LinuxKernel>>>,
    state: Mutex<State>,
}

enum Fault {
    After(usize),
    CommitSync,
}

#[derive(Default)]
struct State {
    /// Each with the blocks that were ever written.
    volumes: BTreeMap<String, HashSet<u64>>,
    /// How large the disk is, and how much of it others take.
    disk: Option<(u64, u64)>,
    /// What it becomes when our volumes take so much of it.
    later: Option<(u64, (u64, u64))>,
    key: Option<[u8; 32]>,
    full: Option<Fault>,
    failed_commit_sync: bool,
    most_bytes: Option<u64>,
    /// Whether the power fails now.
    power_fails: Option<Box<dyn FnMut() -> bool + Send>>,
    survivors: Vec<Arc<Machine>>,
}

impl Machine {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Arc::new(Inner {
            kernel: MemoryKernel::new(NOW).unwrap(),
            projects: Mutex::default(),
            state: Mutex::default(),
        })))
    }

    pub fn open(&self, project: Arc<LinuxKernel>) {
        self.0.projects.lock().unwrap().push(project);
    }

    pub fn set_now_ms(&self, now_ms: i64) {
        self.0.kernel.set_now_ms(now_ms);
    }

    pub fn set_key(&self, key: [u8; 32]) {
        self.0.state.lock().unwrap().key = Some(key);
    }

    pub fn fail_from(&self, step: Option<usize>) {
        let mut state = self.0.state.lock().unwrap();
        state.full = step.map(Fault::After);
        state.failed_commit_sync = false;
    }

    /// Fail the flush of the header, skipping syncs that only make room for more pages.
    pub fn fail_commit_sync(&self) {
        let mut state = self.0.state.lock().unwrap();
        state.full = Some(Fault::CommitSync);
        state.failed_commit_sync = false;
    }

    pub fn failed_commit_sync(&self) -> bool {
        self.0.state.lock().unwrap().failed_commit_sync
    }

    /// Like on Linux, what was never written takes no room.
    pub fn set_disk(&self, size: u64, others: u64) {
        self.0.state.lock().unwrap().disk = Some((size, others));
    }

    /// The same as soon as our volumes take this much.
    pub fn set_disk_later(&self, ours: u64, size: u64, others: u64) {
        self.0.state.lock().unwrap().later = Some((ours, (size, others)));
    }

    /// What is free on it, and what our volumes take.
    pub fn room(&self) -> (u64, u64) {
        let state = self.0.state.lock().unwrap();
        (state.free().unwrap(), state.ours())
    }

    /// The same without telling anyone.
    pub fn no_room_beyond(&self, bytes: Option<u64>) {
        self.0.state.lock().unwrap().most_bytes = bytes;
    }

    /// What follows happens as if the power stayed on. See [`Self::survivors`].
    pub fn cut_the_power_at(&self, step: usize) {
        let mut steps = 0..step;
        self.cut_the_power_when(move || steps.next().is_none());
    }

    /// The same before the first step at which this is true.
    pub fn cut_the_power_when(&self, now: impl FnMut() -> bool + Send + 'static) {
        self.0.state.lock().unwrap().power_fails = Some(Box::new(now));
    }

    /// What the power failing at that step could have left. Empty when it wasn't reached.
    pub fn survivors(&self) -> Vec<Arc<Machine>> {
        std::mem::take(&mut self.0.state.lock().unwrap().survivors)
    }

    /// What the power failing right now could leave.
    pub fn without_power(&self) -> Vec<Arc<Machine>> {
        self.0.without_power()
    }

    /// Every byte on the disk, as a thief would find it.
    pub fn disk(&self) -> Vec<u8> {
        let copy = self.0.kernel.after_power_cut(0);
        let mut all = Vec::new();
        for name in self.0.state.lock().unwrap().volumes.keys() {
            let volume = copy.volume(name).unwrap();
            let start = all.len();
            all.resize(start + volume.len().unwrap() as usize, 0);
            volume.read_at(0, &mut all[start..]).unwrap();
        }
        all
    }
}

impl State {
    fn free(&self) -> Option<u64> {
        let (size, others) = self.disk?;
        Some(size.saturating_sub(others + self.ours()))
    }

    fn ours(&self) -> u64 {
        let blocks = self.volumes.values().map(HashSet::len).sum::<usize>();
        blocks as u64 * BLOCK
    }
}

impl Inner {
    fn without_power(&self) -> Vec<Arc<Machine>> {
        let after = |luck| {
            Arc::new(Machine(Arc::new(Inner {
                kernel: self.kernel.after_power_cut(luck),
                projects: Mutex::new(self.projects.lock().unwrap().clone()),
                state: Mutex::default(),
            })))
        };
        (0..8).map(after).collect()
    }

    /// Asked before every step that changes the disk. `end` is how far it reaches.
    fn step(&self, end: u64, commit_sync: bool) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.power_fails.as_mut().is_some_and(|now| now()) {
            state.power_fails = None;
            state.survivors = self.without_power();
        }
        let broken = match &mut state.full {
            Some(Fault::CommitSync) => commit_sync,
            Some(Fault::After(0)) => true,
            Some(Fault::After(left)) => {
                *left -= 1;
                false
            }
            None => false,
        };
        if broken || state.most_bytes.is_some_and(|most| end > most) {
            state.failed_commit_sync = commit_sync;
            return Err(io::Error::from(io::ErrorKind::StorageFull).into());
        }
        Ok(())
    }
}

impl Kernel for Machine {
    fn info(&self) -> KernelInfo {
        self.0.kernel.info()
    }
    fn now_ms(&self) -> i64 {
        self.0.kernel.now_ms()
    }
    fn uptime_us(&self) -> u64 {
        self.0.kernel.uptime_us()
    }
    fn fill_random(&self, out: &mut [u8]) -> Result<()> {
        self.0.kernel.fill_random(out)
    }
    fn volume(&self, name: &str) -> Result<Box<dyn Volume>> {
        let volume = self.0.kernel.volume(name)?;
        let mut state = self.0.state.lock().unwrap();
        state.volumes.entry(name.into()).or_default();
        Ok(Box::new(Disk {
            name: name.into(),
            volume,
            machine: self.0.clone(),
            header_pending: AtomicBool::new(false),
        }))
    }
    fn sealing_key(&self) -> Result<[u8; 32]> {
        let changed = self.0.state.lock().unwrap().key;
        changed.map_or_else(|| self.0.kernel.sealing_key(), Ok)
    }
    fn set_window_ticket(&self, ticket: Option<&str>) -> Result<()> {
        self.0.kernel.set_window_ticket(ticket)
    }
    fn surface_listener(&self) -> Result<TcpListener> {
        self.0.kernel.surface_listener()
    }
    fn recovery(&self, project: &str) -> Option<ProjectRecovery> {
        let projects = self.0.projects.lock().unwrap();
        projects.iter().find_map(|kernel| kernel.recovery(project))
    }
}

struct Disk {
    name: String,
    volume: Box<dyn Volume>,
    machine: Arc<Inner>,
    /// redb writes its commit header at offset zero before the final sync.
    header_pending: AtomicBool,
}

impl fmt::Debug for Disk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.volume.fmt(f)
    }
}

impl Volume for Disk {
    fn len(&self) -> Result<u64> {
        self.volume.len()
    }
    fn set_len(&self, len: u64) -> Result<()> {
        self.machine.step(len, false)?;
        let mut state = self.machine.state.lock().unwrap();
        let written = state.volumes.entry(self.name.clone()).or_default();
        written.retain(|block| block * BLOCK < len);
        self.volume.set_len(len)
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        self.volume.read_at(offset, out)
    }
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        let end = offset + data.len() as u64;
        self.machine.step(end, false)?;
        let mut state = self.machine.state.lock().unwrap();
        let free = state.free();
        let written = state.volumes.entry(self.name.clone()).or_default();
        let new = (offset / BLOCK..end.div_ceil(BLOCK)).filter(|block| !written.contains(block));
        let new: Vec<u64> = new.collect();
        if free.is_some_and(|free| new.len() as u64 * BLOCK > free) {
            return Err(io::Error::from(io::ErrorKind::StorageFull).into());
        }
        written.extend(new);
        let ours = state.ours();
        if let Some((_, disk)) = state.later.take_if(|(from, _)| ours >= *from) {
            state.disk = Some(disk);
        }
        self.volume.write_at(offset, data)?;
        if offset == 0 {
            self.header_pending.store(true, SeqCst);
        }
        Ok(())
    }
    fn sync(&self) -> Result<()> {
        self.machine
            .step(0, self.header_pending.swap(false, SeqCst))?;
        self.volume.sync()
    }
    fn room(&self) -> Result<Room> {
        let state = self.machine.state.lock().unwrap();
        let (Some((size, _)), Some(free)) = (state.disk, state.free()) else {
            return Err(io::Error::from(io::ErrorKind::Unsupported).into());
        };
        let taken = state.volumes[&self.name].len() as u64 * BLOCK;
        Ok(Room { size, free, taken })
    }
}
