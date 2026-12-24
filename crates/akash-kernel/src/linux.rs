use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    net::TcpListener,
    path::{Component, Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    Kernel, KernelError, KernelInfo, Project, ProjectRecovery, Result, Volume, check_volume_name,
    persons_git::PersonsGit, programs, project::ProjectDir, system_random, window,
};

const DEFAULT_KEYS: &str = "data/keys";

/// AkashOS on a Linux userland. Also runs on a developer's machine, where the
/// same `std` calls apply.
pub struct LinuxKernel {
    data: PathBuf,
    keys: PathBuf,
    scratch: Option<PathBuf>,
    persons_git: Option<PersonsGit>,
    projects: Vec<Arc<dyn Project>>,
    recoveries: Vec<(String, ProjectRecovery)>,
    /// Where `gh` could lie.
    github: Vec<PathBuf>,
    surface: Option<PathBuf>,
    address: String,
    fixed_now: Option<i64>,
    started: Instant,
    #[cfg(target_os = "linux")]
    machine: crate::machine::Monitor,
}

impl LinuxKernel {
    pub fn new(
        data: impl Into<PathBuf>,
        keys: impl Into<PathBuf>,
        address: impl Into<String>,
    ) -> Result<Self> {
        let (data, keys) = (data.into(), keys.into());
        create_private_dir(&data)?;
        create_private_dir(&keys)?;
        Ok(Self {
            data,
            keys,
            scratch: None,
            persons_git: None,
            projects: Vec::new(),
            recoveries: Vec::new(),
            github: Vec::new(),
            surface: None,
            address: address.into(),
            fixed_now: None,
            started: Instant::now(),
            #[cfg(target_os = "linux")]
            machine: crate::machine::Monitor::default(),
        })
    }

    /// Reads `AKASH_DATA`, `AKASH_KEYS`, `AKASH_SCRATCH`, `AKASH_PROJECT(S)`,
    /// `AKASH_ADDR` and, for repeatable tests, `AKASH_NOW_MS`. Empty variables
    /// count as unset. `AKASH_GIT_IGNORE` is the person's own list of what Git leaves
    /// out, and there is none if it is empty. If it isn't set, their Git settings say
    /// where the list is, but not inside a container. `AKASH_GH` is the only `gh` that
    /// counts, and there is none if it is empty. If it isn't set, it is the person's own.
    pub fn from_env() -> Result<Self> {
        Self::from_settings(|name| std::env::var_os(name))
    }

