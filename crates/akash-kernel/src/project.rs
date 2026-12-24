//! A grant to an already-open directory, not permission to open host paths.

use std::{
    ffi::OsStr,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use cap_fs_ext::{DirEntryExt, MetadataExt};
use cap_std::fs::{Dir, File, Metadata, Permissions};
use sha2::{Digest, Sha256};

use crate::{GitRemote, KernelError, Result, persons_git::PersonsGit, remotes::remotes};

mod ignored;
mod private;

pub use private::{private_project_folder, private_project_path};

use ignored::Rules;
use private::Says;

pub struct Entry {
    pub name: String,
    pub directory: bool,
    pub private: bool,
    pub blocked: bool,
    pub link: bool,
    pub size: Option<u64>,
}

/// A short-lived read batch. Keep the validated parent handle while reading
/// adjacent entries, never file contents or handles across requests.
pub struct ProjectReader<'a> {
    project: &'a ProjectDir,
    parents: Vec<(String, Dir)>,
    rules: Rules,
}

/// A single explicit editor operation. Automatic clients use `Project`'s
/// non-private operations instead.
pub struct ProjectEditor<'a> {
    project: &'a ProjectDir,
    allow_private: bool,
}

/// A bounded, post-order list of exactly what the editor is about to remove.
pub struct FolderRemoval<'a> {
    editor: &'a ProjectEditor<'a>,
    entries: Vec<Removal>,
}

#[derive(PartialEq)]
struct Removal {
    path: String,
    place: (u64, u64),
    permissions: Permissions,
    data: Option<Vec<u8>>,
}

impl ProjectReader<'_> {
    fn directory(&mut self, path: &str) -> io::Result<&Dir> {
        if path.is_empty() {
            return Ok(&self.project.root);
        }
        let mut depth = 0;
        for name in path.split('/') {
            if self
                .parents
                .get(depth)
                .is_none_or(|(cached, _)| cached != name)
            {
                self.parents.truncate(depth);
                let parent = self
                    .parents
                    .last()
                    .map_or(&self.project.root, |(_, dir)| dir);
                self.parents.push((name.to_owned(), descend(parent, name)?));
            }
            depth += 1;
        }
        Ok(&self.parents[depth - 1].1)
    }

    /// No per-file stat for searches. The file is still checked on open.
    pub fn scan(&mut self, directory: &str) -> io::Result<Vec<Entry>> {
        if !directory.is_empty() {
            check_project_path(directory)?;
        }
        if private_project_folder(directory) {
            return Err(DENIED.into());
        }
        let mut found = entries(self.directory(directory)?, directory, false)?;
        self.judge(directory, &mut found);
        Ok(found)
    }

    fn judge(&mut self, directory: &str, entries: &mut [Entry]) {
        for entry in entries {
            let path = join(directory, &entry.name);
            entry.private = match entry.directory {
                true => private_project_folder(&path),
                false => self.is_private(&path),
            };
        }
    }

    /// Whether a file probably holds a sign-in or a key. The person is asked before AkashOS opens
    /// it, and an agent never gets it.
    pub fn is_private(&mut self, path: &str) -> bool {
        match private::says(path) {
            Says::Ordinary => false,
            Says::Perhaps => self.is_left_out(path).unwrap_or(true),
            Says::Private => true,
        }
    }

    pub fn read_tracked(
        &mut self,
        path: &str,
        limit: usize,
    ) -> io::Result<(Vec<u8>, Option<bool>)> {
        if self.is_private(path) {
            return Err(DENIED.into());
        }
        self.read_private(path, limit)
    }

    /// Includes private names only for an explicitly requested file.
    pub fn read_private(
        &mut self,
        path: &str,
        limit: usize,
    ) -> io::Result<(Vec<u8>, Option<bool>)> {
        check_project_path(path)?;
        let (parent, name) = split(path);
        let file = ordinary(self.directory(parent)?, name)?;
        #[cfg(unix)]
        let executable = Some(executable(&file.metadata()?.permissions()));
        #[cfg(not(unix))]
        let executable = None;
        Ok((contents(file, limit)?, executable))
    }
}

/// The worker stops writing at this deadline, then reports the accepted prefix.
pub const TERMINAL_INPUT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Dropping the terminal ends the workspace lease.
#[async_trait::async_trait]
pub trait Terminal: Send + Sync + 'static {
    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize>;
    /// One input request. A short count is final, including zero on a stall.
    /// An error means the accepted count is unknown. Never replay the input.
    async fn write(&self, bytes: &[u8]) -> io::Result<usize>;
    async fn resize(&self, cols: u16, rows: u16) -> io::Result<()>;
    /// Bind a service-assigned owner to this lease, never to terminal output.
    /// A worker without readings can still provide a working terminal.
    fn report_usage(
        &mut self,
        _jobs: &crate::Workloads,
        _owner: akash_proto::MachineOwner,
    ) -> bool {
        false
    }
}

