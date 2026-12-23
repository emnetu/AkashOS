//! What tells that a file is unchanged without reading it.

use std::{ffi::OsStr, io};

#[cfg(target_os = "linux")]
use cap_std::fs::File;

use super::{Fingerprint, RecoveryFile, RecoveryFolder, leaf};

/// A change gets the time of a clock that moves every few milliseconds, on some file systems
/// only every second, and a long write only gets the time of its start.
#[cfg(target_os = "linux")]
const QUIET_MS: i64 = 60_000;

impl RecoveryFolder<'_> {
    /// What [`RecoveryFile::settled`] would tell now, without opening the file.
    pub fn look(&self, name: &OsStr) -> io::Result<Fingerprint> {
        leaf(name)?;
        Ok(Fingerprint::of(&self.dir.symlink_metadata(name)?))
    }
}

impl RecoveryFile {
    /// Whether every change from now on will show in the fingerprint. Then nobody has to
    /// read this file again as long as [`RecoveryFolder::look`] tells the same. Ask before
    /// reading it. The promise ends with the machine's next start: after a crash, the times
    /// of a file can be older than what is in it.
    ///
    /// Never true on Windows, where writing through a memory mapping changes no time, and
    /// where a folder isn't on a file system that is known to keep this.
    pub fn shows_changes(&self, now_ms: i64) -> bool {
        #[cfg(target_os = "linux")]
        {
            let changed_ms = self.opened.changed.0.saturating_mul(1000);
            changed_ms.saturating_add(QUIET_MS) < now_ms
                && is_known(&self.file)
                && write_out(&self.file)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = now_ms;
            false
        }
    }
}

/// Whether the file system is one of those whose ways are known.
#[cfg(target_os = "linux")]
pub(super) fn is_known(file: &File) -> bool {
    const EXT: u32 = 0xef53;
    const XFS: u32 = 0x5846_5342;
    const BTRFS: u32 = 0x9123_683e;
    let kind = rustix::fs::fstatfs(file).map(|it| it.f_type as u32);
    kind.is_ok_and(|it| matches!(it, EXT | XFS | BTRFS))
}

