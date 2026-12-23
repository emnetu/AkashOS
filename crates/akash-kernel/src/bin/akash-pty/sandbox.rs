//! Check the container before accepting a lease. The worker never sets up a
//! sandbox itself and must not start as a normal program on the host.

#[cfg(target_os = "linux")]
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

#[cfg(target_os = "linux")]
use akash_kernel::WorkspaceIds;

pub const HOME: &str = "/home/workspace";
pub const PROJECT: &str = "/work";

#[cfg(target_os = "linux")]
pub fn check(session: bool) -> io::Result<WorkspaceIds> {
    use nix::{
        sys::prctl,
        unistd::{AccessFlags, Uid, User, access, getppid},
    };

    let isolated = if session {
        getppid().as_raw() == 1
    } else {
        std::process::id() == 1
    };
    if !isolated
        || !prctl::get_no_new_privs()?
        || !unprivileged(&fs::read_to_string("/proc/self/status")?)
    {
        return Err(io::Error::other(
            "The workspace needs its own unprivileged container.",
        ));
    }
    let ids = WorkspaceIds::from_env()?;
    ids.check(ids.worker, Path::new(PROJECT))?;
    if !User::from_uid(Uid::effective())?.is_some_and(|user| {
        user.name == "workspace" && user.gid.as_raw() == ids.group && user.dir == Path::new(HOME)
    }) {
        return Err(io::Error::other(
            "Build the workspace image with the configured user and group.",
        ));
    }
    prctl::set_dumpable(false)?;
    // Confirm support before listening. Each session also needs to set
    // this itself: the subreaper flag is not inherited across fork.
    prctl::set_child_subreaper(true)?;
    fs::read_to_string("/proc/thread-self/children")?;
    for file in ["/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/pids.max"] {
        if !fs::read_to_string(file)?
            .trim()
            .parse::<u64>()
            .is_ok_and(|n| n > 0)
        {
            return Err(io::Error::other(
                "Set memory and process limits for the workspace.",
            ));
        }
    }
    // The launcher owns the Docker network and its membership. Inside it
    // we expect one virtual link alongside loopback, not a host interface.
    let mut links = Vec::new();
    for link in fs::read_dir("/sys/class/net")? {
        let link = link?;
        if link.file_name() != "lo" {
            links.push(link.path().canonicalize()?);
        }
    }
    if !matches!(links.as_slice(), [link] if link.starts_with("/sys/devices/virtual/net")) {
        return Err(io::Error::other(
            "Give this workspace its own Docker bridge network.",
        ));
    }
    if !mounts_allowed(&fs::read_to_string("/proc/self/mountinfo")?) {
        return Err(io::Error::other(
            "Check the workspace mounts and read-only root.",
        ));
    }
    prepare_home(
        Path::new(HOME),
        Path::new(PROJECT),
        Path::new("/bridge"),
        ids,
    )?;
    for dir in [PROJECT, HOME, "/bridge", "/tmp"] {
        access(
            dir,
            AccessFlags::R_OK | AccessFlags::W_OK | AccessFlags::X_OK,
        )?;
    }
    Ok(ids)
}

