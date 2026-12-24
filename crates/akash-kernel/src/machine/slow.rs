//! Describe the pressure we can see, not a guess about the person's other programs.

use std::time::Duration;

use akash_proto::{MachineOwner, MachineSample, MachineScope, ProviderId, WorkloadReading};

#[derive(PartialEq, Eq)]
enum Pressure {
    Storage,
    Memory,
    Processor,
}

#[derive(Default)]
pub(super) struct Slowdown {
    previous: Option<(MachineScope, Pressure, Option<MachineOwner>)>,
    since: Duration,
    last: Duration,
}

impl Slowdown {
    pub(super) fn explain(
        &mut self,
        now: Duration,
        sample: &MachineSample,
        workloads: &[WorkloadReading],
    ) -> String {
        let previous = self.previous.take();
        let place = match sample.scope {
            MachineScope::Container => "the AkashOS container",
            MachineScope::WorkspaceContainer => "the workspace container",
            MachineScope::VirtualMachine => "the virtual machine",
            MachineScope::Computer => "this computer",
            MachineScope::Unavailable if cfg!(windows) => {
                return "AkashOS can only tell with Docker. Task Manager shows it: Ctrl Shift Esc."
                    .into();
            }
            MachineScope::Unavailable => {
                return "Machine readings are not available here, so AkashOS can't see what's slowing this computer down.".into();
            }
        };
        let local = workloads
            .iter()
            .filter(|w| w.scope == sample.scope && w.at_ms == sample.at_ms);
        let (pressure, owner, observation, help) = if sample.volumes_free_bytes == Some(0) {
            (
                Pressure::Storage,
                None,
                format!("AkashOS has no space left for data in {place}"),
                "free space on the data disk before saving",
            )
        } else if let (Some(used), Some(limit)) =
            (sample.memory_used_bytes, sample.memory_limit_bytes)
            && limit > 0
            && u128::from(used) * 100 >= u128::from(limit) * 95
        {
            let percent = u128::from(used) * 100 / u128::from(limit);
            let total = format!("{percent}% of the memory available to {place} is in use");
            // Resident pages can be shared. Never sum them or call them a share of the total.
            let largest = local
                .filter_map(|w| Some((w.resident_bytes?, &w.owner)))
                .filter(|&(bytes, _)| bytes > limit / 2 && bytes <= used)
                .max_by_key(|&(bytes, _)| bytes);
            if let Some((bytes, owner)) = largest {
                let (who, help) = identify(owner);
                let size = if bytes >= 1 << 20 {
                    format!("{} MiB", bytes >> 20)
                } else {
                    format!("{bytes} bytes")
                };
                (
                    Pressure::Memory,
                    Some(owner),
                    format!("{who} has {size} in RAM and {total}"),
                    help,
                )
            } else {
                (
                    Pressure::Memory,
                    None,
                    total,
                    "save your work and close an unused program",
                )
            }
        } else if let Some(busy) = sample.processor_percent.filter(|&n| n >= 90.0) {
            let largest = local
                .filter_map(|w| Some((w.processor_percent?, &w.owner)))
                .filter(|&(share, _)| share > 50.0 && share <= busy)
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((share, owner)) = largest {
                let (who, help) = identify(owner);
                (
                    Pressure::Processor,
                    Some(owner),
                    format!("{who} is using {share:.0}% of the CPU in {place}"),
                    help,
                )
            } else {
                (
                    Pressure::Processor,
                    None,
                    format!("The CPU in {place} is {busy:.0}% busy"),
                    "wait for a task to finish before starting another",
                )
            }
        } else {
            return format!("The readings from {place} don't tell me what's making it slow.");
        };

        // One live episode, not a history of owners. A gap in the one-second
        // samples breaks the evidence even if the same job is busy afterwards.
        self.previous = Some((sample.scope, pressure, owner.cloned()));
        if self.previous != previous
            || now
                .checked_sub(self.last)
                .is_none_or(|gap| gap > Duration::from_secs(3))
        {
            self.since = now;
        }
        self.last = now;
        let when = age((now - self.since).as_secs());
        format!("{observation} (first seen {when}); {help}.")
    }
}

