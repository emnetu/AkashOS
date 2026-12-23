//! Check the container before accepting a lease. The worker never sets up a
//! sandbox itself and must not start as a normal program on the host.

use std::{fs, io, os::unix::fs::MetadataExt};

use akash_kernel::{SERVICE_UID, WORKER_UID};
use nix::{
    sys::prctl,
    unistd::{AccessFlags, Gid, Uid, access, getgroups, getppid},
};

pub const HOME: &str = "/home/workspace";
pub const PROJECT: &str = "/work";

pub fn check(session: bool) -> io::Result<()> {
    let isolated = if session {
        getppid().as_raw() == 1
    } else {
        std::process::id() == 1
    };
    if !isolated
        || Uid::effective().as_raw() != WORKER_UID
        || Gid::effective().as_raw() != SERVICE_UID
        || getgroups()?.iter().any(|g| g.as_raw() != SERVICE_UID)
        || !prctl::get_no_new_privs()?
        || !unprivileged(&fs::read_to_string("/proc/self/status")?)
    {
        return Err(io::Error::other(
            "The workspace needs its own unprivileged container.",
        ));
    }
    prctl::set_dumpable(false)?;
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
    let project = fs::symlink_metadata(PROJECT)?;
    let home = fs::symlink_metadata(HOME)?;
    let bridge = fs::symlink_metadata("/bridge")?;
    if !project.is_dir()
        || !home.is_dir()
        || home.uid() != WORKER_UID
        || home.gid() != SERVICE_UID
        || home.mode() & 0o777 != 0o700
        || !bridge.is_dir()
        || bridge.uid() != WORKER_UID
        || bridge.gid() != SERVICE_UID
        || bridge.mode() & 0o777 != 0o750
        || [home, bridge]
            .iter()
            .any(|dir| (dir.dev(), dir.ino()) == (project.dev(), project.ino()))
    {
        return Err(io::Error::other(
            "The project, home and bridge must be separate directories.",
        ));
    }
    for dir in [PROJECT, HOME, "/bridge", "/tmp"] {
        access(
            dir,
            AccessFlags::R_OK | AccessFlags::W_OK | AccessFlags::X_OK,
        )?;
    }
    Ok(())
}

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
    let mut required = vec![
        ("/", "ro"),
        (PROJECT, "rw"),
        (HOME, "rw"),
        ("/bridge", "rw"),
        ("/tmp", "rw"),
    ];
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
        if let Some(index) = required.iter().position(|(name, _)| *name == path) {
            let (_, mode) = required.swap_remove(index);
            let has = |flag| flags.split(',').any(|f| f == flag);
            if !has(mode) || (path == "/tmp" && !(kind == "tmpfs" && has("nosuid") && has("nodev")))
            {
                return false;
            }
        } else {
            match path {
                "/proc" if kind == "proc" => {}
                "/sys" if kind == "sysfs" => {}
                "/sys/fs/cgroup" if kind == "cgroup2" => {}
                "/dev" | "/dev/shm" if kind == "tmpfs" => {}
                "/dev/pts" if kind == "devpts" => {}
                "/dev/mqueue" if kind == "mqueue" => {}
                "/etc/hosts" | "/etc/resolv.conf" | "/etc/hostname" => {}
                // Docker makes parts of proc read-only and masks others with tmpfs.
                p if p.starts_with("/proc/") && matches!(kind, "proc" | "tmpfs") => {}
                p if p.starts_with("/sys/") && kind == "tmpfs" => {}
                _ => return false,
            }
        }
    }
    required.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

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
9 1 1:10 /null /proc/keys rw - tmpfs tmpfs rw\n";
        assert!(mounts_allowed(mounts));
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
