//! A grant to an already-open directory, not permission to open host paths.

use std::{
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use cap_fs_ext::MetadataExt;
use cap_std::fs::{Dir, File};

use crate::{KernelError, Result};

pub struct Entry {
    pub name: String,
    pub directory: bool,
}

/// The master side of a terminal. Dropping it ends the workspace lease.
#[async_trait::async_trait]
pub trait Terminal: Send + Sync + 'static {
    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize>;
    async fn write(&self, bytes: &[u8]) -> io::Result<()>;
    fn resize(&self, cols: u16, rows: u16) -> io::Result<()>;
}

#[async_trait::async_trait]
pub trait Project: Send + Sync + 'static {
    fn name(&self) -> &str;
    /// No host shell fallback. A project without an isolated worker is code-only.
    async fn terminal(&self, cols: u16, rows: u16) -> io::Result<Box<dyn Terminal>>;
    /// Keep writable project files separate from trusted application files.
    fn require_separate(&self, private: &Path) -> Result<()>;
    fn list(&self, directory: &str) -> io::Result<Vec<Entry>>;
    fn read(&self, path: &str, limit: usize) -> io::Result<Vec<u8>> {
        self.read_tracked(path, limit).map(|(bytes, _)| bytes)
    }
    /// Bytes and, on filesystems that have one, the owner's execute bit.
    fn read_tracked(&self, path: &str, limit: usize) -> io::Result<(Vec<u8>, Option<bool>)>;
    /// Replace an existing ordinary file only if its contents still match.
    fn replace(&self, path: &str, expected: &[u8], data: &[u8]) -> io::Result<()>;
    /// Read-only repository metadata. No discovery, config, hooks or alternates.
    fn git_file(&self, path: &str, limit: usize) -> io::Result<Vec<u8>>;
    fn git_packs(&self) -> io::Result<Vec<String>>;
}

pub(crate) struct ProjectDir {
    path: PathBuf,
    name: String,
    bridge: Option<PathBuf>,
    root: Dir,
    writing: Mutex<()>,
}

const MAX_ENTRIES: usize = 4096;
const DENIED: ErrorKind = ErrorKind::PermissionDenied;

impl ProjectDir {
    pub(crate) fn open(path: &Path, bridge: Option<PathBuf>) -> Result<Self> {
        if !path.is_absolute() || !path.symlink_metadata()?.is_dir() {
            return Err(KernelError::UnsafeProject);
        }
        let path = path.canonicalize()?;
        if path.parent().is_none() {
            return Err(KernelError::UnsafeProject);
        }
        #[cfg(unix)]
        if ["/keys", "/dev", "/proc", "/sys"]
            .iter()
            .any(|name| path.starts_with(name))
        {
            return Err(KernelError::UnsafeProject);
        }
        #[cfg(windows)]
        if !matches!(
            path.components().next(),
            Some(std::path::Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_))
        ) {
            return Err(KernelError::UnsafeProject);
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(KernelError::UnsafeProject)?
            .to_owned();
        #[cfg(target_os = "linux")]
        let bridge = bridge
            .map(|dir| crate::pty::check_bridge(&dir))
            .transpose()?;
        #[cfg(not(target_os = "linux"))]
        if bridge.is_some() {
            return Err(KernelError::UnsafeProject);
        }
        let root = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
        if let Some(dir) = &bridge
            && overlaps(&path, dir)
        {
            return Err(KernelError::UnsafeProject);
        }
        Ok(Self {
            path,
            name,
            bridge,
            root,
            writing: Mutex::new(()),
        })
    }

    fn directory(&self, path: &str) -> io::Result<Dir> {
        if path.is_empty() {
            return self.root.try_clone();
        }
        validate(path)?;
        if !path.split('/').all(visible) {
            return Err(DENIED.into());
        }
        descend(&self.root, path)
    }

    fn parent<'a>(&self, path: &'a str) -> io::Result<(Dir, &'a str)> {
        validate(path)?;
        let (parent, name) = split(path);
        if !visible(name) {
            return Err(DENIED.into());
        }
        Ok((self.directory(parent)?, name))
    }
}

fn overlaps(first: &Path, second: &Path) -> bool {
    first.starts_with(second) || second.starts_with(first)
}

/// A terminal gets a disposable copy, not a bind mount of a checkout which
/// might contain credentials, hooks, sockets or aliases to other files.
#[cfg(all(target_os = "linux", feature = "pty-worker"))]
pub fn seed_workspace(files: &[String]) -> Result<()> {
    use nix::sys::statvfs::{FsFlags, statvfs};

    let path = Path::new("/project");
    let source = ProjectDir::open(path, None)?;
    let flags = statvfs(path).map_err(io::Error::from)?.flags();
    let work = crate::linux::verify_scratch(Path::new("/jail/work"))?;
    crate::linux::verify_scratch(Path::new("/jail/tmp"))?;
    let target = Dir::open_ambient_dir(work, cap_std::ambient_authority())?;
    if !flags.contains(FsFlags::ST_RDONLY) || target.entries()?.next().is_some() {
        return Err(KernelError::UnsafeProject);
    }
    copy_selection(&source, &target, files)
}

