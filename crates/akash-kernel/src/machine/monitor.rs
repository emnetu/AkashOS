use std::{
    collections::HashSet,
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use akash_proto::MachineScope;
use nix::sys::statvfs::statvfs;
use tokio::sync::watch;

use super::{
    Feed, MachineSubscription, Workloads, counters::Counters, process::Process, work::Registry,
};
use crate::{KernelError, Result, check_volume_name, linux::wall_time_ms};

#[derive(Default)]
pub(crate) struct Monitor {
    running: Mutex<Option<Arc<watch::Sender<Feed>>>>,
    registry: Arc<Registry>,
}

impl Monitor {
    pub(crate) fn workloads(&self) -> Workloads {
        self.registry.handle()
    }

    pub(crate) fn subscribe(
        &self,
        data: &Path,
        vessel: &str,
        fixed_now: Option<i64>,
    ) -> Result<MachineSubscription> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(sender) = &*running {
            return Ok(MachineSubscription::new(sender.subscribe()));
        }
        let scope = scope(vessel);
        if scope == MachineScope::Unavailable {
            return Ok(MachineSubscription::unavailable(
                fixed_now.unwrap_or_else(wall_time_ms),
            ));
        }
        let data = data.to_owned();
        let (sender, updates) = watch::channel(Feed::default());
        let sender = Arc::new(sender);
        let lifetime = Arc::downgrade(&sender);
        let registry = self.registry.clone();
        // Neither the sampler nor an open subscription keeps the kernel alive.
        thread::Builder::new()
            .name("akash-machine".into())
            .spawn(move || {
                let mut counters =
                    Counters::new(scope, Path::new("/proc"), Path::new("/sys/fs/cgroup"));
                let ticks = rustix::param::clock_ticks_per_second();
                let page_bytes = rustix::param::page_size() as u64;
                let mut service = Process::open(Path::new("/proc/self/stat"), None);
                let start = Instant::now();
                while let Some(sender) = lifetime.upgrade() {
                    let time = start.elapsed();
                    let at_ms = fixed_now.unwrap_or_else(wall_time_ms);
                    let (mut current, budget) = counters.read(time, at_ms, ticks);
                    let work = registry.read(service.as_mut(), &current, budget, page_bytes);
                    current.volumes_used_bytes = allocated(&data);
                    current.volumes_free_bytes = statvfs(&data)
                        .ok()
                        .filter(|fs| fs.fragment_size() > 0)
                        .and_then(|fs| fs.blocks_available().checked_mul(fs.fragment_size()));
                    sender.send_modify(|feed| feed.publish(time, current, work));
                    drop(sender);
                    thread::sleep(Duration::from_secs(1));
                }
            })
            .map_err(KernelError::Machine)?;
        *running = Some(sender);
        Ok(MachineSubscription::new(updates))
    }
}

fn scope(vessel: &str) -> MachineScope {
    // A container marker takes precedence even if a launcher's vessel setting
    // is missing or wrong. Never fall through to host counters in that case.
    if matches!(vessel, "docker" | "container")
        || std::process::id() == 1
        || std::env::var_os("container").is_some()
        || std::env::var_os("KUBERNETES_SERVICE_HOST").is_some()
        || [
            "/.dockerenv",
            "/run/.containerenv",
            "/run/systemd/container",
        ]
        .iter()
        .any(|path| Path::new(path).exists())
    {
        return MachineScope::Container;
    }
    match vessel {
        "vm" | "qemu" => MachineScope::VirtualMachine,
        "host" => MachineScope::Computer,
        _ => MachineScope::Unavailable,
    }
}

fn allocated(data: &Path) -> Option<u64> {
    let mut used = 0_u64;
    let mut counted = HashSet::new();
    for (index, entry) in fs::read_dir(data).ok()?.enumerate() {
        // This is the flat directory of kernel volumes, never a project tree.
        if index >= 1024 {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some(volume) = name.to_str().and_then(|s| s.strip_suffix(".akv")) else {
            continue;
        };
        if check_volume_name(volume).is_err() {
            continue;
        }
        let meta = entry.metadata().ok()?;
        if meta.is_file() && counted.insert((meta.dev(), meta.ino())) {
            used = used.checked_add(meta.blocks().checked_mul(512)?)?;
        }
    }
    Some(used)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kernel, LinuxKernel};

    #[tokio::test]
    async fn the_kernel_counts_only_its_volumes_and_reuses_the_sampler() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("store");
        let kernel = LinuxKernel::new(&data, root.path().join("keys"), "127.0.0.1:0")
            .unwrap()
            .at_fixed_time(1234);
        let volume = kernel.volume("world").unwrap();
        volume.write_at(0, b"sample").unwrap();
        volume.sync().unwrap();
        let file = data.join("world.akv");
        fs::hard_link(&file, data.join("copy.akv")).unwrap();
        fs::write(data.join("unrelated"), [0; 8192]).unwrap();
        std::os::unix::fs::symlink(data.join("unrelated"), data.join("link.akv")).unwrap();
        let mut first = kernel.subscribe_machine().unwrap();
        let second = kernel.subscribe_machine().unwrap();
        assert!(first.updates.same_channel(&second.updates));
        let reading = first.next().await.unwrap();
        let sample = reading.current;
        assert_eq!(sample.at_ms, 1234);
        assert_eq!(
            sample.volumes_used_bytes,
            Some(file.metadata().unwrap().blocks() * 512)
        );
        assert!(sample.volumes_free_bytes.is_some());
        let service = &reading.workloads[0];
        assert_eq!(service.owner, akash_proto::MachineOwner::AkashOs);
        assert_eq!(service.at_ms, sample.at_ms);
        assert_eq!(service.scope, sample.scope);
        assert!(service.resident_bytes.is_some());
        assert_eq!(service.processor_percent, None);
        drop(kernel);
        assert!(first.next().await.is_none());
    }
}
