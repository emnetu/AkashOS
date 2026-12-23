//! One flush for many files.

use std::{
    ffi::{OsStr, OsString},
    io::{self, ErrorKind, Write},
    mem::take,
};

use cap_std::fs::File;

use super::{Fingerprint, RecoveryFolder, leaf};

/// More would hardly be faster, and what waits needs room next to what it replaces.
const MOST_FILES: usize = 256;
const MOST_BYTES: u64 = 64 << 20;

/// Files that are written, but don't have their names yet. They get them after one flush for
/// all of them. So a power cut still leaves each file either as it was or as it should be,
/// and this takes about a quarter of the time that a flush for each of them would.
pub struct RecoveryBatch<'a, T> {
    folder: RecoveryFolder<'a>,
    /// Without it, each file is flushed by itself.
    together: Option<Together>,
    waiting: Vec<Waiting<'a, T>>,
    bytes: u64,
}

struct Waiting<'a, T> {
    what: T,
    folder: RecoveryFolder<'a>,
    draft: OsString,
    name: OsString,
    expected: Option<Fingerprint>,
}

impl<'a> RecoveryFolder<'a> {
    /// For putting many files into this folder and the ones below.
    pub fn batch<T>(&self) -> RecoveryBatch<'a, T> {
        RecoveryBatch {
            folder: self.clone(),
            together: Together::new(self),
            waiting: Vec::new(),
            bytes: 0,
        }
    }
}

impl<'a, T> RecoveryBatch<'a, T> {
    /// Like [`RecoveryFolder::put`], but the file only gets its name in [`Self::settle`],
    /// which gives `what` back with the outcome.
    pub fn put(
        &mut self,
        what: T,
        folder: &RecoveryFolder<'a>,
        name: &OsStr,
        expected: Option<Fingerprint>,
        mode: u32,
        fill: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        leaf(name)?;
        let draft = folder.draft();
        let written = folder.write(&draft, mode, fill, |file| match &self.together {
            Some(together) => together.write_out(file),
            None => file.sync_all(),
        });
        match written {
            Ok(bytes) => self.bytes += bytes,
            Err(e) => {
                folder.discard(&draft)?;
                return Err(e);
            }
        }
        self.waiting.push(Waiting {
            what,
            folder: folder.clone(),
            draft,
            name: name.into(),
            expected,
        });
        Ok(())
    }

    /// Whether it's time for [`Self::settle`].
    pub fn is_full(&self) -> bool {
        let most = match self.together {
            Some(_) => MOST_FILES,
            None => 1,
        };
        self.waiting.len() >= most || self.bytes >= MOST_BYTES
    }

    /// Gives everything that waits its name, in the order in which it came.
    pub fn settle(&mut self) -> Vec<(T, io::Result<()>)> {
        self.bytes = 0;
        let waiting = take(&mut self.waiting);
        let flushed = match (&self.together, waiting.last()) {
            (Some(together), Some(last)) => together.flush(&last.folder),
            _ => Ok(()),
        };
        let place = |it: Waiting<T>| {
            let written = flushed.as_ref().copied().map_err(|e| e.kind().into());
            let expected = it.expected.as_ref();
            let placed = it.folder.place(&it.draft, written, &it.name, expected);
            (it.what, placed)
        };
        waiting.into_iter().map(place).collect()
    }

    /// Makes certain what was done in all folders so far, once [`RecoveryFolder::sync`] was
    /// called for each of them.
    pub fn flush(&self) -> io::Result<()> {
        match self.together.as_ref().map(|it| it.flush(&self.folder)) {
            // Windows needs a file for it. Where none can be put, it does this by itself
            // after a few seconds.
            Some(Err(e)) if cfg!(windows) && e.kind() == ErrorKind::PermissionDenied => Ok(()),
            Some(flushed) => flushed,
            None => Ok(()),
        }
    }
}

