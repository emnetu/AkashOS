//! How long saving a whole project and going back take, and how much room.
//!
//! ```text
//! cargo run --release -p akash-checkpoints --example measure -- <project> <empty folder>
//! ```
//!
//! It deletes files and brings them back, so it works on a copy that it makes itself.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    env, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};

use akash_checkpoints::Checkpoints;
use akash_kernel::{Kernel, LinuxKernel, Project};
use akash_proto::{Covers, RestoreScope};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        MOST.fetch_max(
            NOW.fetch_add(layout.size(), Relaxed) + layout.size(),
            Relaxed,
        );
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Measured {
    kernel: Arc<LinuxKernel>,
    project: Arc<dyn Project>,
    data: PathBuf,
}

impl Measured {
    fn new(project: &Path, data: PathBuf) -> Result<Self> {
        let kernel = LinuxKernel::new(data.join("data"), data.join("keys"), "127.0.0.1:0")?;
        let kernel = Arc::new(kernel.with_project(project)?);
        let project = kernel.projects()[0].clone();
        Ok(Self {
            kernel,
            project,
            data: data.join("data"),
        })
    }

    fn time<T, E>(&self, what: &str, work: impl FnOnce() -> std::result::Result<T, E>) -> Result<T>
    where
        E: std::error::Error + 'static,
    {
        MOST.store(NOW.load(Relaxed), Relaxed);
        let started = self.kernel.uptime_us();
        let done = work()?;
        let ms = (self.kernel.uptime_us() - started) as f64 / 1000.0;
        let memory = MOST.load(Relaxed) as f64 / 1e6;
        let stored: u64 = fs::read_dir(&self.data)?
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|meta| meta.len())
            .sum();
        let stored = stored as f64 / 1e6;
        println!("{what:>32} {ms:8.0} ms {memory:7.1} MB of memory {stored:8.1} MB on disk");
        Ok(done)
    }
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy(&entry.path(), &to)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn remove_all(folder: &Path, but: &str) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name() == but {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let folders: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [original, folder] = &folders[..] else {
        return Err("needs a project and an empty folder".into());
    };
    let root = &folder.join("project");
    copy(original, root)?;
    let file = fs::read_dir(root)?
        .filter_map(io::Result::ok)
        .find(|entry| entry.path().is_file())
        .and_then(|entry| entry.file_name().into_string().ok())
        .ok_or("needs a file at the top of the project")?;

    // Files that changed a moment ago are read every time, and these are all new.
    thread::sleep(Duration::from_secs(61));
    let it = Measured::new(root, folder.join("one"))?;
    let project = &*it.project;
    let checkpoints = Checkpoints::new(it.kernel.clone());
    let first = it.time("first save", || checkpoints.save(project, "Measured"))?;
    let Covers::Project {
        files,
        bytes,
        not_saved_count,
        ..
    } = first.covers
    else {
        unreachable!()
    };
    let mb = bytes as f64 / 1e6;
    println!("{files} files with {mb:.1} MB, {not_saved_count} left out");
    it.time("nothing changed", || checkpoints.save(project, "Measured"))?;
    drop(checkpoints);
    let checkpoints = Checkpoints::new(it.kernel.clone());
    it.time("after a restart", || checkpoints.save(project, "Measured"))?;

    let scope = RestoreScope::Files;
    let losses: [(&str, &dyn Fn() -> io::Result<()>); 3] = [
        ("one file", &|| fs::write(root.join(&file), "changed")),
        ("all but .git", &|| remove_all(root, ".git")),
        ("all of it", &|| remove_all(root, "")),
    ];
    for (what, lose) in losses {
        lose()?;
        let shown = it.time(&format!("lists for {what}"), || {
            checkpoints.preview(project, &first.id, &scope)
        })?;
        let back = it.time(&format!("{what} back"), || {
            checkpoints.restore(project, &first.id, &shown.seen, &scope)
        })?;
        println!("{} files", back.files);
        let left = checkpoints.preview(project, &first.id, &RestoreScope::FilesAndHistory)?;
        let left = [left.comes_back, left.changes_back, left.goes_away].map(|list| list.files);
        assert_eq!((back.skipped_count, left), (0, [0; 3]));
    }

    let it = Measured::new(root, folder.join("two"))?;
    let checkpoints = Checkpoints::new(it.kernel.clone());
    let mut waits = Vec::new();
    thread::scope(|scope| -> Result<()> {
        let whole = scope.spawn(|| checkpoints.save(&*it.project, "Measured"));
        while !whole.is_finished() {
            let started = it.kernel.uptime_us();
            checkpoints.keep(&*it.project, std::slice::from_ref(&file), "Measured")?;
            waits.push((it.kernel.uptime_us() - started) as f64 / 1000.0);
            thread::sleep(Duration::from_millis(5));
        }
        whole.join().unwrap()?;
        Ok(())
    })?;
    waits.sort_by(f64::total_cmp);
    let [half, most] = [waits[waits.len() / 2], waits[waits.len() - 1]];
    let times = waits.len();
    println!(
        "one file saved {times} times during a first save: {half:.0} ms, {most:.0} ms at most"
    );
    Ok(())
}