#[async_trait::async_trait]
pub trait Project: Send + Sync + 'static {
    fn name(&self) -> &str;
    /// The same for this folder after every restart, and never its path. What AkashOS keeps
    /// about a project is kept under this.
    fn identity(&self) -> &str;
    /// The name of the folder it lies in, to tell two projects with the same name apart.
    fn inside(&self) -> Option<&str>;
    /// Whether it has an isolated worker. That one can still fail to answer.
    fn has_terminal(&self) -> bool;
    /// No host shell fallback. A project without an isolated worker is code-only.
    async fn terminal(&self, cols: u16, rows: u16) -> io::Result<Box<dyn Terminal>>;
    /// Keep writable project files separate from trusted application files.
    fn require_separate(&self, private: &Path) -> Result<()>;
    /// Names for the person, including entries that cannot safely be opened.
    fn browse(&self, directory: &str) -> io::Result<Vec<Entry>>;
    /// Automatic walks never descend into a private directory or a link.
    fn list(&self, directory: &str) -> io::Result<Vec<Entry>> {
        let mut entries = self.browse(directory)?;
        entries.retain(|entry| !entry.private && !entry.blocked);
        Ok(entries)
    }
    fn read(&self, path: &str, limit: usize) -> io::Result<Vec<u8>> {
        self.read_tracked(path, limit).map(|(bytes, _)| bytes)
    }
    /// Only after an explicit request from the person. Does not relax link,
    /// size, path or Git metadata restrictions.
    fn read_private(&self, path: &str, limit: usize) -> io::Result<Vec<u8>>;
    fn reader(&self) -> ProjectReader<'_>;
    /// See [`ProjectReader::is_private`].
    fn is_private(&self, path: &str) -> bool {
        self.reader().is_private(path)
    }
    /// Bytes and, on filesystems that have one, the owner's execute bit.
    fn read_tracked(&self, path: &str, limit: usize) -> io::Result<(Vec<u8>, Option<bool>)> {
        self.reader().read_tracked(path, limit)
    }
    fn editor(&self, allow_private: bool) -> ProjectEditor<'_>;
    /// Replace an existing ordinary file only if its contents still match.
    fn replace(&self, path: &str, expected: &[u8], data: &[u8]) -> io::Result<()> {
        self.editor(false).replace(path, expected, data)
    }
    /// Put a new file where nothing is yet, with the folders it needs. Never replaces anything.
    /// `executable` only means something on filesystems that have such a bit.
    fn create(&self, path: &str, data: &[u8], executable: bool) -> io::Result<()> {
        self.editor(false).create(path, data, executable)
    }
    /// Remove an ordinary file only if its contents still match.
    fn remove(&self, path: &str, expected: &[u8]) -> io::Result<()> {
        self.editor(false).remove(path, expected)
    }
    /// Remove a folder only if nothing is in it.
    fn remove_folder(&self, path: &str) -> io::Result<()> {
        self.editor(false).remove_folder(path)
    }
    /// Read-only repository metadata. No discovery, config, hooks or alternates.
    fn git_file(&self, path: &str, limit: usize) -> io::Result<Vec<u8>>;
    /// What the person has Git ignore in every repository, or in this one from a list that
    /// lies elsewhere (`core.excludesFile`). Empty without such a list. An error when it
    /// can't be seen, as in a container: that isn't the person's computer.
    fn git_excludes(&self, limit: usize) -> io::Result<Vec<u8>>;
    fn git_packs(&self) -> io::Result<Vec<String>>;
    fn git_heads(&self) -> io::Result<Vec<String>>;
    /// Where the repository is fetched from. None without a repository. An error when its Git
    /// folder lies somewhere AkashOS wasn't given.
    fn git_remotes(&self) -> io::Result<Vec<GitRemote>>;
}

pub(crate) struct ProjectDir {
    path: PathBuf,
    name: String,
    identity: String,
    inside: Option<String>,
    #[cfg(target_os = "linux")]
    bridge: Option<crate::pty::Bridge>,
    root: Dir,
    git: Option<GrantedGit>,
    pub(crate) persons_git: Option<PersonsGit>,
    writing: Mutex<()>,
}

struct GrantedGit {
    path: PathBuf,
    common: Dir,
    worktree: Option<Dir>,
}