fn age(seconds: u64) -> String {
    let (count, unit) = match seconds {
        0 => return "just now".into(),
        1..60 => (seconds, "second"),
        60..3600 => (seconds / 60, "minute"),
        _ => (seconds / 3600, "hour"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

fn identify(owner: &MachineOwner) -> (String, &'static str) {
    match owner {
        MachineOwner::AkashOs => ("AkashOS itself".into(), "let the current work finish"),
        MachineOwner::Provider { provider } => {
            let name = match provider {
                ProviderId::Claude => "Claude",
                ProviderId::Gpt => "GPT",
                ProviderId::Copilot => "Copilot",
            };
            (
                name.into(),
                "let this request finish before starting another",
            )
        }
        MachineOwner::Terminal { .. } => ("A terminal session".into(), "let its command finish"),
        MachineOwner::DevServer { server } => (
            format!("The development server on port {}", server.port),
            "stop the server when you're done testing",
        ),
        MachineOwner::Agent { .. } => (
            "An agent".into(),
            "let its run finish before starting another",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::empty;

    #[test]
    fn a_busy_workspace_or_old_reading_does_not_explain_a_busy_service() {
        let mut service = empty(MachineScope::Container, 3200);
        service.network_in_bytes_per_second = Some(100_000_000);
        let mut slow = Slowdown::default();
        assert!(
            slow.explain(Duration::ZERO, &service, &[])
                .contains("don't tell")
        );
        service.processor_percent = Some(96.0);
        let mut work = WorkloadReading {
            owner: MachineOwner::Agent {
                run_id: akash_proto::RunId("a".into()),
            },
            scope: MachineScope::WorkspaceContainer,
            processor_percent: Some(92.0),
            at_ms: 3200,
            resident_bytes: None,
        };
        let mut why = |work| slow.explain(Duration::ZERO, &service, &[work]);
        assert!(!why(work.clone()).contains("agent"));
        work.scope = MachineScope::Container;
        assert!(why(work.clone()).contains("An agent"));
        work.at_ms = 2200;
        assert!(!why(work).contains("agent"));
        service.memory_used_bytes = Some(975);
        service.memory_limit_bytes = Some(1000);
        assert!(
            slow.explain(Duration::ZERO, &service, &[])
                .contains("97% of the memory available to the AkashOS container")
        );
    }

    #[test]
    fn time_belongs_to_the_same_pressure_and_owner_not_the_latest_percentage() {
        let mut slow = Slowdown::default();
        let mut tick = |seconds: i64, provider, busy, share| {
            let mut sample = empty(MachineScope::VirtualMachine, seconds * 1000);
            sample.processor_percent = Some(busy);
            let work = WorkloadReading {
                owner: MachineOwner::Provider { provider },
                scope: sample.scope,
                at_ms: sample.at_ms,
                processor_percent: Some(share),
                resident_bytes: None,
            };
            slow.explain(Duration::from_secs(seconds as u64), &sample, &[work])
        };
        tick(1, ProviderId::Copilot, 96.0, 51.0);
        let text = tick(2, ProviderId::Copilot, 99.0, 67.0);
        assert!(text.contains("Copilot is using 67% of the CPU in the virtual machine"));
        assert!(text.contains("first seen 1 second ago"));
        assert!(text.contains("let this request finish"));
        assert!(tick(3, ProviderId::Claude, 95.0, 67.0).contains("just now"));
        assert!(tick(20, ProviderId::Claude, 95.0, 67.0).contains("just now"));
        tick(21, ProviderId::Claude, 12.0, 8.0);
        assert!(tick(22, ProviderId::Claude, 95.0, 67.0).contains("just now"));
    }

    #[test]
    fn memory_reports_resident_size_and_a_full_disk_takes_precedence() {
        let mut slow = Slowdown::default();
        let mut sample = empty(MachineScope::Computer, 5000);
        sample.memory_used_bytes = Some(970 << 20);
        sample.memory_limit_bytes = Some(1000 << 20);
        let work = WorkloadReading {
            owner: MachineOwner::AkashOs,
            scope: sample.scope,
            at_ms: sample.at_ms,
            resident_bytes: Some(600 << 20),
            processor_percent: None,
        };
        let memory = slow.explain(Duration::ZERO, &sample, std::slice::from_ref(&work));
        assert!(memory.contains("AkashOS itself has 600 MiB in RAM"));
        assert!(memory.contains("97%"));
        sample.volumes_free_bytes = Some(0);
        let disk = slow.explain(Duration::from_secs(1), &sample, &[work]);
        assert!(disk.contains("just now"));
        assert!(disk.contains("free space on the data disk"));
        assert!(!disk.contains("RAM"));
    }
}