impl<T> Drop for RecoveryBatch<'_, T> {
    fn drop(&mut self) {
        for it in &self.waiting {
            // What can't be removed now is cleared like after a crash.
            let _ = it.folder.discard(&it.draft);
        }
    }
}

/// Reaches everything with one flush. Only for file systems that are known to do that.
#[cfg(target_os = "linux")]
struct Together(File);

#[cfg(target_os = "linux")]
impl Together {
    fn new(folder: &RecoveryFolder) -> Option<Self> {
        const EXT: u32 = 0xef53;
        const XFS: u32 = 0x5846_5342;
        const BTRFS: u32 = 0x9123_683e;
        // An error while writing is only told to those who had it open before.
        let all = folder.dir.open(".").ok()?;
        let kind = rustix::fs::fstatfs(&all).ok()?.f_type as u32;
        let known = matches!(kind, EXT | XFS | BTRFS) && rustix::fs::syncfs(&all).is_ok();
        known.then_some(Self(all))
    }

    fn write_out(&self, _: &File) -> io::Result<()> {
        Ok(())
    }

    fn flush(&self, _: &RecoveryFolder) -> io::Result<()> {
        Ok(rustix::fs::syncfs(&self.0)?)
    }
}

/// Like Git's `core.fsyncMethod=batch`: every file is written out, but the drive may still
/// have it in its cache. Then one small file is flushed. This empties that cache, and also
/// writes down all that the file system noted before.
#[cfg(windows)]
struct Together;