#[cfg(any(test, all(target_os = "linux", feature = "pty-worker")))]
fn copy_selection(source: &dyn Project, target: &Dir, files: &[String]) -> Result<()> {
    let mut remaining = 16 * 1024 * 1024;
    if files.len() > 1024 {
        return Err(KernelError::UnsafeProject);
    }
    for path in files {
        let data = source.read(path, remaining.min(256 * 1024))?;
        if data.contains(&0) || std::str::from_utf8(&data).is_err() {
            return Err(KernelError::UnsafeProject);
        }
        remaining -= data.len();
        let (parent, _) = split(path);
        if !parent.is_empty() {
            target.create_dir_all(parent)?;
        }
        let mut options = cap_std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        target.open_with(path, &options)?.write_all(&data)?;
    }
    Ok(())
}

#[async_trait::async_trait]
impl Project for ProjectDir {
    fn name(&self) -> &str {
        &self.name
    }

    async fn terminal(&self, cols: u16, rows: u16) -> io::Result<Box<dyn Terminal>> {
        #[cfg(target_os = "linux")]
        if let Some(dir) = &self.bridge {
            let root = self.root.dir_metadata()?;
            return crate::pty::connect(dir, root.dev(), root.ino(), cols, rows).await;
        }
        let _ = (cols, rows);
        Err(ErrorKind::Unsupported.into())
    }

    fn require_separate(&self, private: &Path) -> Result<()> {
        let private = private.canonicalize()?;
        if overlaps(&self.path, &private)
            || self
                .bridge
                .as_ref()
                .is_some_and(|dir| overlaps(dir, &private))
        {
            return Err(KernelError::UnsafeProject);
        }
        Ok(())
    }

    fn list(&self, directory: &str) -> io::Result<Vec<Entry>> {
        entries(&self.directory(directory)?)
    }

    fn read_tracked(&self, path: &str, limit: usize) -> io::Result<(Vec<u8>, Option<bool>)> {
        let (dir, name) = self.parent(path)?;
        let file = ordinary(&dir, name)?;
        #[cfg(unix)]
        let executable = {
            use cap_std::fs::PermissionsExt;
            Some(file.metadata()?.permissions().mode() & 0o100 != 0)
        };
        #[cfg(not(unix))]
        let executable = None;
        Ok((contents(file, limit)?, executable))
    }

    fn replace(&self, path: &str, expected: &[u8], data: &[u8]) -> io::Result<()> {
        let _guard = self
            .writing
            .lock()
            .map_err(|_| io::Error::other("save failed"))?;
        let (dir, name) = self.parent(path)?;
        let original = ordinary(&dir, name)?;
        let permissions = original.metadata()?.permissions();
        if permissions.readonly() {
            return Err(DENIED.into());
        }
        #[cfg(unix)]
        {
            use cap_std::fs::PermissionsExt;
            if permissions.mode() & 0o7000 != 0 {
                return Err(DENIED.into());
            }
        }
        drop(original);
        let mut draft = cap_tempfile::TempFile::new(&dir)?;
        draft.as_file().set_permissions(permissions)?;
        draft.write_all(data)?;
        draft.as_file().sync_all()?;
        // Reopen under the same parent handle *after* flushing the draft.
        let mut current = Vec::new();
        ordinary(&dir, name)?
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut current)?;
        if current != expected {
            return Err(ErrorKind::AlreadyExists.into());
        }
        draft.replace(name)?;
        #[cfg(unix)]
        dir.open(".")?.sync_all()?;
        Ok(())
    }

    fn git_file(&self, path: &str, limit: usize) -> io::Result<Vec<u8>> {
        validate(path)?;
        let (parent, name) = split(path);
        let allowed = matches!(
            path,
            "HEAD" | "index" | "packed-refs" | "info/exclude" | "shallow"
        ) || path.starts_with("refs/heads/")
            || parent == "objects/pack" && pack_name(name)
            || parent
                .strip_prefix("objects/")
                .is_some_and(|fan| hex(fan, 2) && hex(name, 38));
        if !allowed {
            return Err(DENIED.into());
        }
        let git = descend(&self.root, ".git")?;
        let dir = if parent.is_empty() {
            git
        } else {
            descend(&git, parent)?
        };
        contents(ordinary(&dir, name)?, limit)
    }

    fn git_packs(&self) -> io::Result<Vec<String>> {
        Ok(entries(&descend(&self.root, ".git/objects/pack")?)?
            .into_iter()
            .filter(|e| !e.directory && pack_name(&e.name) && e.name.ends_with(".idx"))
            .map(|e| e.name)
            .collect())
    }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn pack_name(name: &str) -> bool {
    name.strip_prefix("pack-")
        .and_then(|s| s.rsplit_once('.'))
        .is_some_and(|(hash, ext)| hex(hash, 40) && matches!(ext, "idx" | "pack"))
}