#[cfg(target_os = "linux")]
fn prepare_home(path: &Path, project: &Path, bridge: &Path, ids: WorkspaceIds) -> io::Result<()> {
    use rustix::{fs::lremovexattr, io::Errno};

    let home = fs::symlink_metadata(path)?;
    let project = fs::symlink_metadata(project)?;
    let bridge = fs::symlink_metadata(bridge)?;
    let identity = |dir: &fs::Metadata| (dir.dev(), dir.ino());
    if !project.is_dir()
        || !home.is_dir()
        || home.uid() != ids.worker
        || home.gid() != ids.group
        || !bridge.is_dir()
        || bridge.uid() != ids.worker
        || bridge.gid() != ids.group
        || bridge.mode() & 0o777 != 0o750
        || identity(&home) == identity(&project)
        || identity(&home) == identity(&bridge)
        || identity(&bridge) == identity(&project)
    {
        return Err(io::Error::other(
            "The project, home and bridge must be separate directories.",
        ));
    }
    if home.mode() & 0o7777 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    for name in ["system.posix_acl_access", "system.posix_acl_default"] {
        match lremovexattr(path, name) {
            Ok(()) | Err(Errno::NODATA | Errno::OPNOTSUPP) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn unprivileged(status: &str) -> bool {
    ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"]
        .iter()
        .all(|field| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(field))
                .is_some_and(|value| u64::from_str_radix(value.trim(), 16) == Ok(0))
        })
}

fn mounts_allowed(info: &str) -> bool {
    const REQUIRED: &[(&str, Option<&str>, &[&str])] = &[
        ("/", None, &["ro"]),
        (PROJECT, None, &["rw"]),
        (HOME, None, &["rw"]),
        ("/bridge", None, &["rw"]),
        ("/tmp", Some("tmpfs"), &["rw", "nosuid", "nodev"]),
        ("/proc", Some("proc"), &[]),
        ("/sys", Some("sysfs"), &["ro"]),
        ("/sys/fs/cgroup", Some("cgroup2"), &["ro"]),
        ("/dev/pts", Some("devpts"), &["rw"]),
    ];
    let mut seen = [false; REQUIRED.len()];
    for line in info.lines() {
        let Some((mount, source)) = line.split_once(" - ") else {
            return false;
        };
        let mut fields = mount.split_ascii_whitespace().skip(4);
        let (Some(path), Some(flags)) = (fields.next(), fields.next()) else {
            return false;
        };
        let Some(kind) = source.split_ascii_whitespace().next() else {
            return false;
        };
        if let Some(index) = REQUIRED.iter().position(|&(name, _, _)| name == path) {
            let (_, filesystem, options) = REQUIRED[index];
            if seen[index]
                || filesystem.is_some_and(|fs| fs != kind)
                || !options
                    .iter()
                    .all(|&opt| flags.split(',').any(|f| f == opt))
            {
                return false;
            }
            seen[index] = true;
        } else {
            match path {
                "/dev" | "/dev/shm" if kind == "tmpfs" => {}
                "/dev/mqueue" if kind == "mqueue" => {}
                "/etc/hosts" | "/etc/resolv.conf" | "/etc/hostname" => {}
                // Docker makes parts of proc read-only and masks others with tmpfs.
                p if p.starts_with("/proc/") && matches!(kind, "proc" | "tmpfs") => {}
                p if p.starts_with("/sys/") && kind == "tmpfs" => {}
                _ => return false,
            }
        }
    }
    seen.into_iter().all(|present| present)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_separate_workspace_home_is_made_private_again() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let bridge = tempfile::tempdir().unwrap();
        let owner = fs::metadata(home.path()).unwrap();
        let ids = WorkspaceIds {
            worker: owner.uid(),
            group: owner.gid(),
            service: owner.uid(),
        };
        fs::set_permissions(bridge.path(), fs::Permissions::from_mode(0o750)).unwrap();
        fs::set_permissions(project.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let prepare = |path| prepare_home(path, project.path(), bridge.path(), ids);
        assert!(prepare(project.path()).is_err());
        assert!(prepare(bridge.path()).is_err());
        let mode = |path| fs::metadata(path).unwrap().mode() & 0o7777;
        assert_eq!(mode(project.path()), 0o755);
        assert_eq!(mode(bridge.path()), 0o750);

        let saved = home.path().join("note");
        fs::write(&saved, "kept").unwrap();
        for bits in [0o755, 0, 0o700] {
            fs::set_permissions(home.path(), fs::Permissions::from_mode(bits)).unwrap();
            prepare(home.path()).unwrap();
            assert_eq!(mode(home.path()), 0o700);
            assert_eq!(fs::read_to_string(&saved).unwrap(), "kept");
        }
    }

    #[test]
    fn refuse_incomplete_writable_or_extra_mounts() {
        let mounts = "1 0 1:2 / / ro,relatime - overlay overlay ro
2 1 1:3 / /work rw - ext4 x rw
3 1 1:4 / /home/workspace rw - ext4 x rw
4 1 1:5 / /bridge rw - ext4 x rw
5 1 1:6 / /tmp rw,nosuid,nodev - tmpfs x rw
6 1 1:7 / /proc rw - proc x rw
7 1 1:8 / /sys ro - sysfs sysfs ro
8 1 1:9 / /sys/fs/cgroup ro - cgroup2 cgroup ro
9 1 1:10 /null /proc/keys rw - tmpfs tmpfs rw
10 1 1:11 / /dev/pts rw,nosuid,noexec - devpts devpts rw\n";
        assert!(mounts_allowed(mounts));
        for path in ["/proc", "/sys", "/sys/fs/cgroup", "/dev/pts"] {
            let line = mounts
                .lines()
                .find(|line| line.split_whitespace().nth(4) == Some(path))
                .unwrap();
            assert!(!mounts_allowed(&mounts.replace(&format!("{line}\n"), "")));
        }
        assert!(!mounts_allowed(&mounts.replace("cgroup ro", "cgroup rw")));
        assert!(!mounts_allowed(&mounts.replace("cgroup2", "tmpfs")));
        assert!(!mounts_allowed(&mounts.replace("devpts", "tmpfs")));
        assert!(!mounts_allowed(
            &mounts.replace("ro,relatime", "rw,relatime")
        ));
        assert!(!mounts_allowed(&mounts.replace("/work rw", "/work ro")));
        assert!(!mounts_allowed(&mounts.replace("/home/workspace", "/proc")));
        assert!(!mounts_allowed(&mounts.replace("tmpfs x rw", "ext4 x rw")));
        assert!(!mounts_allowed(&mounts.replace("rw,nosuid,nodev", "rw")));
        for path in [
            "/work/nested",
            "/var/run/docker.sock",
            "/proc/unexpected",
            "/keys",
            "/data",
            "/other",
        ] {
            assert!(!mounts_allowed(&format!(
                "{mounts}7 1 1:8 / {path} ro - ext4 x ro\n"
            )));
        }
    }
}
