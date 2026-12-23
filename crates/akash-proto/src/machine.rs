//! Machine readings are observations, not an inventory of the person's processes.
//! A missing value was not measurable. A measured zero stays on the wire.

use serde::{Deserialize, Serialize};

use crate::{DevServer, ProviderId, RunId, SessionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineScope {
    Container,
    WorkspaceContainer,
    VirtualMachine,
    Computer,
    Unavailable,
}

/// All values in a sample share its scope and Unix timestamp. Rates cover the
/// interval ending at `at_ms` and are absent until there are two observations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MachineSample {
    pub scope: MachineScope,
    pub at_ms: i64,
    /// Share of the available processor time, not percent of a single core.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processor_percent: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_used_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_limit_bytes: Option<u64>,
    /// Allocated by AkashOS's data volumes, not everything on their disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volumes_used_bytes: Option<u64>,
    /// Space available to grow those volumes. Other users of the disk share it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volumes_free_bytes: Option<u64>,
    /// All non-loopback interfaces in this network namespace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_in_bytes_per_second: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_out_bytes_per_second: Option<u64>,
}

/// Only work AkashOS can identify by its own records. No process identifiers,
/// command lines, paths or environment variables cross the boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MachineOwner {
    AkashOs,
    Provider { provider: ProviderId },
    Terminal { session_id: SessionId },
    DevServer { server: DevServer },
    Agent { run_id: RunId },
}

/// A local reading covers the service process or one child it started. Several
/// programs can have the same owner. A workspace report covers the session's
/// process tree, with the workspace's own clock and processor allowance.
/// Its RSS includes shared pages once per process, not unique physical memory.
/// Neither that RSS nor the processor share belongs in the service's totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkloadReading {
    pub owner: MachineOwner,
    pub scope: MachineScope,
    pub at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processor_percent: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resident_bytes: Option<u64>,
}

/// One update on the window's shared stream. Only the first update carries
/// the preceding hour, at most one sample every 30 seconds and no owner trail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineReading {
    pub current: MachineSample,
    pub workloads: Vec<WorkloadReading>,
    /// One sentence for the window. "First seen" refers to the current stretch
    /// of high usage, not when a process started or a slowdown began.
    pub why_slow: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<MachineSample>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json, to_value};

    #[test]
    fn missing_measurements_are_not_reported_as_idle() {
        let wire = json!({
            "current": {"scope":"container", "at_ms":3400, "memory_used_bytes":42},
            "workloads": [{
                "scope":"workspace_container", "at_ms":3250,
                "owner":{"kind":"terminal","session_id":"a"},
                "processor_percent":0.0
            }],
            "why_slow":"These readings do not explain the slowdown."
        });
        let reading: MachineReading = from_value(wire.clone()).unwrap();
        assert_eq!(reading.current.processor_percent, None);
        assert_eq!(reading.workloads[0].processor_percent, Some(0.0));
        assert_eq!(to_value(reading).unwrap(), wire);
    }
}
