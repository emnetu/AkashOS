use akash_proto::MachineOwner;

#[cfg(any(target_os = "linux", test))]
use {
    super::process::Process,
    akash_proto::{MachineSample, WorkloadReading},
    std::{
        path::Path,
        sync::{Arc, Mutex, PoisonError, Weak},
    },
};

/// Clonable into a task before it launches a program. Does not start a sampler.
#[derive(Clone, Default)]
pub struct Workloads {
    #[cfg(any(target_os = "linux", test))]
    registry: Weak<Registry>,
}

/// Dropping this stops attribution, not the program.
#[must_use = "keep this with the child for the lifetime of the operation"]
pub struct Workload {
    #[cfg(any(target_os = "linux", test))]
    _entry: Arc<Entry>,
}

impl Workloads {
    /// Use the id from a newly spawned child, never a PID from the window.
    /// Missing proc access or an already-exited child just means no reading.
    pub fn track_child(&self, owner: MachineOwner, pid: u32) -> Option<Workload> {
        #[cfg(any(target_os = "linux", test))]
        {
            let registry = self.registry.upgrade()?;
            if !matches!(
                owner,
                MachineOwner::Provider { .. }
                    | MachineOwner::DevServer { .. }
                    | MachineOwner::Agent { .. }
            ) {
                return None;
            }
            let path = Path::new("/proc").join(pid.to_string()).join("stat");
            let child = Process::open(&path, Some(std::process::id()))?;
            registry.register(owner, child)
        }
        #[cfg(not(any(target_os = "linux", test)))]
        {
            let _ = (owner, pid);
            None
        }
    }
}

#[cfg(any(target_os = "linux", test))]
struct Entry {
    owner: MachineOwner,
    child: Mutex<Process>,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
pub(super) struct Registry(Mutex<Vec<Weak<Entry>>>);

#[cfg(any(target_os = "linux", test))]
impl Registry {
    pub(super) fn handle(self: &Arc<Self>) -> Workloads {
        Workloads {
            registry: Arc::downgrade(self),
        }
    }

    fn register(&self, owner: MachineOwner, child: Process) -> Option<Workload> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|job| job.strong_count() > 0);
        if entries.len() >= 64 {
            return None;
        }
        let entry = Arc::new(Entry {
            owner,
            child: Mutex::new(child),
        });
        entries.push(Arc::downgrade(&entry));
        Some(Workload { _entry: entry })
    }

    pub(super) fn read(
        &self,
        service: Option<&mut Process>,
        sample: &MachineSample,
        budget: Option<f64>,
        page_bytes: u64,
    ) -> Vec<WorkloadReading> {
        let entries: Vec<_> = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        let mut readings = Vec::with_capacity(entries.len() + 1);
        let mut add = |owner: &MachineOwner, process: &mut Process| {
            if let Some((processor_percent, resident_bytes)) = process.read(budget, page_bytes) {
                readings.push(WorkloadReading {
                    owner: owner.clone(),
                    scope: sample.scope,
                    at_ms: sample.at_ms,
                    processor_percent,
                    resident_bytes,
                });
            }
        };
        if let Some(service) = service {
            add(&MachineOwner::AkashOs, service);
        }
        for entry in entries {
            let mut child = entry.child.lock().unwrap_or_else(PoisonError::into_inner);
            add(&entry.owner, &mut child);
        }
        readings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::empty;
    use akash_proto::{MachineScope, ProviderId};

    #[test]
    fn only_live_registrations_are_reported_with_the_service_scope_and_clock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stat");
        std::fs::write(
            &path,
            "5 (p) R 4 0 0 0 0 0 0 0 0 0 15 5 7 8 0 0 1 0 123 8192 2",
        )
        .unwrap();
        let registry = Arc::new(Registry::default());
        let handle = registry.handle();
        let provider = MachineOwner::Provider {
            provider: ProviderId::Copilot,
        };
        let child = Process::open(&path, Some(4)).unwrap();
        let lease = registry.register(provider.clone(), child).unwrap();
        let sample = empty(MachineScope::Container, 4000);
        let mut service = Process::open(&path, None).unwrap();
        let mut read = || registry.read(Some(&mut service), &sample, Some(100.0), 4096);
        let first = read();
        assert_eq!(first[0].owner, MachineOwner::AkashOs);
        assert_eq!(first[1].owner, provider);
        assert_eq!(first[1].scope, sample.scope);
        assert_eq!(first[1].at_ms, sample.at_ms);
        assert_eq!(first[1].processor_percent, None);
        assert_eq!(read()[1].processor_percent, Some(0.0));
        drop(lease);
        assert_eq!(read().len(), 1);
        drop(registry);
        assert!(handle.registry.upgrade().is_none());
    }
}
