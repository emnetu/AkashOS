//! A whole project folder, for saving it and bringing it back.

use std::{
    ffi::{OsStr, OsString},
    io::{self, ErrorKind, Read, Write},
    path::{Component, Path},
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU64, Ordering::Relaxed},
    },
};

use cap_fs_ext::{DirExt, MetadataExt};
use cap_std::{
    fs::{Dir, DirEntry, File, FileType, Metadata, OpenOptions, Permissions},
    time::SystemTime,
};

use crate::project::{DENIED, ProjectDir, descend, move_new, plain_file, sync_parent};

mod batch;
mod held;
mod unchanged;
pub use batch::RecoveryBatch;

const DRAFT: &str = ".akash-";
/// Between the name of a draft and the one that something is about to get.
const RESPELL: &str = "=";

/// Reaches what [`crate::Project`] never hands out: `.git`, hidden and private files, and
/// files with several names. Only for saving a whole project and bringing it back.
///
/// Like everywhere else, no link is followed and nothing outside the folder is reached.
#[derive(Clone)]
pub struct ProjectRecovery(Arc<Recovery>);

struct Recovery {
    project: Arc<ProjectDir>,
    drafts: String,
    count: AtomicU64,
    /// How many ms may still be spent on waiting in vain.
    patience: AtomicI64,
}

/// An open folder. It stays the same one, whatever happens to its name. What is put here or
/// removed is only certain to survive a power cut after [`Self::sync`].
#[derive(Clone)]
pub struct RecoveryFolder<'a> {
    recovery: &'a Recovery,
    dir: Arc<Dir>,
}

pub struct RecoveryFile {
    file: File,
    opened: Fingerprint,
    mode: u32,
    names: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryKind {
    File,
    Folder,
    Link,
    /// A pipe, a socket or a device.
    Other,
}

/// Tells whether a file or a link is still the one that was read, without reading it again.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    place: (u64, u64),
    len: u64,
    written: Option<SystemTime>,
    /// Can't be set by a program, unlike the time above. Only Unix tells.
    changed: (i64, i64),
}

impl ProjectRecovery {
    pub(crate) fn new(project: Arc<ProjectDir>) -> io::Result<Self> {
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self(Arc::new(Recovery {
            project,
            drafts: format!("{DRAFT}{:016x}", u64::from_le_bytes(random)),
            count: AtomicU64::default(),
            patience: AtomicI64::default(),
        })))
    }

    pub fn root(&self) -> io::Result<RecoveryFolder<'_>> {
        let dir = self.0.project.root()?;
        self.0.patience.store(held::patience(&dir), Relaxed);
        Ok(RecoveryFolder {
            recovery: &self.0,
            dir: dir.into(),
        })
    }

    /// How the names start that this gives to what isn't complete yet. No two kernels have
    /// the same. Write it down before the first change: after a crash, [`Self::clear`]
    /// needs it to tell what was left from the person's own files.
    pub fn drafts(&self) -> &str {
        &self.0.drafts
    }

    /// Removes what was left half done under these names, up to `levels` folders deep, and
    /// nothing else. What only was about to get another spelling gets its name back.
    pub fn clear(&self, drafts: &[String], levels: usize) -> io::Result<()> {
        let drafts: Vec<_> = drafts.iter().filter(|name| is_draft(name)).collect();
        match drafts.is_empty() {
            true => Ok(()),
            false => self.root()?.clear(&drafts, levels),
        }
    }
}

