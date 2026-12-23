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
            registry.register(owner, Source::Child(child))
        }
        #[cfg(not(any(target_os = "linux", test)))]
        {
            let _ = (owner, pid);
            None
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn track_workspace(
        &self,
        owner: MachineOwner,
        lease: &Arc<tokio::net::UnixStream>,
    ) -> Option<Workload> {
        if !matches!(
            owner,
            MachineOwner::Terminal { .. }
                | MachineOwner::DevServer { .. }
                | MachineOwner::Agent { .. }
        ) {
            return None;
        }
        self.registry.upgrade()?.register(
            owner,
            Source::Workspace {
                lease: Arc::downgrade(lease),
                inbox: super::report::Inbox::default(),
            },
        )
    }
}

#[cfg(any(target_os = "linux", test))]
struct Entry {
    owner: MachineOwner,
    source: Mutex<Source>,
}

#[cfg(any(target_os = "linux", test))]
enum Source {
    Child(Process),
    #[cfg(target_os = "linux")]
    Workspace {
        lease: Weak<tokio::net::UnixStream>,
        inbox: super::report::Inbox,
    },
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

    fn register(&self, owner: MachineOwner, source: Source) -> Option<Workload> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|job| job.strong_count() > 0);
        if entries.len() >= 64 {
            return None;
        }
        let entry = Arc::new(Entry {
            owner,
            source: Mutex::new(source),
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
        let local = |owner: &MachineOwner, process: &mut Process| {
            let (processor_percent, resident_bytes) = process.read(budget, page_bytes)?;
            Some(WorkloadReading {
                owner: owner.clone(),
                scope: sample.scope,
                at_ms: sample.at_ms,
                processor_percent,
                resident_bytes,
            })
        };
        if let Some(service) = service {
            readings.extend(local(&MachineOwner::AkashOs, service));
        }
        for entry in entries {
            let mut source = entry.source.lock().unwrap_or_else(PoisonError::into_inner);
            readings.extend(match &mut *source {
                Source::Child(child) => local(&entry.owner, child),
                #[cfg(target_os = "linux")]
                Source::Workspace { lease, inbox } => lease.upgrade().and_then(|socket| {
                    inbox.read(&entry.owner, crate::linux::wall_time_ms(), |buf| {
                        socket.try_read(buf)
                    })
                }),
            });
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
        let lease = registry
            .register(provider.clone(), Source::Child(child))
            .unwrap();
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

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn workspace_readings_do_not_retain_a_lease_or_use_the_service_clock_or_budget() {
        use crate::machine::report::Report;
        use tokio::{io::AsyncWriteExt, net::UnixStream};

        let (service, mut worker) = UnixStream::pair().unwrap();
        let lease = Arc::new(service);
        let registry = Arc::new(Registry::default());
        let owner = MachineOwner::Terminal {
            session_id: akash_proto::SessionId("one".into()),
        };
        let _job = registry
            .handle()
            .track_workspace(owner.clone(), &lease)
            .unwrap();
        let sample = empty(MachineScope::Container, 100);
        let read = || registry.read(None, &sample, None, 4096);
        assert!(read().is_empty());
        let at_ms = crate::linux::wall_time_ms();
        let report = Report {
            at_ms,
            processor_percent: Some(43.5),
            resident_bytes: Some(1000),
        };
        worker.write_all(&report.encode()).await.unwrap();
        lease.readable().await.unwrap();
        let work = read();
        assert_eq!(work[0].owner, owner);
        assert_eq!(work[0].scope, MachineScope::WorkspaceContainer);
        assert_eq!(work[0].at_ms, at_ms);
        assert_eq!(work[0].processor_percent, Some(43.5));
        drop(lease);
        assert!(read().is_empty());
        worker.readable().await.unwrap();
        assert_eq!(worker.try_read(&mut [0; 1]).unwrap(), 0);
    }
}