fn validate(path: &str) -> io::Result<()> {
    if path.len() > 1024 || path.split('/').count() > 32 || !path.split('/').all(plain) {
        return Err(DENIED.into());
    }
    Ok(())
}

fn plain(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    !name.is_empty()
        && name.len() <= 255
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', ':', '~'])
        && !name.chars().any(char::is_control)
        && !matches!(
            stem.as_str(),
            "con" | "nul" | "aux" | "prn" | "conin$" | "conout$"
        )
        && !["com", "lpt"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                matches!(n.as_bytes(), [b'0'..=b'9']) || matches!(n, "\u{b9}" | "\u{b2}" | "\u{b3}")
            })
        })
}

fn visible(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (!lower.starts_with('.') || matches!(name, ".gitignore" | ".gitattributes"))
        && !matches!(
            lower.as_str(),
            "keys" | "credentials" | "credentials.json" | "id_rsa" | "id_ed25519"
        )
        && ![".key", ".pem", ".p12", ".pfx", ".akv"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}

fn entries(dir: &Dir) -> io::Result<Vec<Entry>> {
    let mut result = Vec::new();
    for (i, entry) in dir.entries()?.enumerate() {
        if i >= MAX_ENTRIES {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if plain(&name) && visible(&name) {
            let kind = entry.file_type()?;
            if kind.is_dir() || kind.is_file() {
                result.push(Entry {
                    name,
                    directory: kind.is_dir(),
                });
            }
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn contents(file: File, limit: usize) -> io::Result<Vec<u8>> {
    if file.metadata()?.len() > limit as u64 {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

fn ordinary(dir: &Dir, name: &str) -> io::Result<File> {
    let link = dir.symlink_metadata(name)?;
    if !link.is_file() {
        return Err(DENIED.into());
    }
    #[cfg(windows)]
    reject_reparse(&link)?;
    #[cfg(target_os = "linux")]
    let file = File::from_std(open_beneath(dir, name, rustix::fs::OFlags::NONBLOCK)?);
    #[cfg(not(target_os = "linux"))]
    let file = {
        use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
        let mut options = cap_std::fs::OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        dir.open_with(name, &options)?
    };
    let meta = file.metadata()?;
    #[cfg(windows)]
    reject_reparse(&meta)?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(DENIED.into());
    }
    Ok(file)
}

#[cfg(windows)]
fn reject_reparse(meta: &cap_std::fs::Metadata) -> io::Result<()> {
    use cap_std::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    if meta.file_attributes() & REPARSE_POINT != 0 {
        return Err(DENIED.into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn descend(dir: &Dir, path: &str) -> io::Result<Dir> {
    Ok(Dir::from_std_file(open_beneath(
        dir,
        path,
        rustix::fs::OFlags::DIRECTORY,
    )?))
}

#[cfg(target_os = "linux")]
fn open_beneath(dir: &Dir, path: &str, flags: rustix::fs::OFlags) -> io::Result<std::fs::File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    // NO_XDEV also excludes bind mounts, even on the same device.
    let file = openat2(
        dir,
        path,
        OFlags::CLOEXEC | OFlags::RDONLY | flags,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .map_err(|e| match e {
        rustix::io::Errno::LOOP | rustix::io::Errno::XDEV => io::Error::from(DENIED),
        other => other.into(),
    })?;
    Ok(file.into())
}

#[cfg(not(target_os = "linux"))]
fn descend(dir: &Dir, path: &str) -> io::Result<Dir> {
    use cap_fs_ext::DirExt;
    let mut current = dir.try_clone()?;
    for name in path.split('/') {
        #[cfg(windows)]
        reject_reparse(&current.symlink_metadata(name)?)?;
        current = current.open_dir_nofollow(name)?;
        if current.dir_metadata()?.dev() != dir.dir_metadata()?.dev() {
            return Err(DENIED.into());
        }
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_starts_with_only_the_selected_plain_files() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let project = ProjectDir::open(src.path(), None).unwrap();
        let work = Dir::open_ambient_dir(dest.path(), cap_std::ambient_authority()).unwrap();
        project.root.create_dir("src").unwrap();
        project.root.write("src/main.rs", "first").unwrap();
        project.root.write("src/other.rs", "second").unwrap();
        project.root.write(".env", "").unwrap();
        project.root.write("binary", [0xff]).unwrap();
        copy_selection(&project, &work, &["src/main.rs".into()]).unwrap();
        assert_eq!(work.read("src/main.rs").unwrap(), b"first");
        assert!(!work.exists("src/other.rs"));
        for refused in [".env", "../file", "binary", "src/main.rs"] {
            assert!(copy_selection(&project, &work, &[refused.into()]).is_err());
        }
        work.write("src/main.rs", "scratch").unwrap();
        assert_eq!(project.root.read("src/main.rs").unwrap(), b"first");
    }
}