    /// The launcher needs only the key directory. It must not open the store or projects.
    pub fn window_ticket() -> Result<String> {
        let keys = std::env::var_os("AKASH_KEYS")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_KEYS.into());
        window::read(Path::new(&keys))
    }

    fn from_settings(read: impl Fn(&str) -> Option<OsString>) -> Result<Self> {
        let set = |name| read(name).filter(|value| !value.is_empty());
        let path = |name, default: &str| set(name).unwrap_or_else(|| default.into());
        let text = |name: &'static str| {
            set(name)
                .map(|value| {
                    value.into_string().map_err(|raw| KernelError::Setting {
                        name,
                        value: raw.to_string_lossy().into_owned(),
                    })
                })
                .transpose()
        };

        let address = text("AKASH_ADDR")?.unwrap_or_else(|| "127.0.0.1:7777".into());
        let fixed_now = text("AKASH_NOW_MS")?
            .map(|value| {
                value.trim().parse().map_err(|_| KernelError::Setting {
                    name: "AKASH_NOW_MS",
                    value,
                })
            })
            .transpose()?;
        let mut kernel = Self::new(
            path("AKASH_DATA", "data/volumes"),
            path("AKASH_KEYS", DEFAULT_KEYS),
            address,
        )?;
        kernel.scratch = set("AKASH_SCRATCH").map(PathBuf::from);
        kernel.fixed_now = fixed_now;
        kernel.persons_git = PersonsGit::find(&read);
        kernel.github = programs::places("gh", read("AKASH_GH"), &read);
        if let Some(path) = set("AKASH_PROJECT") {
            kernel = kernel.with_project(path)?;
        }
        if let Some(grants) = set("AKASH_PROJECTS") {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Grant {
                path: PathBuf,
                bridge: Option<PathBuf>,
                id: Option<String>,
                inside: Option<String>,
                git_dir: Option<PathBuf>,
            }
            let grants = grants.to_str().ok_or(KernelError::UnsafeProject)?;
            for grant in serde_json::from_str::<Vec<Grant>>(grants)
                .map_err(|_| KernelError::UnsafeProject)?
            {
                let real = grant.id.map(|id| (id, grant.inside));
                kernel = kernel.grant(&grant.path, grant.bridge, real, grant.git_dir)?;
            }
        }
        Ok(kernel)
    }

    /// The home of the person whose Git settings count in every project granted after this.
    pub fn with_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.persons_git = Some(PersonsGit::at(home.into()));
        self
    }

    /// The `gh` that counts.
    pub fn with_github_program(mut self, path: impl Into<PathBuf>) -> Self {
        self.github = vec![path.into()];
        self
    }

    pub fn with_project(self, path: impl AsRef<Path>) -> Result<Self> {
        self.grant(path.as_ref(), None, None, None)
    }

    fn grant(
        mut self,
        path: &Path,
        bridge: Option<PathBuf>,
        real: Option<(String, Option<String>)>,
        git_dir: Option<PathBuf>,
    ) -> Result<Self> {
        if self.projects.len() >= 16 {
            return Err(KernelError::UnsafeProject);
        }
        for existing in &self.projects {
            existing.require_separate(path)?;
            if let Some(bridge) = &bridge {
                existing.require_separate(bridge)?;
            }
            if let Some(git) = &git_dir {
                existing.require_separate(git)?;
            }
        }
        let mut project = ProjectDir::open(path, bridge, real, git_dir)?;
        project.persons_git.clone_from(&self.persons_git);
        if self
            .projects
            .iter()
            .any(|p| p.identity() == project.identity())
        {
            return Err(KernelError::UnsafeProject);
        }
        for private in [&self.data, &self.keys].into_iter().chain(&self.scratch) {
            project.require_separate(private)?;
        }
        let project = Arc::new(project);
        let recovery = ProjectRecovery::new(project.clone())?;
        self.recoveries.push((project.identity().into(), recovery));
        self.projects.push(project);
        Ok(self)
    }

    /// Where someone is working on the surface.
    pub fn with_surface(mut self, folder: impl Into<PathBuf>) -> Self {
        self.surface = Some(folder.into());
        self
    }

    pub fn at_fixed_time(mut self, now_ms: i64) -> Self {
        self.fixed_now = Some(now_ms);
        self
    }
}

pub(crate) fn wall_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Kernel for LinuxKernel {
    fn info(&self) -> KernelInfo {
        let read = |path: &str| {
            fs::read_to_string(path)
                .map(|s| s.trim().to_owned())
                .unwrap_or_default()
        };
        KernelInfo {
            name: match read("/proc/sys/kernel/ostype") {
                name if name.is_empty() => std::env::consts::OS.into(),
                name => name,
            },
            release: read("/proc/sys/kernel/osrelease"),
            vessel: std::env::var("AKASH_VESSEL").unwrap_or_else(|_| "host".into()),
        }
    }

    fn now_ms(&self) -> i64 {
        self.fixed_now.unwrap_or_else(wall_time_ms)
    }

    fn uptime_us(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    #[cfg(target_os = "linux")]
    fn subscribe_machine(&self) -> Result<crate::MachineSubscription> {
        self.machine
            .subscribe(&self.data, &self.info().vessel, self.fixed_now)
    }

    #[cfg(target_os = "linux")]
    fn workloads(&self) -> crate::Workloads {
        self.machine.workloads()
    }

    fn fill_random(&self, out: &mut [u8]) -> Result<()> {
        system_random(out)
    }

    fn volume(&self, name: &str) -> Result<Box<dyn Volume>> {
        check_volume_name(name)?;
        let file = private_file()
            .read(true)
            .create(true)
            .truncate(false)
            .open(self.data.join(format!("{name}.akv")))?;
        claim(name, || file.try_lock())?;
        sync_dir(&self.data);
        Ok(Box::new(FileVolume(file)))
    }

    fn sealing_key(&self) -> Result<[u8; 32]> {
        let path = self.keys.join("seal.key");
        if let Some(key) = read_key(&path)? {
            return Ok(key);
        }
        let (mut key, mut nonce) = ([0; 32], [0; 8]);
        self.fill_random(&mut key)?;
        self.fill_random(&mut nonce)?;
        let nonce = u64::from_le_bytes(nonce);
        let draft = self.keys.join(format!("seal.{nonce:016x}.tmp"));
        write_private(&draft, &key)?;
        let placed = place_new(&draft, &path);
        let _ = fs::remove_file(&draft);
        placed?;
        sync_dir(&self.keys);
        read_key(&path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound).into())
    }

    fn set_window_ticket(&self, ticket: Option<&str>) -> Result<()> {
        window::publish(&self.keys, ticket)
    }

    fn private_scratch(&self) -> Result<PathBuf> {
        let root = self
            .scratch
            .as_ref()
            .ok_or(KernelError::ScratchUnavailable)?;
        verify_scratch(root)
    }

    fn projects(&self) -> &[Arc<dyn Project>] {
        &self.projects
    }

    fn recovery(&self, project: &str) -> Option<ProjectRecovery> {
        let found = self.recoveries.iter().find(|(id, _)| id == project);
        found.map(|(_, recovery)| recovery.clone())
    }

    fn github_program(&self) -> Option<PathBuf> {
        programs::first(&self.github, &self.projects)
    }

    fn surface_file(&self, name: &str) -> Option<Vec<u8>> {
        let (folder, name) = (self.surface.as_ref()?, Path::new(name));
        let stays_inside = name
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        stays_inside.then(|| fs::read(folder.join(name)).ok())?
    }

    fn surface_listener(&self) -> Result<TcpListener> {
        TcpListener::bind(&self.address)
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|source| KernelError::Listen {
                address: self.address.clone(),
                source,
            })
    }
}

