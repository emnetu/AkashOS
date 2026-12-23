use std::{ffi::OsString, fs, io, os::unix::fs::MetadataExt, path::Path};

use nix::unistd::{Gid, Uid, getgroups};
use tokio::net::unix::UCred;

const SERVICE: &str = "AKASH_SERVICE_UID";
const WORKER: &str = "AKASH_WORKER_UID";
const GROUP: &str = "AKASH_WORKSPACE_GID";

#[derive(Clone, Copy)]
pub struct WorkspaceIds {
    pub service: u32,
    pub worker: u32,
    pub group: u32,
}

impl WorkspaceIds {
    pub fn from_env() -> io::Result<Self> {
        Self::read(|name| std::env::var_os(name))
    }

    fn read(setting: impl Fn(&str) -> Option<OsString>) -> io::Result<Self> {
        let number = |name, default| {
            let Some(value) = setting(name) else {
                return Ok(default);
            };
            value
                .to_str()
                .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|text| text.parse::<u32>().ok())
                .filter(|&n| n != 0 && n != u32::MAX)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("{name} must be a non-root user or group number."),
                    )
                })
        };
        Ok(Self {
            service: number(SERVICE, 65532)?,
            worker: number(WORKER, 65531)?,
            group: number(GROUP, 65532)?,
        })
    }

    #[cfg(feature = "pty-worker")]
    pub fn session_env(self) -> [(&'static str, String); 3] {
        [
            (SERVICE, self.service.to_string()),
            (WORKER, self.worker.to_string()),
            (GROUP, self.group.to_string()),
        ]
    }

    pub fn check(self, expected: u32, project: &Path) -> io::Result<()> {
        for map in ["/proc/self/uid_map", "/proc/self/gid_map"] {
            if !identity_map(&fs::read_to_string(map)?) {
                return Err(io::Error::other(
                    "Rootless Docker and remapped users are not supported for workspaces yet.",
                ));
            }
        }
        if Uid::effective().as_raw() != expected
            || Gid::effective().as_raw() != self.group
            || getgroups()?.iter().any(|g| g.as_raw() != self.group)
        {
            return Err(io::Error::other(
                "Run the workspace with the configured user and group.",
            ));
        }
        // Docker Desktop presents a synthetic owner. Its two stock users
        // share a group. On native Linux both containers are the owner.
        if self.worker == self.service {
            let owner = project.symlink_metadata()?;
            if (owner.uid(), owner.gid()) != (expected, self.group) {
                return Err(io::Error::other(
                    "Use the folder's owner and group. Root-owned folders aren't supported yet.",
                ));
            }
        }
        Ok(())
    }

    pub fn peer(self, peer: UCred, expected: u32) -> bool {
        // Even with identical user numbers, the other process must be
        // invisible from this PID namespace.
        peer.uid() == expected && peer.gid() == self.group && peer.pid() == Some(0)
    }
}

fn identity_map(map: &str) -> bool {
    map.split_ascii_whitespace().eq(["0", "0", "4294967295"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_and_group_can_differ_but_neither_can_be_root_or_unmapped() {
        let ids = WorkspaceIds::read(|name| match name {
            SERVICE | WORKER => Some("1000".into()),
            GROUP => Some("1001".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!((ids.service, ids.worker, ids.group), (1000, 1000, 1001));
        for name in [SERVICE, WORKER, GROUP] {
            for invalid in ["", "0", "-1", "4294967295", "1000:1001", "not a number"] {
                assert!(WorkspaceIds::read(|n| (n == name).then(|| invalid.into())).is_err());
            }
        }
        assert!(identity_map("         0          0 4294967295\n"));
        assert!(!identity_map("0 1000 1\n1 100000 65536\n"));
        assert!(!identity_map("0 0 1\n"));
    }

    #[tokio::test]
    async fn sharing_a_uid_does_not_admit_peers_from_our_own_pid_namespace() {
        let (a, _b) = tokio::net::UnixStream::pair().unwrap();
        let peer = a.peer_cred().unwrap();
        let ids = WorkspaceIds {
            service: peer.uid(),
            worker: peer.uid(),
            group: peer.gid(),
        };
        assert!(!ids.peer(peer, ids.service));
    }
}
