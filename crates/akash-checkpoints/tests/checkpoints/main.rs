mod drive;
mod files;
mod machine;
mod progress;
mod project;
mod restore;
mod room;
mod unchanged;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use akash_checkpoints::{Checkpoints, Result, Version};
use akash_kernel::{Kernel, LinuxKernel, Project};
use akash_proto::CheckpointId;
use machine::Machine;
use tempfile::TempDir;

fn open(dir: &Path) -> (Arc<LinuxKernel>, Arc<dyn Project>) {
    let kernel = LinuxKernel::new(dir.join("data"), dir.join("keys"), "127.0.0.1:0");
    let kernel = Arc::new(kernel.unwrap().with_project(dir.join("work")).unwrap());
    let project = kernel.projects()[0].clone();
    (kernel, project)
}

/// A real folder as a project, gone at the end of the test.
struct Folder {
    dir: TempDir,
    kernel: Arc<LinuxKernel>,
    project: Arc<dyn Project>,
}

impl Folder {
    fn new() -> Self {
        let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        fs::create_dir(dir.path().join("work")).unwrap();
        let (kernel, project) = open(dir.path());
        Self {
            dir,
            kernel,
            project,
        }
    }

    /// Checkpoints that can also save all of this folder, and what they are on.
    fn whole(&self) -> (Checkpoints, Arc<Machine>) {
        let machine = Machine::new();
        machine.open(self.kernel.clone());
        (Checkpoints::new(machine.clone()), machine)
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join("work").join(path)
    }

    fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        fs::create_dir_all(self.at(path).parent().unwrap()).unwrap();
        fs::write(self.at(path), data).unwrap();
    }

    fn keep(&self, checkpoints: &Checkpoints, paths: &[&str]) -> Result<CheckpointId> {
        let paths: Vec<_> = paths.iter().map(|path| (*path).into()).collect();
        checkpoints.keep(&*self.project, &paths, "Before a test")
    }

    /// Saves as the editor does.
    fn save(&self, checkpoints: &Checkpoints, path: &str, next: &str) {
        checkpoints
            .keep_before(&*self.project, path, next.as_bytes(), "Before saving")
            .unwrap();
        self.write(path, next);
    }

    /// What the file was before it became what it is now.
    fn before(&self, checkpoints: &Checkpoints, path: &str) -> Option<Option<String>> {
        let now = fs::read(self.at(path)).unwrap();
        let found = checkpoints.before(&*self.project, path, &now).unwrap()?;
        let version = checkpoints.version(&found, path).unwrap();
        Some(version.map(|version| String::from_utf8(version.data).unwrap()))
    }
}

fn data(version: Option<Version>) -> Option<Vec<u8>> {
    version.map(|version| version.data)
}

/// Different everywhere, so that no two pieces are the same.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 1_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 56) as u8
    };
    (0..len).map(|_| next()).collect()
}