impl GrantedGit {
    fn open(root: &Dir, path: &Path) -> Result<Self> {
        let path = local_root(path)?;
        let common = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
        // The launcher's mount is the authority, not this host path. At most
        // select one validated worktrees/<name> inside the granted directory.
        let pointer = git_pointer(root)?;
        let mut parts = pointer.rsplit(['/', '\\']);
        let worktree = match (parts.next(), parts.next()) {
            (Some(name), Some("worktrees")) => {
                if !project_name(name) {
                    return Err(KernelError::UnsafeProject);
                }
                let dir = descend(&common, format!("worktrees/{name}"))?;
                let back = contents(ordinary(&dir, "commondir")?, 32)?;
                if !matches!(back.trim_ascii(), b"../.." | b"..\\..") {
                    return Err(KernelError::UnsafeProject);
                }
                Some(dir)
            }
            _ => None,
        };
        Ok(Self {
            path,
            common,
            worktree,
        })
    }
}

fn git_pointer(root: &Dir) -> io::Result<String> {
    let data = contents(ordinary(root, ".git")?, 4096)?;
    let pointer = std::str::from_utf8(&data)
        .ok()
        .and_then(|text| text.trim_end_matches(['\r', '\n']).strip_prefix("gitdir: "))
        .filter(|p| !p.is_empty() && !p.contains(['\r', '\n', '\0']))
        .ok_or(DENIED)?;
    Ok(pointer.to_owned())
}

const MAX_ENTRIES: usize = 32_768;
pub(crate) const DENIED: ErrorKind = ErrorKind::PermissionDenied;

fn local_root(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(KernelError::UnsafeProject);
    }
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(KernelError::UnsafeProject);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(KernelError::UnsafeProject);
        }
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
    Ok(path)
}

impl ProjectDir {
    /// `real` is the launcher's word for which folder it really is, and what that one lies in.
    /// In a container every project has a path like `/projects/name`, which two different
    /// folders can share.
    pub(crate) fn open(
        path: &Path,
        bridge: Option<PathBuf>,
        real: Option<(String, Option<String>)>,
        git_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let path = local_root(path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| plain(s))
            .ok_or(KernelError::UnsafeProject)?
            .to_owned();
        #[cfg(target_os = "linux")]
        let bridge = bridge
            .map(|dir| crate::pty::check_bridge(&dir, &path))
            .transpose()?;
        #[cfg(target_os = "linux")]
        if bridge.is_some() {
            use nix::unistd::{AccessFlags, access};
            access(
                &path,
                AccessFlags::R_OK | AccessFlags::W_OK | AccessFlags::X_OK,
            )
            .map_err(|_| KernelError::UnsafeProject)?;
        }
        #[cfg(not(target_os = "linux"))]
        if bridge.is_some() {
            return Err(KernelError::UnsafeProject);
        }
        let (identity, inside) = match real {
            Some((id, inside)) if hex(&id, 64) => (id.to_ascii_lowercase(), inside),
            Some(_) => return Err(KernelError::UnsafeProject),
            None => {
                let inside = path.parent().and_then(Path::file_name);
                let inside = inside.and_then(|s| s.to_str()).map(str::to_owned);
                (identity(&path), inside)
            }
        };
        // Only for people to read, so an odd name is left out and nothing is refused.
        let inside = inside.filter(|s| plain(s) && !s.contains('/'));
        let root = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
        let git = git_dir
            .as_deref()
            .map(|p| GrantedGit::open(&root, p))
            .transpose()?;
        if let Some(git) = &git {
            separate(&path, &git.path)?;
        }
        #[cfg(target_os = "linux")]
        if let Some(bridge) = &bridge {
            separate(&path, &bridge.path)?;
            if let Some(git) = &git {
                separate(&git.path, &bridge.path)?;
            }
        }
        Ok(Self {
            path,
            name,
            identity,
            inside,
            #[cfg(target_os = "linux")]
            bridge,
            root,
            git,
            persons_git: None,
            writing: Mutex::new(()),
        })
    }

    fn git_directory(&self, per_worktree: bool) -> io::Result<Dir> {
        if let Some(git) = &self.git {
            if per_worktree && let Some(worktree) = &git.worktree {
                return worktree.try_clone();
            }
            return git.common.try_clone();
        }
        match descend(&self.root, ".git") {
            Err(_)
                if self
                    .root
                    .symlink_metadata(".git")
                    .is_ok_and(|m| m.is_file()) =>
            {
                Err(ErrorKind::Unsupported.into())
            }
            result => result,
        }
    }