/// Who writes through a memory mapping is only noticed at the first write to each page.
/// After the page was written out, the next one counts as the first again. This doesn't wait
/// for the drive to empty its cache, so where nothing is left to write out it costs nothing.
#[cfg(target_os = "linux")]
fn write_out(file: &File) -> bool {
    use std::os::fd::AsRawFd;
    let all_of_it = libc::SYNC_FILE_RANGE_WAIT_BEFORE
        | libc::SYNC_FILE_RANGE_WRITE
        | libc::SYNC_FILE_RANGE_WAIT_AFTER;
    unsafe { libc::sync_file_range(file.as_raw_fd(), 0, 0, all_of_it) == 0 }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::{
        fs,
        os::{fd::AsRawFd, unix::fs::PermissionsExt},
        path::Path,
        thread::sleep,
        time::Duration,
    };

    use super::*;
    use crate::{Kernel, LinuxKernel, ProjectRecovery};

    const LATER: i64 = i64::MAX;

    /// Does nothing where the folder for temporary files isn't on a file system that is known.
    /// `TMPDIR` can say another one.
    fn with_file(test: impl FnOnce(&ProjectRecovery, &Path)) {
        let dir = tempfile::tempdir().unwrap();
        if !is_known(&File::from_std(fs::File::open(dir.path()).unwrap())) {
            return eprintln!("not a file system that is known");
        }
        let paths = ["data", "keys", "work"].map(|it| dir.path().join(it));
        fs::create_dir(&paths[2]).unwrap();
        let path = paths[2].join("file");
        fs::write(&path, "before").unwrap();
        let kernel = LinuxKernel::new(&paths[0], &paths[1], "127.0.0.1:0").unwrap();
        let kernel = kernel.with_project(&paths[2]).unwrap();
        let recovery = kernel.recovery(kernel.projects()[0].identity()).unwrap();
        test(&recovery, &path);
    }

    /// The fingerprint of a file from which every change must show.
    fn promised(folder: &RecoveryFolder) -> Fingerprint {
        let changed = |name: &str| folder.look(name.as_ref()).unwrap().changed;
        // While a file is left alone, the clock of the file system moves on.
        loop {
            drop(folder.make_folder("clock".as_ref()).unwrap());
            let now = changed("clock");
            folder.remove_folder("clock".as_ref()).unwrap();
            if now > changed("file") {
                break;
            }
            sleep(Duration::from_millis(5));
        }
        let file = folder.open("file".as_ref()).unwrap();
        assert!(file.shows_changes(LATER));
        let print = file.settled().unwrap().unwrap();
        assert_eq!(folder.look("file".as_ref()).unwrap(), print);
        print
    }

    /// The first byte of a file as memory. It stays that until the process ends.
    fn mapped(path: &Path) -> impl Fn(u8) {
        let file = fs::File::options().read(true).write(true).open(path);
        let file = file.unwrap();
        let ways = libc::PROT_READ | libc::PROT_WRITE;
        let at = unsafe {
            let anywhere = std::ptr::null_mut();
            libc::mmap(anywhere, 1, ways, libc::MAP_SHARED, file.as_raw_fd(), 0)
        };
        assert_ne!(at, libc::MAP_FAILED);
        let at = at.cast::<u8>();
        move |byte| unsafe { at.write_volatile(byte) }
    }

    /// None of them changes the name or the size.
    #[test]
    fn whatever_happens_to_a_file_shows() {
        type Change = fn(&Path);
        fn same_time(path: &Path, change: impl FnOnce()) {
            let time = fs::metadata(path).unwrap().modified().unwrap();
            change();
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        }
        fn replace(path: &Path) {
            let other = path.with_extension("new");
            fs::write(&other, "behind").unwrap();
            fs::rename(other, path).unwrap();
        }
        let changes: [(&str, Change); 8] = [
            ("written", |path| fs::write(path, "behind").unwrap()),
            ("written, with the old time", |path| {
                same_time(path, || fs::write(path, "behind").unwrap());
            }),
            ("written through memory", |path| mapped(path)(b'x')),
            ("replaced", replace),
            ("replaced, with the old time", |path| {
                same_time(path, || replace(path));
            }),
            ("removed and made again", |path| {
                fs::remove_file(path).unwrap();
                fs::write(path, "behind").unwrap();
            }),
            ("protected", |path| {
                let mode = fs::Permissions::from_mode(0o400);
                fs::set_permissions(path, mode).unwrap();
            }),
            ("another name", |path| {
                fs::hard_link(path, path.with_extension("too")).unwrap();
            }),
        ];
        for (how, change) in changes {
            with_file(|recovery, path| {
                let root = recovery.root().unwrap();
                let before = promised(&root);
                change(path);
                assert_ne!(root.look("file".as_ref()).unwrap(), before, "{how}");
            });
        }
    }

    #[test]
    fn who_wrote_through_memory_before_is_noticed_the_next_time() {
        with_file(|recovery, path| {
            let root = recovery.root().unwrap();
            let write = mapped(path);
            for byte in 0..20 {
                write(byte);
                let before = promised(&root);
                write(byte + 100);
                assert_ne!(root.look("file".as_ref()).unwrap(), before);
            }
        });
    }

    #[test]
    fn nothing_is_promised_for_a_file_that_changed_a_moment_ago() {
        with_file(|recovery, path| {
            let root = recovery.root().unwrap();
            let made = fs::metadata(path).unwrap().modified().unwrap();
            let made = made.duration_since(std::time::UNIX_EPOCH).unwrap();
            let made = made.as_millis() as i64;
            let after = |ms: i64| {
                let file = root.open("file".as_ref()).unwrap();
                file.shows_changes(made + ms)
            };
            assert!(!after(-3_600_000) && !after(0) && !after(QUIET_MS - 1000));
            assert!(after(QUIET_MS + 1000));
        });
    }

    /// It keeps files in memory only, and notices nobody who writes through a mapping.
    #[test]
    fn a_file_system_in_memory_is_not_a_known_one() {
        let Ok(folder) = fs::File::open("/dev/shm") else {
            return eprintln!("no file system in memory here");
        };
        assert!(!is_known(&File::from_std(folder)));
    }
}
