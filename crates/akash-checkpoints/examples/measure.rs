//! How long it takes to save a whole project, and how much room.
//!
//! ```text
//! cargo run --release -p akash-checkpoints --example measure -- <project> <empty folder>
//! ```

use std::{
    alloc::{GlobalAlloc, Layout, System},
    env, fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use akash_checkpoints::Checkpoints;
use akash_kernel::{Kernel, LinuxKernel};
use akash_proto::Covers;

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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folders: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [project, data] = &folders[..] else {
        return Err("needs a project and an empty folder".into());
    };
    let kernel = LinuxKernel::new(data.join("data"), data.join("keys"), "127.0.0.1:0")?;
    let kernel = Arc::new(kernel.with_project(project)?);
    let project = kernel.projects()[0].clone();
    for run in ["first", "second", "after a restart"] {
        let checkpoints = Checkpoints::new(kernel.clone());
        let started = kernel.uptime_us();
        MOST.store(NOW.load(Relaxed), Relaxed);
        let saved = checkpoints.save(&*project, "Measured")?;
        let ms = (kernel.uptime_us() - started) as f64 / 1000.0;
        let Covers::Project {
            files,
            bytes,
            not_saved_count,
            ..
        } = saved.covers
        else {
            unreachable!()
        };
        let mb = |bytes: usize| bytes as f64 / 1e6;
        let stored: u64 = fs::read_dir(data.join("data"))?
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|meta| meta.len())
            .sum();
        println!(
            "{run:>15}: {ms:7.0} ms, {files} files, {:.1} MB, {not_saved_count} left out, \
             {:.1} MB on disk, {:.1} MB of memory",
            mb(bytes as usize),
            mb(stored as usize),
            mb(MOST.load(Relaxed)),
        );
    }
    Ok(())
}