    /// The repository's own. They can hold a password, so they stay in this crate.
    fn git_settings(&self) -> io::Result<Vec<u8>> {
        contents(ordinary(&self.git_directory(false)?, "config")?, 256 << 10)
    }

    pub(crate) fn root(&self) -> io::Result<Dir> {
        self.root.try_clone()
    }

    fn directory(&self, path: &str) -> io::Result<Dir> {
        if path.is_empty() {
            return self.root();
        }
        check_project_path(path)?;
        descend(&self.root, path)
    }

    pub(crate) fn guard(&self) -> io::Result<std::sync::MutexGuard<'_, ()>> {
        self.writing
            .lock()
            .map_err(|_| io::Error::other("save failed"))
    }
}

/// `path` is canonical, so Windows has already settled its upper and lower case.
fn identity(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

fn separate(first: &Path, second: &Path) -> Result<()> {
    if first.starts_with(second) || second.starts_with(first) {
        return Err(KernelError::UnsafeProject);
    }
    // Two bind mounts of the same volume have different canonical paths.
    #[cfg(target_os = "linux")]
    {
        let (a, b) = (first.metadata()?, second.metadata()?);
        if (a.dev(), a.ino()) == (b.dev(), b.ino()) {
            return Err(KernelError::UnsafeProject);
        }
    }
    Ok(())
}

#[async_trait::async_trait]
impl Project for ProjectDir {
    fn name(&self) -> &str {
        &self.name
    }

    fn identity(&self) -> &str {
        &self.identity
    }

    fn inside(&self) -> Option<&str> {
        self.inside.as_deref()
    }

    #[cfg(target_os = "linux")]
    fn has_terminal(&self) -> bool {
        self.bridge.is_some()
    }

    #[cfg(not(target_os = "linux"))]
    fn has_terminal(&self) -> bool {
        false
    }

    async fn terminal(&self, cols: u16, rows: u16) -> io::Result<Box<dyn Terminal>> {
        #[cfg(target_os = "linux")]
        if let Some(bridge) = &self.bridge {
            let root = self.root.dir_metadata()?;
            return crate::pty::connect(bridge, root.dev(), root.ino(), cols, rows).await;
        }
        let _ = (cols, rows);
        Err(ErrorKind::Unsupported.into())
    }

    fn require_separate(&self, private: &Path) -> Result<()> {
        let private = private.canonicalize()?;
        separate(&self.path, &private)?;
        if let Some(git) = &self.git {
            separate(&git.path, &private)?;
        }
        #[cfg(target_os = "linux")]
        if let Some(bridge) = &self.bridge {
            separate(&bridge.path, &private)?;
        }
        Ok(())
    }

    fn browse(&self, directory: &str) -> io::Result<Vec<Entry>> {
        let mut found = entries(&self.directory(directory)?, directory, true)?;
        self.reader().judge(directory, &mut found);
        Ok(found)
    }

    fn read_private(&self, path: &str, limit: usize) -> io::Result<Vec<u8>> {
        self.reader()
            .read_private(path, limit)
            .map(|(bytes, _)| bytes)
    }

    fn reader(&self) -> ProjectReader<'_> {
        ProjectReader {
            project: self,
            parents: Vec::new(),
            rules: Rules::default(),
        }
    }

    fn editor(&self, allow_private: bool) -> ProjectEditor<'_> {
        ProjectEditor {
            project: self,
            allow_private,
        }
    }

    fn git_file(&self, path: &str, limit: usize) -> io::Result<Vec<u8>> {
        check_project_path(path)?;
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
        let git = self.git_directory(matches!(path, "HEAD" | "index"))?;
        let dir = if parent.is_empty() {
            git
        } else {
            descend(&git, parent)?
        };
        if parent.starts_with("objects/") {
            let (file, meta) = plain_file(&dir, name.as_ref())?;
            let raw = contents(file, limit.min(32 << 20))?;
            if meta.nlink() != 1 {
                verify_shared_object(parent, name, &raw)?;
            }
            return Ok(raw);
        }
        contents(ordinary(&dir, name)?, limit)
    }

    fn git_excludes(&self, limit: usize) -> io::Result<Vec<u8>> {
        let persons = self.persons_git.as_ref().ok_or(ErrorKind::Unsupported)?;
        let settings = match self.git_settings() {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::Unsupported) => vec![],
            settings => settings?,
        };
        let folder = match &self.git {
            Some(git) => git.path.clone(),
            None => self.path.join(".git"),
        };
        persons.excludes(&settings, &folder, limit)
    }

    fn git_remotes(&self) -> io::Result<Vec<GitRemote>> {
        match self.git_settings() {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            settings => settings.map(|settings| remotes(&settings)),
        }
    }

    fn git_packs(&self) -> io::Result<Vec<String>> {
        Ok(entries(
            &descend(&self.git_directory(false)?, "objects/pack")?,
            "",
            false,
        )?
        .into_iter()
        .filter(|e| !e.blocked && !e.directory && pack_name(&e.name) && e.name.ends_with(".idx"))
        .map(|e| e.name)
        .collect())
    }

    fn git_heads(&self) -> io::Result<Vec<String>> {
        let git = self.git_directory(false)?;
        let mut names = Vec::new();
        let mut pending = vec!["refs/heads".to_owned()];
        let mut remaining = 4096usize;
        while let Some(path) = pending.pop() {
            let dir = match descend(&git, &path) {
                Err(e) if path == "refs/heads" && e.kind() == ErrorKind::NotFound => break,
                dir => dir?,
            };
            for entry in entries(&dir, &path, false)? {
                remaining = remaining.checked_sub(1).ok_or(ErrorKind::FileTooLarge)?;
                if entry.name.ends_with(".lock") {
                    continue;
                }
                if entry.blocked {
                    return Err(DENIED.into());
                }
                let name = format!("{path}/{}", entry.name);
                if entry.directory {
                    pending.push(name);
                } else {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }
}

impl ProjectEditor<'_> {
    /// By their names only, so an agent can add a file that Git leaves out.
    fn check(&self, path: &str, folder: bool) -> io::Result<()> {
        check_project_path(path)?;
        let private = match folder {
            true => private_project_folder(path),
            false => private_project_path(path),
        };
        if private && !self.allow_private {
            return Err(DENIED.into());
        }
        Ok(())
    }

    fn parent<'a>(&self, path: &'a str, folder: bool) -> io::Result<(Dir, &'a str)> {
        self.check(path, folder)?;
        let (parent, name) = split(path);
        Ok((self.project.directory(parent)?, name))
    }

    pub fn replace(&self, path: &str, expected: &[u8], data: &[u8]) -> io::Result<()> {
        let _guard = self.project.guard()?;
        let (dir, name) = self.parent(path, false)?;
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
        draft.as_file().set_permissions(permissions.clone())?;
        draft.write_all(data)?;
        draft.as_file().sync_all()?;
        // Reopen under the same parent handle *after* flushing the draft.
        let current = ordinary(&dir, name)?;
        if current.metadata()?.permissions() != permissions {
            return Err(ErrorKind::AlreadyExists.into());
        }
        unchanged(current, expected)?;
        draft.replace(name)?;
        sync_parent(&dir)
    }

    pub fn create(&self, path: &str, data: &[u8], executable: bool) -> io::Result<()> {
        self.check(path, false)?;
        let (parent, name) = split(path);
        let _guard = self.project.guard()?;
        let mut dir = self.project.root.try_clone()?;
        for folder in parent.split('/').filter(|folder| !folder.is_empty()) {
            dir = match descend(&dir, folder) {
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    dir.create_dir(folder)?;
                    sync_parent(&dir)?;
                    descend(&dir, folder)?
                }
                found => found?,
            };
        }
        let mut options = cap_std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if executable {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o777);
        }
        #[cfg(not(unix))]
        let _ = executable;
        let mut file = dir.open_with(name, &options)?;
        let written = file.write_all(data).and_then(|()| file.sync_all());
        drop(file);
        if written.is_err() {
            dir.remove_file(name)?;
        }
        written?;
        sync_parent(&dir)
    }

    pub fn create_folder(&self, path: &str) -> io::Result<()> {
        let _guard = self.project.guard()?;
        let (dir, name) = self.parent(path, true)?;
        dir.create_dir(name)?;
        sync_parent(&dir)
    }

    pub fn remove(&self, path: &str, expected: &[u8]) -> io::Result<()> {
        let _guard = self.project.guard()?;
        self.remove_one(path, Some(expected), None)
    }

    pub fn remove_folder(&self, path: &str) -> io::Result<()> {
        let _guard = self.project.guard()?;
        self.remove_one(path, None, None)
    }

    fn remove_one(
        &self,
        path: &str,
        expected: Option<&[u8]>,
        planned: Option<&Removal>,
    ) -> io::Result<()> {
        let (dir, name) = self.parent(path, expected.is_none())?;
        if let Some(expected) = expected {
            let file = ordinary(&dir, name)?;
            let meta = file.metadata()?;
            if meta.permissions().readonly() {
                return Err(DENIED.into());
            }
            if let Some(entry) = planned {
                entry.check(&meta)?;
            }
            unchanged(file, expected)?;
            dir.remove_file(name)?;
        } else {
            // Windows would remove a junction as if it were an empty folder.
            let folder = descend(&dir, name)?;
            if let Some(entry) = planned {
                entry.check(&folder.dir_metadata()?)?;
            }
            drop(folder);
            dir.remove_dir(name)?;
        }
        sync_parent(&dir)
    }

    pub fn plan_folder_removal(&self, path: &str) -> io::Result<FolderRemoval<'_>> {
        let (parent, name) = self.parent(path, true)?;
        if parent.dir_metadata()?.permissions().readonly() {
            return Err(DENIED.into());
        }
        let mut plan = FolderRemoval {
            editor: self,
            entries: Vec::new(),
        };
        let mut room = 1024;
        let mut bytes = 16 << 20;
        let folder = descend(&parent, name)?;
        plan.visit(
            &mut self.project.reader(),
            folder,
            path.into(),
            &mut room,
            &mut bytes,
        )?;
        Ok(plan)
    }

    /// `None` is a directory move, never an unchecked file move.
    pub fn rename(&self, path: &str, to: &str, expected: Option<&[u8]>) -> io::Result<()> {
        let _guard = self.project.guard()?;
        let (from, name) = self.parent(path, expected.is_none())?;
        let (into, dest) = self.parent(to, expected.is_none())?;
        if let Some(expected) = expected {
            unchanged(ordinary(&from, name)?, expected)?;
        } else {
            drop(descend(&from, name)?);
        }
        move_new(&from, name.as_ref(), &into, dest.as_ref())?;
        sync_parent(&into)?;
        sync_parent(&from)
    }
}