#[cfg(windows)]
impl Together {
    fn new(folder: &RecoveryFolder) -> Option<Self> {
        use std::{os::windows::io::AsRawHandle, ptr::null_mut};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_REMOTE_PROTOCOL_INFO, FileRemoteProtocolInfo, GetFileInformationByHandleEx,
            GetVolumeInformationByHandleW,
        };
        let dir = folder.dir.as_raw_handle();
        let mut remote = FILE_REMOTE_PROTOCOL_INFO::default();
        let len = size_of_val(&remote) as u32;
        let mut name = [0u16; 8];
        // Another machine also calls its drive NTFS. Only there, the first one works.
        let told = unsafe {
            let remote = (&raw mut remote).cast();
            GetFileInformationByHandleEx(dir, FileRemoteProtocolInfo, remote, len) == 0
                && GetVolumeInformationByHandleW(
                    dir,
                    null_mut(),
                    0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                ) != 0
        };
        let name = String::from_utf16_lossy(&name);
        let known = matches!(name.trim_end_matches('\0'), "NTFS" | "ReFS");
        (told && known).then_some(Self)
    }

    fn write_out(&self, file: &File) -> io::Result<()> {
        use std::{os::windows::io::AsRawHandle, ptr::null};
        use windows_sys::Wdk::Storage::FileSystem::NtFlushBuffersFileEx;
        use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
        const FLUSH_FLAGS_NO_SYNC: u32 = 2;
        let mut done = IO_STATUS_BLOCK::default();
        let file = file.as_raw_handle();
        crate::project::done(unsafe {
            NtFlushBuffersFileEx(file, FLUSH_FLAGS_NO_SYNC, null(), 0, &mut done)
        })
    }

    fn flush(&self, folder: &RecoveryFolder) -> io::Result<()> {
        let draft = folder.draft();
        let flushed = folder.write(&draft, 0o600, &mut |_| Ok(()), File::sync_all);
        folder.discard(&draft)?;
        flushed.map(drop)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
struct Together;

#[cfg(not(any(target_os = "linux", windows)))]
impl Together {
    fn new(_: &RecoveryFolder) -> Option<Self> {
        None
    }

    fn write_out(&self, file: &File) -> io::Result<()> {
        file.sync_all()
    }

    fn flush(&self, _: &RecoveryFolder) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::{Kernel, LinuxKernel};

    fn put<'a>(
        batch: &mut RecoveryBatch<'a, &'static str>,
        folder: &RecoveryFolder<'a>,
        name: &'static str,
        seen: Option<Fingerprint>,
    ) {
        let mut fill = |out: &mut dyn Write| out.write_all(b"new");
        let put = batch.put(name, folder, name.as_ref(), seen, 0o444, &mut fill);
        put.unwrap();
    }

    #[test]
    fn files_get_their_names_later_and_only_where_nothing_changed() {
        for each_alone in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let at = |path: &str| dir.path().join("work").join(path);
            fs::create_dir(at("")).unwrap();
            let paths = ["data", "keys"].map(|it| dir.path().join(it));
            let kernel = LinuxKernel::new(&paths[0], &paths[1], "127.0.0.1:0").unwrap();
            let kernel = kernel.with_project(at("")).unwrap();
            let recovery = kernel.recovery(kernel.projects()[0].identity()).unwrap();
            let root = recovery.root().unwrap();
            let print = |name: &str| {
                let file = root.open(name.as_ref()).unwrap();
                file.settled().unwrap()
            };
            let count = |path: &str| fs::read_dir(at(path)).unwrap().count();

            fs::write(at("a"), "old").unwrap();
            fs::write(at("b"), "old").unwrap();
            let inner = root.make_folder("inner".as_ref()).unwrap();
            let mut batch = root.batch();
            if each_alone {
                batch.together = None;
            }

            for (folder, name, seen) in [
                (&root, "a", print("a")),
                (&root, "b", print("b")),
                (&root, "inner", None),
                (&inner, "c", None),
            ] {
                put(&mut batch, folder, name, seen);
                assert_eq!(batch.is_full(), batch.together.is_none());
            }
            assert_eq!(fs::read(at("a")).unwrap(), b"old");
            assert_eq!((count(""), count("inner")), (6, 1));

            fs::write(at("b"), "by someone else").unwrap();
            let placed = batch.settle().into_iter();
            let placed: Vec<_> = placed
                .map(|(name, placed)| (name, placed.map_err(|e| e.kind())))
                .collect();
            let taken = Err(ErrorKind::AlreadyExists);
            let expected = [("a", Ok(())), ("b", taken), ("inner", taken), ("c", Ok(()))];
            assert_eq!(placed, expected);
            assert!(batch.settle().is_empty() && !batch.is_full());
            batch.flush().unwrap();
            assert_eq!(fs::read(at("a")).unwrap(), b"new");
            assert_eq!(fs::read(at("b")).unwrap(), b"by someone else");
            assert_eq!(fs::read(at("inner/c")).unwrap(), b"new");
            assert_eq!((count(""), count("inner")), (3, 1));

            // What never got its name doesn't stay.
            put(&mut batch, &root, "d", None);
            assert_eq!(count(""), 4);
            drop(batch);
            assert_eq!(count(""), 3);
        }
    }

    #[test]
    fn a_batch_is_full_before_much_waits() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["data", "keys", "work"].map(|it| dir.path().join(it));
        fs::create_dir(&paths[2]).unwrap();
        let kernel = LinuxKernel::new(&paths[0], &paths[1], "127.0.0.1:0").unwrap();
        let kernel = kernel.with_project(&paths[2]).unwrap();
        let recovery = kernel.recovery(kernel.projects()[0].identity()).unwrap();
        let root = recovery.root().unwrap();
        for (piece, most) in [(1, 256), (32 << 20, 2)] {
            let data = vec![0; piece];
            let mut batch = root.batch();
            let mut count = 0;
            while !batch.is_full() {
                let name = OsString::from(format!("{count}"));
                let mut fill = |out: &mut dyn Write| out.write_all(&data);
                batch.put((), &root, &name, None, 0o644, &mut fill).unwrap();
                count += 1;
            }
            let together = batch.together.is_some();
            assert_eq!(count, if together { most } else { 1 });
        }
        assert_eq!(fs::read_dir(&paths[2]).unwrap().count(), 0);
    }
}
