//! What the CLI takes and leaves behind, read from the outside.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// A running program that isn't this one.
#[derive(Debug, Clone)]
pub struct Running {
    pub name: String,
    /// In KiB. Memory that several programs share counts for each of them.
    pub memory: u64,
}

pub fn running() -> Vec<Running> {
    let own = std::process::id().to_string();
    let field = |status: &str, name: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(name));
        line.unwrap_or_default().trim().to_owned()
    };
    let mut found = vec![];
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if pid == own || !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(status) = fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        if field(&status, "State:").starts_with('Z') {
            continue;
        }
        let memory = field(&status, "VmRSS:");
        found.push(Running {
            name: field(&status, "Name:"),
            memory: memory.trim_end_matches(" kB").parse().unwrap_or(0),
        });
    }
    found
}

/// Every file in there, with its size.
pub fn files(folder: &Path) -> BTreeMap<PathBuf, u64> {
    let mut found = BTreeMap::new();
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                open.push(entry.path());
            } else {
                let size = entry.metadata().map_or(0, |file| file.len());
                found.insert(entry.path(), size);
            }
        }
    }
    found
}

/// The most of everything, over time.
#[derive(Debug, Default)]
pub struct Most {
    pub programs: usize,
    pub names: Vec<String>,
    pub memory: u64,
    pub home: u64,
    /// Every file that ever was in the private home, with its largest size.
    pub files: BTreeMap<PathBuf, u64>,
}

pub fn watch(home: PathBuf) -> Arc<Mutex<Most>> {
    let most = Arc::new(Mutex::new(Most::default()));
    let seen = most.clone();
    tokio::spawn(async move {
        loop {
            let (running, files) = (running(), files(&home));
            {
                let mut most = seen.lock().unwrap();
                let memory = running.iter().map(|one| one.memory).sum();
                most.memory = most.memory.max(memory);
                most.home = most.home.max(files.values().sum());
                if running.len() > most.programs {
                    most.programs = running.len();
                    most.names = running.into_iter().map(|one| one.name).collect();
                }
                for (path, size) in files {
                    let largest = most.files.entry(path).or_default();
                    *largest = size.max(*largest);
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
    most
}

/// No road leads out of here.
pub fn alone() -> bool {
    let Ok(routes) = fs::read_to_string("/proc/net/route") else {
        return false;
    };
    let newer = fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default();
    // The first line only names the columns.
    routes.lines().skip(1).all(|line| line.starts_with("lo\t"))
        && newer.lines().all(|line| line.ends_with(" lo"))
}