fn executable(_permissions: &Permissions) -> bool {
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt;
        _permissions.mode() & 0o100 != 0
    }
    #[cfg(not(unix))]
    false
}

impl Removal {
    fn new(path: String, meta: Metadata, data: Option<Vec<u8>>) -> Self {
        Self {
            path,
            place: (meta.dev(), meta.ino()),
            permissions: meta.permissions(),
            data,
        }
    }

    fn check(&self, meta: &Metadata) -> io::Result<()> {
        if self.place != (meta.dev(), meta.ino()) || self.permissions != meta.permissions() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        Ok(())
    }
}

impl FolderRemoval<'_> {
    fn visit(
        &mut self,
        reader: &mut ProjectReader,
        dir: Dir,
        path: String,
        room: &mut usize,
        bytes: &mut usize,
    ) -> io::Result<()> {
        let meta = dir.dir_metadata()?;
        if meta.permissions().readonly() {
            return Err(DENIED.into());
        }
        let mut children = entries(&dir, &path, false)?;
        reader.judge(&path, &mut children);
        *room = room
            .checked_sub(children.len())
            .ok_or(ErrorKind::FileTooLarge)?;
        for child in children {
            if child.blocked || child.private && !self.editor.allow_private {
                return Err(DENIED.into());
            }
            let next = format!("{path}/{}", child.name);
            if child.directory {
                self.visit(reader, descend(&dir, child.name)?, next, room, bytes)?;
            } else {
                let file = ordinary(&dir, &child.name)?;
                let meta = file.metadata()?;
                if meta.permissions().readonly() {
                    return Err(DENIED.into());
                }
                let data = contents(file, *bytes)?;
                *bytes -= data.len();
                self.entries.push(Removal::new(next, meta, Some(data)));
            }
        }
        self.entries.push(Removal::new(path, meta, None));
        Ok(())
    }

    /// The checkpoint must cover each of these files, including the execute bit.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8], bool)> {
        self.entries.iter().filter_map(|entry| {
            Some((
                entry.path.as_str(),
                entry.data.as_deref()?,
                executable(&entry.permissions),
            ))
        })
    }

    pub fn remove(self) -> io::Result<()> {
        let _guard = self.editor.project.guard()?;
        let root = &self.entries.last().expect("plan includes its root").path;
        if self.editor.plan_folder_removal(root)?.entries != self.entries {
            return Err(ErrorKind::AlreadyExists.into());
        }
        // An outside writer can still race the check. Never remove an unlisted
        // name, a changed file or a folder which is no longer empty.
        for entry in &self.entries {
            self.editor
                .remove_one(&entry.path, entry.data.as_deref(), Some(entry))?;
        }
        Ok(())
    }
}

