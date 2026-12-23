//! Only the service and children it started. An open proc file refers to
//! one process, even after its numeric PID has been reused.

use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

use super::counters::percent;

pub(super) struct Process {
    file: File,
    last_ticks: Option<u64>,
}

impl Process {
    pub(super) fn open(path: &Path, parent: Option<u32>) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        if let Some(parent) = parent
            && stat(&mut file)?.parent != parent
        {
            return None;
        }
        Some(Self {
            file,
            last_ticks: None,
        })
    }

    pub(super) fn read(
        &mut self,
        budget: Option<f64>,
        page_bytes: u64,
    ) -> Option<(Option<f32>, Option<u64>)> {
        let last = self.last_ticks.take();
        let current = stat(&mut self.file)?;
        self.last_ticks = current.ticks;
        let share = current
            .ticks
            .and_then(|ticks| Some(percent(ticks.checked_sub(last?)? as f64, budget?)));
        let resident = current.pages.and_then(|n| n.checked_mul(page_bytes));
        Some((share, resident))
    }
}

struct Stat {
    parent: u32,
    ticks: Option<u64>,
    #[cfg(any(feature = "pty-worker", test))]
    reaped: Option<u64>,
    pages: Option<u64>,
}

fn stat(file: &mut File) -> Option<Stat> {
    file.rewind().ok()?;
    let mut bytes = [0; 4096];
    let count = file.read(&mut bytes).ok()?;
    // The name in parentheses may contain spaces, ')' and non-UTF-8 bytes.
    let end = bytes[..count].iter().rposition(|b| *b == b')')?;
    let mut fields = std::str::from_utf8(&bytes[end + 1..count])
        .ok()?
        .split_ascii_whitespace();
    if matches!(fields.next()?, "Z" | "X" | "x") {
        return None;
    }
    let parent = fields.next()?.parse().ok()?; // 4: ppid
    let pair =
        |user: &str, system: &str| user.parse::<u64>().ok()?.checked_add(system.parse().ok()?);
    let ticks = pair(fields.nth(9)?, fields.next()?); // 14, 15: utime, stime
    #[cfg(any(feature = "pty-worker", test))]
    let reaped = {
        let mut children = fields.clone();
        pair(children.next()?, children.next()?) // 16, 17: cutime, cstime
    };
    let pages = fields.nth(8)?.parse().ok(); // 24: rss
    Some(Stat {
        parent,
        ticks,
        #[cfg(any(feature = "pty-worker", test))]
        reaped,
        pages,
    })
}

/// Only the worker has a subreaper dedicated to one session. Follow its own
/// descendants, including jobs created by non-main threads, not a PID census.
#[cfg(any(feature = "pty-worker", test))]
pub(super) fn session(procfs: &Path, supervisor: u32) -> Option<(Option<u64>, Option<u64>)> {
    use std::{collections::HashSet, fs};

    const MAX_TASKS: usize = 512;
    let mut remaining = MAX_TASKS;
    let mut pending = vec![(supervisor, None)];
    let mut seen = HashSet::from([supervisor]);
    let (mut ticks, mut pages) = (Some(0_u64), Some(0_u64));
    while let Some((pid, parent)) = pending.pop() {
        let dir = procfs.join(pid.to_string());
        let mut file = File::open(dir.join("stat")).ok()?;
        for task in fs::read_dir(dir.join("task")).ok()? {
            remaining = remaining.checked_sub(1)?;
            let children = fs::read_to_string(task.ok()?.path().join("children")).ok()?;
            for child in children.split_ascii_whitespace() {
                let child = child.parse::<u32>().ok()?;
                if child == 0 || !seen.insert(child) || seen.len() > MAX_TASKS {
                    return None;
                }
                pending.push((child, Some(pid)));
            }
        }
        let current = stat(&mut file)?;
        if let Some(parent) = parent {
            if current.parent != parent {
                return None;
            }
            ticks = ticks.and_then(|sum| sum.checked_add(current.ticks?));
            pages = pages.and_then(|sum| sum.checked_add(current.pages?));
        }
        // When a process is waited for, its CPU time moves to its parent.
        // Include reaped jobs but not the supervisor's own work or memory.
        ticks = ticks.and_then(|sum| sum.checked_add(current.reaped?));
    }
    (seen.len() > 1).then_some((ticks, pages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn charge_only_a_direct_child_and_never_bridge_a_gap_in_its_counters() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stat");
        let update = |user, state| {
            let mut bytes = b"81 (a ) \xff\nb) ".to_vec();
            bytes.extend(
                format!("{state} 42 0 0 0 0 0 0 0 0 0 {user} 5 7 8 0 0 1 0 123 8192 2\n").bytes(),
            );
            fs::write(&path, bytes).unwrap();
        };
        update(10, 'S');
        assert!(Process::open(&path, Some(41)).is_none());
        let mut child = Process::open(&path, Some(42)).unwrap();
        let mut read = || child.read(Some(200.0), 4096);
        assert_eq!(read(), Some((None, Some(8192))));
        update(60, 'R');
        assert_eq!(read(), Some((Some(25.0), Some(8192))));
        update(5, 'R');
        assert_eq!(read(), Some((None, Some(8192))));
        fs::write(&path, b"").unwrap();
        assert_eq!(read(), None);
        update(90, 'S');
        assert_eq!(read(), Some((None, Some(8192))));
        update(95, 'Z');
        assert_eq!(read(), None);
    }

    #[test]
    fn a_session_includes_its_jobs_across_threads_and_reaping_but_no_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let task = |pid: u32, thread: u32, children: &str| {
            let path = root.join(format!("{pid}/task/{thread}"));
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("children"), children).unwrap();
        };
        let process = |pid, parent, own, waited, pages| {
            task(pid, pid, "");
            fs::write(
                root.join(format!("{pid}/stat")),
                format!("{pid} (p) S {parent} 0 0 0 0 0 0 0 0 0 {own} 0 {waited} 0 0 0 1 0 123 8192 {pages}"),
            )
            .unwrap();
        };
        process(4, 1, 99, 2, 17);
        process(5, 4, 11, 3, 2);
        process(7, 5, 31, 0, 8);
        process(8, 1, 90, 7, 77);
        task(4, 4, "5 ");
        task(5, 6, "7 ");
        assert_eq!(session(root, 4), Some((Some(47), Some(10))));
        task(5, 6, "");
        process(5, 4, 11, 34, 2);
        assert_eq!(session(root, 4), Some((Some(47), Some(2))));
        task(5, 6, "8");
        assert_eq!(session(root, 4), None);
        task(5, 6, "4");
        assert_eq!(session(root, 4), None);
        task(5, 6, "9");
        assert_eq!(session(root, 4), None);
    }
}