#[cfg(target_os = "linux")]
fn verify_scratch(root: &Path) -> Result<PathBuf> {
    use nix::sys::statfs::{TMPFS_MAGIC, statfs};
    use std::os::unix::fs::MetadataExt;

    let metadata = root.symlink_metadata()?;
    if !root.is_absolute()
        || !metadata.is_dir()
        || metadata.uid() != nix::unistd::geteuid().as_raw()
        || metadata.mode() & 0o777 != 0o700
        || statfs(root).map_err(io::Error::from)?.filesystem_type() != TMPFS_MAGIC
    {
        return Err(KernelError::UnsafeScratch);
    }
    Ok(root.canonicalize()?)
}

#[cfg(not(target_os = "linux"))]
fn verify_scratch(_: &Path) -> Result<PathBuf> {
    Err(KernelError::UnsafeScratch)
}

/// A fresh child home. Dropping it also cleans up a cancelled operation.
pub struct PrivateScratch(tempfile::TempDir);

impl PrivateScratch {
    pub fn new(kernel: &dyn Kernel) -> Result<Self> {
        let root = kernel.private_scratch()?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("akash-").rand_bytes(24);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(root)?;
        verify_scratch(dir.path())?;
        Ok(Self(dir))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    fn file(&self, name: &str) -> Result<PathBuf> {
        if Path::new(name).file_name() != Some(name.as_ref()) {
            return Err(KernelError::UnsafeScratch);
        }
        Ok(self.path().join(name))
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        Ok(write_private(&self.file(name)?, bytes)?)
    }

    /// Only small, regular files created in this home, never links.
    pub fn read(&self, name: &str) -> Result<Option<String>> {
        const LIMIT: u64 = 256 * 1024;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
        }
        let file = match options.open(self.file(name)?) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let meta = file.metadata()?;
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
            return Err(KernelError::UnsafeScratch);
        }
        if !meta.is_file() || meta.len() > LIMIT {
            return Err(KernelError::UnsafeScratch);
        }
        let mut content = String::new();
        file.take(LIMIT + 1).read_to_string(&mut content)?;
        if content.len() as u64 > LIMIT {
            return Err(KernelError::UnsafeScratch);
        }
        Ok(Some(content))
    }

    pub fn close(self) -> Result<()> {
        Ok(self.0.close()?)
    }
}

/// Two writers would destroy each other's data, so a volume has one holder, and none
/// where files cannot be locked, as on some network folders. The short wait is for a
/// holder that was just killed: the system may release its claim a moment after the
/// process is gone.
fn claim(name: &str, try_lock: impl Fn() -> std::result::Result<(), TryLockError>) -> Result<()> {
    let give_up = Instant::now() + Duration::from_secs(1);
    loop {
        match try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < give_up => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err(KernelError::VolumeBusy(name.into())),
            Err(TryLockError::Error(source)) => {
                return Err(KernelError::VolumeLock {
                    name: name.into(),
                    source,
                });
            }
        }
    }
}