pub(crate) fn sync_parent(_dir: &Dir) -> io::Result<()> {
    #[cfg(unix)]
    _dir.open(".")?.sync_all()?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn move_new(from: &Dir, name: &OsStr, into: &Dir, dest: &OsStr) -> io::Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    renameat_with(from, name, into, dest, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
pub(crate) fn move_new(from: &Dir, name: &OsStr, into: &Dir, dest: &OsStr) -> io::Result<()> {
    use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
    use cap_std::fs::{OpenOptions, OpenOptionsExt};
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    let mut options = OpenOptions::new();
    options
        .read(true)
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .follow(FollowSymlinks::No);
    let file = from.open_with(name, &options)?;
    reject_reparse(&file.metadata()?)?;
    let wide: Vec<_> = dest.encode_wide().collect();
    let bytes = wide.len() * size_of::<u16>();
    let len = size_of::<FILE_RENAME_INFORMATION>() + bytes;
    let mut storage = vec![0usize; len.div_ceil(size_of::<usize>())];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    let mut result = IO_STATUS_BLOCK::default();
    // The zeroed, pointer-aligned header leaves ReplaceIfExists false. Its
    // trailing UTF-16 array holds one checked leaf relative to `into`.
    let status = unsafe {
        (*info).RootDirectory = into.as_raw_handle();
        (*info).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(
            wide.as_ptr(),
            (&raw mut (*info).FileName).cast(),
            wide.len(),
        );
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut result,
            info.cast(),
            len as u32,
            FileRenameInformation,
        )
    };
    done(status)
}

#[cfg(windows)]
pub(crate) fn done(status: windows_sys::Win32::Foundation::NTSTATUS) -> io::Result<()> {
    use windows_sys::Win32::Foundation::RtlNtStatusToDosError;
    match status {
        0.. => Ok(()),
        status => Err(io::Error::from_raw_os_error(unsafe {
            RtlNtStatusToDosError(status) as i32
        })),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub(crate) fn move_new(_: &Dir, _: &OsStr, _: &Dir, _: &OsStr) -> io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.into(),
        _ => format!("{folder}/{name}"),
    }
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn pack_name(name: &str) -> bool {
    name.strip_prefix("pack-")
        .and_then(|s| s.rsplit_once('.'))
        .is_some_and(|(hash, ext)| hex(hash, 40) && matches!(ext, "idx" | "pack"))
}

// A local clone can share immutable Git objects, not ordinary files, refs
// or an index. Do not release even their raw bytes on the name alone.
fn verify_shared_object(parent: &str, name: &str, raw: &[u8]) -> io::Result<()> {
    let digest = |bytes: &[u8]| {
        let mut hash = gix_hash::hasher(gix_hash::Kind::Sha1);
        hash.update(bytes);
        hash.try_finalize().map_err(|_| DENIED)
    };
    if parent == "objects/pack" {
        let (body, checksum) = raw.split_last_chunk::<20>().ok_or(DENIED)?;
        let (id, ext) = name
            .strip_prefix("pack-")
            .and_then(|s| s.split_once('.'))
            .ok_or(DENIED)?;
        let pack = match ext {
            "pack"
                if body.len() >= 12
                    && matches!(&body[..8], b"PACK\0\0\0\x02" | b"PACK\0\0\0\x03") =>
            {
                checksum
            }
            "idx" if body.len() >= 8 + 256 * 4 + 20 && body.starts_with(b"\xfftOc\0\0\0\x02") => {
                body.last_chunk::<20>().ok_or(DENIED)?
            }
            _ => return Err(DENIED.into()),
        };
        if gix_hash::ObjectId::Sha1(*pack) != id || digest(body)?.as_slice() != checksum {
            return Err(DENIED.into());
        }
    } else {
        let fan = parent.strip_prefix("objects/").ok_or(DENIED)?;
        let mut decoder = flate2::bufread::ZlibDecoder::new(raw);
        let mut data = Vec::new();
        decoder
            .by_ref()
            .take((2 << 20) + 1)
            .read_to_end(&mut data)
            .map_err(|_| DENIED)?;
        if data.len() > 2 << 20 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let end = data.iter().position(|&b| b == 0).ok_or(DENIED)?;
        let (kind, size) = std::str::from_utf8(&data[..end])
            .ok()
            .and_then(|s| s.split_once(' '))
            .ok_or(DENIED)?;
        if decoder.total_in() != raw.len() as u64
            || !matches!(kind, "commit" | "tree" | "blob" | "tag")
            || size != (data.len() - end - 1).to_string()
            || digest(&data)? != format!("{fan}{name}")
        {
            return Err(DENIED.into());
        }
    }
    Ok(())
}

/// Check a relative name, including names found only in Git metadata.
/// Git administration directories are never ordinary project paths.
pub fn check_project_path(path: &str) -> io::Result<()> {
    if path.len() > 1024 || path.split('/').count() > 32 || !path.split('/').all(project_name) {
        return Err(DENIED.into());
    }
    Ok(())
}

fn project_name(name: &str) -> bool {
    private::folded(name) != ".git" && plain(name)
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
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200b}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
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

/// Doesn't say yet which are private: see [`ProjectReader::judge`].
fn entries(dir: &Dir, parent: &str, details: bool) -> io::Result<Vec<Entry>> {
    let mut result = Vec::new();
    let depth = parent.split('/').count();
    let mut name_bytes = 0;
    for (i, entry) in dir.entries()?.enumerate() {
        if i >= MAX_ENTRIES {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let entry = entry?;
        let (name, valid) = match entry.file_name().into_string() {
            Ok(name) => (name, true),
            Err(raw) => (raw.as_encoded_bytes().escape_ascii().to_string(), false),
        };
        name_bytes += name.len();
        if name_bytes > 2 << 20 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let kind = entry.file_type()?;
        let mut blocked = !valid
            || !project_name(&name)
            || (!kind.is_dir() && !kind.is_file())
            || depth >= 32
            || parent.len() + 1 + name.len() > 1024;
        let mut link = kind.is_symlink();
        let mut size = None;
        if details && !blocked {
            match entry.full_metadata() {
                Ok(meta) => {
                    #[cfg(windows)]
                    if reject_reparse(&meta).is_err() {
                        link = true;
                    }
                    link |= meta.is_symlink() || (meta.is_file() && meta.nlink() != 1);
                    blocked |= link;
                    size = (meta.is_file() && !link).then(|| meta.len());
                }
                Err(_) => blocked = true,
            }
        }
        result.push(Entry {
            directory: kind.is_dir(),
            private: false,
            blocked,
            link,
            size,
            name,
        });
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn contents(file: File, limit: usize) -> io::Result<Vec<u8>> {
    let len = file.metadata()?.len();
    if len > limit as u64 {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

fn unchanged(file: File, expected: &[u8]) -> io::Result<()> {
    let mut current = Vec::new();
    file.take(expected.len() as u64 + 1)
        .read_to_end(&mut current)?;
    if current != expected {
        return Err(ErrorKind::AlreadyExists.into());
    }
    Ok(())
}

fn ordinary(dir: &Dir, name: &str) -> io::Result<File> {
    let (file, meta) = plain_file(dir, name.as_ref())?;
    if meta.nlink() != 1 {
        return Err(DENIED.into());
    }
    Ok(file)
}

/// Can have several names, which [`ordinary`] refuses.
pub(crate) fn plain_file(dir: &Dir, name: &OsStr) -> io::Result<(File, Metadata)> {
    #[cfg(not(windows))]
    if !dir.symlink_metadata(name)?.is_file() {
        return Err(DENIED.into());
    }
    #[cfg(target_os = "linux")]
    let file = File::from_std(open_beneath(dir, name, rustix::fs::OFlags::NONBLOCK)?);
    #[cfg(not(target_os = "linux"))]
    let file = {
        use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
        let mut options = cap_std::fs::OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        dir.open_with(name, &options)?
    };
    let meta = file.metadata()?;
    #[cfg(windows)]
    reject_reparse(&meta)?;
    if !meta.is_file() || meta.nlink() == 0 {
        return Err(DENIED.into());
    }
    Ok((file, meta))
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
pub(crate) fn descend(dir: &Dir, path: impl AsRef<Path>) -> io::Result<Dir> {
    Ok(Dir::from_std_file(open_beneath(
        dir,
        path.as_ref(),
        rustix::fs::OFlags::DIRECTORY,
    )?))
}

#[cfg(target_os = "linux")]
fn open_beneath(
    dir: &Dir,
    path: impl rustix::path::Arg,
    flags: rustix::fs::OFlags,
) -> io::Result<std::fs::File> {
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
pub(crate) fn descend(dir: &Dir, path: impl AsRef<Path>) -> io::Result<Dir> {
    use cap_fs_ext::DirExt;
    let mut current = dir.try_clone()?;
    for name in path.as_ref() {
        #[cfg(windows)]
        reject_reparse(&current.symlink_metadata(name)?)?;
        current = current.open_dir_nofollow(name)?;
        if current.dir_metadata()?.dev() != dir.dir_metadata()?.dev() {
            return Err(DENIED.into());
        }
    }
    Ok(current)
}
