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
    let user = fields.nth(9)?.parse::<u64>().ok(); // 14: utime
    let system = fields.next()?.parse::<u64>().ok(); // 15: stime
    let ticks = user.and_then(|n| n.checked_add(system?));
    let pages = fields.nth(8)?.parse().ok(); // 24: rss
    Some(Stat {
        parent,
        ticks,
        pages,
    })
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
}