/// Makes a newly created name in `dir` survive a power cut. Best effort, because some
/// filesystems refuse to sync a directory and Windows has no such call.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
    #[cfg(not(unix))]
    let _ = dir;
}

/// A key of the wrong length is an error rather than a reason to make a new one:
/// replacing it would silently orphan everything already sealed.
fn read_key(path: &Path) -> Result<Option<[u8; 32]>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    bytes.try_into().map(Some).map_err(|_| {
        KernelError::Storage(io::Error::new(
            io::ErrorKind::InvalidData,
            "sealing key is damaged",
        ))
    })
}

/// Gives a finished draft its final name in one step, so a crash can never leave half
/// a key. A key someone else placed first is kept.
fn place_new(draft: &Path, path: &Path) -> io::Result<()> {
    if fs::hard_link(draft, path).is_ok() || path.exists() {
        return Ok(());
    }
    // No hard links on this filesystem. A rename is still all or nothing.
    fs::rename(draft, path)
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = private_file().create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// For writing. A file it creates is closed to other users.
fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[derive(Debug)]
struct FileVolume(File);

impl Drop for FileVolume {
    fn drop(&mut self) {
        // Closing releases the claim too, but Windows may take its time about it.
        let _ = self.0.unlock();
    }
}

impl Volume for FileVolume {
    fn len(&self) -> Result<u64> {
        Ok(self.0.metadata()?.len())
    }

    fn set_len(&self, len: u64) -> Result<()> {
        Ok(self.0.set_len(len)?)
    }

    #[cfg(unix)]
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        Ok(std::os::unix::fs::FileExt::read_exact_at(
            &self.0, out, offset,
        )?)
    }

    #[cfg(unix)]
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        Ok(std::os::unix::fs::FileExt::write_all_at(
            &self.0, data, offset,
        )?)
    }

    #[cfg(windows)]
    fn read_at(&self, mut offset: u64, mut out: &mut [u8]) -> Result<()> {
        while !out.is_empty() {
            match std::os::windows::fs::FileExt::seek_read(&self.0, out, offset)? {
                0 => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                n => {
                    out = &mut out[n..];
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    fn write_at(&self, mut offset: u64, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            match std::os::windows::fs::FileExt::seek_write(&self.0, data, offset)? {
                0 => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                n => {
                    data = &data[n..];
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }

    fn sync(&self) -> Result<()> {
        Ok(self.0.sync_data()?)
    }

    fn room(&self) -> Result<crate::Room> {
        Ok(crate::room::around(&self.0)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn scratch_requires_private_tmpfs_and_does_not_follow_links_or_reuse_homes() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/dev/shm")
            .unwrap();
        let root = dir.path();
        let mut kernel = LinuxKernel::new(root, root, "127.0.0.1:0").unwrap();
        assert!(matches!(
            kernel.private_scratch(),
            Err(KernelError::ScratchUnavailable)
        ));
        kernel.scratch = Some(root.to_owned());
        fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(PrivateScratch::new(&kernel).is_err());
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();

        let a = PrivateScratch::new(&kernel).unwrap();
        let b = PrivateScratch::new(&kernel).unwrap();
        assert_ne!(a.path(), b.path());
        a.write("state", b"private").unwrap();
        assert!(b.read("state").unwrap().is_none());
        assert_eq!(a.read("state").unwrap().as_deref(), Some("private"));
        assert!(a.write("../outside", b"invalid").is_err());
        symlink(a.path().join("state"), b.path().join("link")).unwrap();
        assert!(b.read("link").is_err());
        let path = a.path().to_owned();
        drop(a);
        assert!(!path.exists());
        b.close().unwrap();
    }

    #[test]
    fn a_project_grant_does_not_decide_where_the_service_listens() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::create_dir(root.join("work")).unwrap();
        let kernel = LinuxKernel::from_settings(|name| match name {
            "AKASH_ADDR" => Some("0.0.0.0:7777".into()),
            "AKASH_PROJECT" => Some(root.join("work").into()),
            "AKASH_DATA" | "AKASH_KEYS" => Some(root.join(name).into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(kernel.projects()[0].name(), "work");
    }

    #[test]
    fn only_explicit_non_overlapping_startup_grants_are_accepted() {
        use serde_json::json;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(a.join("child")).unwrap();
        fs::create_dir(&b).unwrap();
        let start = |grants: serde_json::Value| {
            LinuxKernel::from_settings(|name| match name {
                "AKASH_DATA" | "AKASH_KEYS" => Some(root.join(name).into()),
                "AKASH_PROJECTS" => Some(grants.to_string().into()),
                _ => None,
            })
        };
        let kernel = start(json!([{"path": a}, {"path": b}])).unwrap();
        assert_eq!(kernel.projects()[0].name(), "a");
        assert_eq!(kernel.projects()[1].name(), "b");
        let (one, other) = ("a".repeat(64), "b".repeat(64));
        let told = start(json!([{"path": a, "id": one}, {"path": b, "id": other}])).unwrap();
        assert_eq!(told.projects()[0].identity(), one);
        // Where the folder lies here says nothing about where it really is.
        assert_eq!(told.projects()[0].inside(), None);
        for (inside, said) in [("clients", Some("clients")), ("clients/app", None)] {
            let told = start(json!([{"path": a, "id": one, "inside": inside}])).unwrap();
            assert_eq!(told.projects()[0].inside(), said);
        }
        assert_eq!(
            kernel.projects()[0].inside(),
            root.canonicalize().unwrap().file_name().unwrap().to_str()
        );
        // Without the launcher's word it is the folder itself, the same after a restart.
        assert_eq!(
            kernel.projects()[0].identity(),
            start(json!([{"path": a}])).unwrap().projects()[0].identity()
        );
        assert_ne!(
            kernel.projects()[0].identity(),
            kernel.projects()[1].identity()
        );
        for grants in [
            json!([{"path":a,"id":one},{"path":b,"id":one}]),
            json!([{"path":a,"id":"river"}]),
            json!([{"path":a},{"path":a.join("child")}]),
            json!([{"path":a.join("child")},{"path":a}]),
            json!([{"path":a,"command":"test"}]),
            json!([{"path":b,"bridge":b}]),
            json!([{"path":root.join("AKASH_KEYS")}]),
        ] {
            assert!(start(grants).is_err());
        }
    }

    #[test]
    fn only_the_launcher_can_grant_separate_read_only_git_metadata() {
        use serde_json::json;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let work = root.join("copy");
        let git = root.join("common");
        let admin = git.join("worktrees").join("fix");
        fs::create_dir_all(&admin).unwrap();
        fs::create_dir_all(work.join("child")).unwrap();
        fs::create_dir_all(git.join("refs").join("heads")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs").join("heads").join("fix"), "tip").unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/fix\n").unwrap();
        fs::write(admin.join("index"), "index of fix").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let pointer = work.join(".git");
        fs::write(&pointer, "gitdir: C:/not-mounted/main/.git/worktrees/fix\n").unwrap();
        let start = |grants: serde_json::Value| {
            LinuxKernel::from_settings(|name| match name {
                "AKASH_DATA" | "AKASH_KEYS" => Some(root.join(name).into()),
                "AKASH_PROJECTS" => Some(grants.to_string().into()),
                _ => None,
            })
        };
        let linked = start(json!([{"path":work, "git_dir":git}])).unwrap();
        let project = &linked.projects()[0];
        assert_eq!(
            project.git_file("HEAD", 128).unwrap(),
            b"ref: refs/heads/fix\n"
        );
        assert_eq!(project.git_file("index", 128).unwrap(), b"index of fix");
        assert_eq!(project.git_file("refs/heads/fix", 128).unwrap(), b"tip");
        assert!(project.git_file("config", 128).is_err());
        fs::write(git.join("config"), "[remote \"origin\"]\nurl = far:shop\n").unwrap();
        assert_eq!(project.git_remotes().unwrap()[0].path, "shop");
        // Without the launcher's word nobody knows where the repository is.
        let alone = start(json!([{"path":work}])).unwrap();
        let unseen = alone.projects()[0].git_remotes().unwrap_err();
        assert_eq!(unseen.kind(), io::ErrorKind::Unsupported);
        assert!(project.git_file("worktrees/fix/HEAD", 128).is_err());
        assert!(project.read_private(".git", 128).is_err());
        assert!(
            project
                .editor(true)
                .create("../common/other", b"", false)
                .is_err()
        );
        fs::write(&pointer, "gitdir: other/worktrees/..\n").unwrap();
        assert!(start(json!([{"path":work, "git_dir":git}])).is_err());
        fs::write(&pointer, "gitdir: ../.git/modules/copy\n").unwrap();
        let module = start(json!([{"path":work, "git_dir":git}])).unwrap();
        assert_eq!(
            module.projects()[0].git_file("HEAD", 128).unwrap(),
            b"ref: refs/heads/main\n"
        );
        // Changing a pointer in the checkout cannot retarget a grant.
        assert_eq!(
            project.git_file("HEAD", 128).unwrap(),
            b"ref: refs/heads/fix\n"
        );
        for grants in [
            json!([{"path":work, "git_dir":work.join("child")}]),
            json!([{"path":work, "git_dir":root.join("AKASH_KEYS")}]),
            json!([{"path":work, "git_dir":root.join("AKASH_DATA")}]),
            json!([{"path":work, "git_dir":git},{"path":git}]),
            json!([{"path":git},{"path":work, "git_dir":git}]),
            json!([{"path":work, "git_dir":"."}]),
        ] {
            assert!(start(grants).is_err());
        }
    }

    #[test]
    fn the_persons_gh_is_found_but_never_one_in_a_project() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let program = |inside: &str| {
            let file = root.join(inside).join("gh");
            let file = file.with_extension(std::env::consts::EXE_EXTENSION);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            }
            file
        };
        let planted = program("shop/tools");
        let start = |only: Option<&Path>| {
            let path = ["shop/tools", "empty", "bin"].map(|at| root.join(at));
            let path = std::env::join_paths(path.into_iter().chain(["bin".into()])).unwrap();
            LinuxKernel::from_settings(|name| match name {
                "AKASH_DATA" | "AKASH_KEYS" => Some(root.join(name).into()),
                "AKASH_PROJECT" => Some(root.join("shop").into()),
                "AKASH_GH" => only.map(Into::into),
                "PATH" => Some(path.clone()),
                _ => None,
            })
            .unwrap()
        };
        let kernel = start(None);
        if cfg!(windows) {
            assert_eq!(kernel.github_program(), None);
        }
        // Installed while AkashOS runs.
        let installed = program("bin");
        assert_eq!(kernel.github_program(), Some(installed.clone()));

        let other = program("other");
        assert_eq!(start(Some(&other)).github_program(), Some(other));
        for none in [&planted, Path::new(""), Path::new("bin/gh"), root] {
            assert_eq!(start(Some(none)).github_program(), None);
        }
        // Whoever puts a kernel together in a test doesn't meet the person's own.
        let [data, keys] = ["data", "keys"].map(|at| root.join(at));
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        assert_eq!(kernel.github_program(), None);
        assert!(
            kernel
                .with_github_program(&installed)
                .github_program()
                .is_some()
        );
    }

    #[test]
    fn a_volume_that_cannot_be_locked_is_refused() {
        let without_locks = || Err(TryLockError::Error(io::ErrorKind::Unsupported.into()));
        assert!(matches!(
            claim("store", without_locks),
            Err(KernelError::VolumeLock { name, .. }) if name == "store"
        ));
    }

    #[test]
    fn settings_are_strict_about_the_clock_and_relaxed_about_empty_values() {
        let folder = std::env::temp_dir().join(format!("akash-settings-{}", std::process::id()));
        let start = |now: &'static str| {
            LinuxKernel::from_settings(|name| match name {
                "AKASH_NOW_MS" => Some(now.into()),
                "AKASH_ADDR" => Some("".into()),
                "AKASH_PROJECT" | "AKASH_PROJECTS" => None,
                _ => Some(folder.join(name).into()),
            })
        };

        let kernel = start("1700000000000").unwrap();
        assert_eq!(kernel.now_ms(), 1_700_000_000_000);
        assert_eq!(kernel.address, "127.0.0.1:7777");
        assert!(start("").unwrap().fixed_now.is_none());
        assert!(matches!(
            start("tomorrow"),
            Err(KernelError::Setting {
                name: "AKASH_NOW_MS",
                ..
            })
        ));
        fs::remove_dir_all(folder).unwrap();
    }
}