impl RecoveryFolder<'_> {
    /// In no order. More than `most` are an error.
    pub fn entries(&self, most: usize) -> io::Result<Vec<(OsString, RecoveryKind)>> {
        self.list(most, |entry| {
            Ok((entry.file_name(), entry.file_type()?.into()))
        })
    }

    /// The same with sizes, for an estimate: a listing can lag behind what is in a file.
    pub fn sizes(&self, most: usize) -> io::Result<Vec<(OsString, RecoveryKind, u64)>> {
        self.list(most, |entry| {
            let meta = entry.metadata()?;
            Ok((entry.file_name(), meta.file_type().into(), meta.len()))
        })
    }

    fn list<T>(
        &self,
        most: usize,
        read: impl Fn(&DirEntry) -> io::Result<T>,
    ) -> io::Result<Vec<T>> {
        let mut found = Vec::new();
        for entry in self.dir.entries()? {
            if found.len() == most {
                return Err(ErrorKind::FileTooLarge.into());
            }
            match read(&entry?) {
                Ok(entry) => found.push(entry),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(found)
    }

    pub fn folder(&self, name: &OsStr) -> io::Result<Self> {
        leaf(name)?;
        Ok(Self {
            recovery: self.recovery,
            dir: descend(&self.dir, name)?.into(),
        })
    }

    pub fn open(&self, name: &OsStr) -> io::Result<RecoveryFile> {
        leaf(name)?;
        let (file, meta) = plain_file(&self.dir, name)?;
        Ok(RecoveryFile {
            file,
            opened: Fingerprint::of(&meta),
            mode: mode(&meta),
            names: meta.nlink(),
        })
    }

    /// Where a link points, as text.
    pub fn link(&self, name: &OsStr) -> io::Result<(OsString, Fingerprint)> {
        leaf(name)?;
        let meta = self.dir.symlink_metadata(name)?;
        let to = self.dir.read_link_contents(name)?;
        Ok((to.into_os_string(), Fingerprint::of(&meta)))
    }

    /// How this name is spelled here, or `None` when nothing has it. Where upper and lower
    /// case are the same, that isn't always the way it was asked for.
    pub fn spelled(&self, name: &OsStr) -> io::Result<Option<OsString>> {
        leaf(name)?;
        let Some(place) = self.place_of(name)? else {
            return Ok(None);
        };
        let names = self.dir.entries()?.map(|entry| Ok(entry?.file_name()));
        let names = names.collect::<io::Result<Vec<_>>>()?;
        if names.iter().any(|other| other == name) {
            return Ok(Some(name.into()));
        }
        let mut names = names.into_iter();
        Ok(names.find(|other| self.place_of(other).is_ok_and(|other| other == Some(place))))
    }

    pub fn mode(&self) -> io::Result<u32> {
        Ok(mode(&self.dir.dir_metadata()?))
    }

    /// Whether what is made in here belongs to its group is only ever added: a new folder has
    /// that from the one around it.
    pub fn set_mode(&self, mode: u32) -> io::Result<()> {
        #[cfg(unix)]
        {
            use cap_std::fs::PermissionsExt;
            let mut permissions = self.dir.dir_metadata()?.permissions();
            let now = permissions.mode() & 0o7777;
            let mode = now & 0o7000 | mode & FOLDER_BITS;
            // Linux would take that away from whoever isn't in the group.
            if mode != now {
                permissions.set_mode(mode);
                self.dir.set_permissions(".", permissions)?;
            }
        }
        #[cfg(not(unix))]
        let _ = mode;
        Ok(())
    }

    /// Puts a file here, all of it in one step. It only replaces `expected`, and without one
    /// the name has to be free. `fill` writes what goes into it.
    pub fn put(
        &self,
        name: &OsStr,
        expected: Option<&Fingerprint>,
        mode: u32,
        fill: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        leaf(name)?;
        let draft = self.draft();
        let written = self.write(&draft, mode, fill, File::sync_all);
        self.place(&draft, written.map(drop), name, expected)
    }

    /// Like [`Self::put`], with a link that points to `to`.
    pub fn put_link(
        &self,
        name: &OsStr,
        expected: Option<&Fingerprint>,
        to: &OsStr,
    ) -> io::Result<()> {
        leaf(name)?;
        let link = |name: &OsStr| {
            #[cfg(unix)]
            return self.dir.symlink_contents(to, name);
            #[cfg(not(unix))]
            self.dir.symlink(to, name)
        };
        if expected.is_none() {
            return link(name);
        }
        let draft = self.draft();
        self.place(&draft, link(&draft), name, expected)
    }

    /// Changes only the spelling of a name, where the file system takes both for the same.
    pub fn respell(&self, name: &OsStr, to: &OsStr) -> io::Result<()> {
        leaf(name)?;
        leaf(to)?;
        let _guard = self.recovery.project.guard()?;
        // Some file systems do nothing when both are the same, so this takes two steps. The
        // name in between says which one it should get.
        let to = to.to_str().ok_or(DENIED)?;
        let draft = OsString::from(format!("{}{RESPELL}{to}", self.recovery.drafts));
        self.patiently(|| self.dir.rename(name, &self.dir, &draft))?;
        let moved = self.patiently(|| self.move_new(&draft, to.as_ref()));
        if moved.is_err() {
            self.patiently(|| self.dir.rename(&draft, &self.dir, name))?;
        }
        moved
    }

    pub fn make_folder(&self, name: &OsStr) -> io::Result<Self> {
        leaf(name)?;
        self.dir.create_dir(name)?;
        self.folder(name)
    }

    /// Removes a file or a link, never what it points to.
    pub fn remove(&self, name: &OsStr, expected: &Fingerprint) -> io::Result<()> {
        leaf(name)?;
        self.patiently(|| {
            let _guard = self.recovery.project.guard()?;
            self.release(name, expected)?;
            self.dir.remove_file_or_symlink(name)
        })
    }

    /// Only when nothing is in it.
    pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
        leaf(name)?;
        self.patiently(|| {
            let _guard = self.recovery.project.guard()?;
            // Windows would remove a junction as if it were an empty folder.
            drop(descend(&self.dir, name)?);
            self.dir.remove_dir(name)
        })
    }

    pub fn sync(&self) -> io::Result<()> {
        match sync_parent(&self.dir) {
            // Not every file system can do this with a folder.
            Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => {
                Ok(())
            }
            synced => synced,
        }
    }

    /// Returns how much was written.
    fn write(
        &self,
        draft: &OsStr,
        mode: u32,
        fill: &mut dyn FnMut(&mut dyn Write) -> io::Result<()>,
        flush: impl FnOnce(&File) -> io::Result<()>,
    ) -> io::Result<u64> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        // Nobody else may read a private file while it is written.
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = self.dir.open_with(draft, &options)?;
        fill(&mut file)?;
        let meta = file.metadata()?;
        file.set_permissions(permissions(meta.permissions(), mode))?;
        flush(&file)?;
        Ok(meta.len())
    }

    /// Gives a draft its name, or removes it.
    fn place(
        &self,
        draft: &OsStr,
        written: io::Result<()>,
        name: &OsStr,
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        let place = || {
            let _guard = self.recovery.project.guard()?;
            let Some(expected) = expected else {
                return self.move_new(draft, name);
            };
            self.release(name, expected)?;
            self.dir.rename(draft, &self.dir, name)
        };
        let placed = written.and_then(|()| self.patiently(place));
        if placed.is_err() {
            self.discard(draft)?;
        }
        placed
    }

    fn discard(&self, draft: &OsStr) -> io::Result<()> {
        match self.dir.symlink_metadata(draft) {
            Ok(meta) => {
                self.unprotect(draft, &meta)?;
                self.dir.remove_file_or_symlink(draft)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn draft(&self) -> OsString {
        let Recovery { drafts, count, .. } = self.recovery;
        format!("{drafts}-{}", count.fetch_add(1, Relaxed)).into()
    }

    fn clear(&self, drafts: &[&String], levels: usize) -> io::Result<()> {
        let mut cleared = Ok(());
        for (name, kind) in self.entries(usize::MAX)? {
            let left = drafts
                .iter()
                .find_map(|draft| name.to_str()?.strip_prefix(*draft));
            let folder = kind == RecoveryKind::Folder;
            let inside = |name: &OsStr| match self.folder(name) {
                Ok(inner) if levels > 0 => inner.clear(drafts, levels - 1),
                // Where this can't go, nothing was put either.
                _ => Ok(()),
            };
            let done = match left.and_then(|left| left.split_at_checked(1)) {
                Some(("-", number)) if !folder && number.parse::<u64>().is_ok() => {
                    self.discard(&name)
                }
                Some((RESPELL, to)) => self.give(&name, to.as_ref()).and_then(|()| match folder {
                    true => inside(to.as_ref()),
                    false => Ok(()),
                }),
                _ if folder => inside(&name),
                _ => Ok(()),
            };
            cleared = cleared.and(done);
        }
        cleared
    }

    fn give(&self, draft: &OsStr, name: &OsStr) -> io::Result<()> {
        leaf(name)?;
        let _guard = self.recovery.project.guard()?;
        self.move_new(draft, name)
    }

    fn move_new(&self, name: &OsStr, to: &OsStr) -> io::Result<()> {
        use ErrorKind::{InvalidInput, Unsupported};
        match move_new(&self.dir, name, &self.dir, to) {
            // Not every file system can refuse to replace something.
            Err(e) if matches!(e.kind(), InvalidInput | Unsupported) => {
                if self.place_of(to)?.is_some() {
                    return Err(ErrorKind::AlreadyExists.into());
                }
                self.dir.rename(name, &self.dir, to)
            }
            moved => moved,
        }
    }

    /// Two names with the same place lead to the same thing.
    fn place_of(&self, name: &OsStr) -> io::Result<Option<(u64, u64)>> {
        match self.dir.symlink_metadata(name) {
            Ok(meta) => Ok(Some((meta.dev(), meta.ino()))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Makes sure this is still `expected` and may go.
    fn release(&self, name: &OsStr, expected: &Fingerprint) -> io::Result<()> {
        let meta = self.dir.symlink_metadata(name)?;
        if Fingerprint::of(&meta) != *expected {
            return Err(ErrorKind::AlreadyExists.into());
        }
        self.unprotect(name, &meta)
    }

    /// Windows neither replaces nor removes a write-protected file, and Git protects
    /// everything it stores.
    fn unprotect(&self, name: &OsStr, meta: &Metadata) -> io::Result<()> {
        if cfg!(windows) && meta.is_file() && meta.permissions().readonly() {
            let open = permissions(meta.permissions(), 0o644);
            self.dir.set_permissions(name, open)?;
        }
        Ok(())
    }
}

impl RecoveryFile {
    pub fn size(&self) -> u64 {
        self.opened.len
    }

    /// The nine permission bits. Where files have none, only whether it is write-protected.
    pub fn mode(&self) -> u32 {
        self.mode
    }

    /// How many names lead to it, here and anywhere else.
    pub fn names(&self) -> u64 {
        self.names
    }

    /// Whether this is the file that was read before, and nobody has changed it since.
    pub fn is(&self, before: &Fingerprint) -> bool {
        self.opened == *before
    }

    /// `None` when somebody changed it since it was opened, so that what was read can be a
    /// mixture.
    pub fn settled(&self) -> io::Result<Option<Fingerprint>> {
        let now = Fingerprint::of(&self.file.metadata()?);
        Ok((now == self.opened).then_some(now))
    }
}

impl Read for RecoveryFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.file.read(out)
    }
}

impl From<FileType> for RecoveryKind {
    fn from(kind: FileType) -> Self {
        if kind.is_symlink() {
            Self::Link
        } else if kind.is_dir() {
            Self::Folder
        } else if kind.is_file() {
            Self::File
        } else {
            Self::Other
        }
    }
}

impl Fingerprint {
    fn of(meta: &Metadata) -> Self {
        #[cfg(unix)]
        let changed = {
            use cap_std::fs::MetadataExt;
            (meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(not(unix))]
        let changed = (0, 0);
        Self {
            place: (meta.dev(), meta.ino()),
            len: meta.len(),
            written: meta.modified().ok(),
            changed,
        }
    }
}

/// Names come from a checkpoint here, so this is what keeps them inside the folder.
fn leaf(name: &OsStr) -> io::Result<()> {
    let mut parts = Path::new(name).components();
    let single = matches!(parts.next(), Some(Component::Normal(only)) if only == name);
    let stream = cfg!(windows) && name.as_encoded_bytes().contains(&b':');
    if !single || parts.next().is_some() || stream {
        return Err(DENIED.into());
    }
    Ok(())
}

fn is_draft(name: &str) -> bool {
    let random = name.strip_prefix(DRAFT);
    random.is_some_and(|it| it.len() == 16 && it.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Besides the rights: what is made in here belongs to its group, and only owners remove
/// something. A program never gets the rights of its owner back.
#[cfg(unix)]
const FOLDER_BITS: u32 = 0o3777;

fn mode(meta: &Metadata) -> u32 {
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt;
        meta.permissions().mode() & if meta.is_dir() { FOLDER_BITS } else { 0o777 }
    }
    #[cfg(not(unix))]
    match (meta.is_dir(), meta.permissions().readonly()) {
        (true, _) => 0o755,
        (false, true) => 0o444,
        (false, false) => 0o644,
    }
}

fn permissions(mut now: Permissions, mode: u32) -> Permissions {
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt;
        now.set_mode(mode & 0o777);
    }
    #[cfg(not(unix))]
    now.set_readonly(mode & 0o200 == 0);
    now
}
