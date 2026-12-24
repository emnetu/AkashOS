//! A single one-second sampler feeds the window stream. A slow subscriber
//! skips intermediate updates; only coarse machine totals stay in memory.

#[cfg(any(target_os = "linux", test))]
mod counters;
#[cfg(target_os = "linux")]
mod monitor;
#[cfg(any(target_os = "linux", test))]
mod process;
#[cfg(any(target_os = "linux", test))]
mod report;
#[cfg(any(all(target_os = "linux", feature = "pty-worker"), test))]
mod session;
mod slow;
mod work;
#[cfg(target_os = "linux")]
pub(crate) use monitor::Monitor;
#[cfg(all(target_os = "linux", any(feature = "pty-worker", test)))]
pub(crate) use session::report_session;
pub use work::{Workload, Workloads};

use std::{collections::VecDeque, time::Duration};

use akash_proto::{MachineReading, MachineSample, MachineScope, WorkloadReading};
use tokio::sync::watch;

const HOUR: Duration = Duration::from_secs(3600);
const STEP: Duration = Duration::from_secs(30);

pub struct MachineSubscription {
    updates: watch::Receiver<Feed>,
    first: bool,
}

impl MachineSubscription {
    fn new(mut updates: watch::Receiver<Feed>) -> Self {
        updates.mark_changed();
        Self {
            updates,
            first: true,
        }
    }

    pub(crate) fn unavailable(at_ms: i64) -> Self {
        let mut feed = Feed::default();
        feed.publish(
            Duration::ZERO,
            empty(MachineScope::Unavailable, at_ms),
            Vec::new(),
        );
        Self::new(watch::channel(feed).1)
    }

    /// The first reading includes history. An unsupported kernel reports
    /// `Unavailable` once and then ends just this source of the shared stream.
    pub async fn next(&mut self) -> Option<MachineReading> {
        loop {
            self.updates.changed().await.ok()?;
            let feed = self.updates.borrow_and_update();
            if let Some((_, current)) = &feed.current {
                let mut reading = current.clone();
                if self.first {
                    reading.history = feed.history.iter().map(|(_, sample)| *sample).collect();
                    self.first = false;
                }
                return Some(reading);
            }
        }
    }
}

#[derive(Default)]
struct Feed {
    current: Option<(Duration, MachineReading)>,
    history: VecDeque<(Duration, MachineSample)>,
    slowdown: slow::Slowdown,
}

impl Feed {
    fn publish(&mut self, now: Duration, current: MachineSample, workloads: Vec<WorkloadReading>) {
        // Expire by elapsed time, not wall time: adjusting the clock or
        // suspending the sampler must not manufacture measurements.
        while self
            .history
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > HOUR)
        {
            self.history.pop_front();
        }
        if let Some((at, prior)) = self.current.take()
            && now.saturating_sub(at) <= HOUR
            && self
                .history
                .back()
                .is_none_or(|(last, _)| at.saturating_sub(*last) >= STEP)
        {
            self.history.push_back((at, prior.current));
        }
        let why_slow = self.slowdown.explain(now, &current, &workloads);
        self.current = Some((
            now,
            MachineReading {
                current,
                workloads,
                why_slow,
                history: Vec::new(),
            },
        ));
    }
}

fn empty(scope: MachineScope, at_ms: i64) -> MachineSample {
    MachineSample {
        scope,
        at_ms,
        processor_percent: None,
        memory_used_bytes: None,
        memory_limit_bytes: None,
        volumes_used_bytes: None,
        volumes_free_bytes: None,
        network_in_bytes_per_second: None,
        network_out_bytes_per_second: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kernel, MemoryKernel};

    #[cfg(windows)]
    const WINDOWS_UNAVAILABLE: &str =
        "AkashOS can only tell with Docker. Task Manager shows it: Ctrl Shift Esc.";

    #[tokio::test]
    async fn unsupported_is_one_explicit_answer_not_a_machine_with_zero_usage() {
        let kernel = MemoryKernel::new(4500).unwrap();
        let mut sub = kernel.subscribe_machine().unwrap();
        let reading = sub.next().await.unwrap();
        assert_eq!(reading.current, empty(MachineScope::Unavailable, 4500));
        #[cfg(windows)]
        assert_eq!(reading.why_slow, WINDOWS_UNAVAILABLE);
        #[cfg(not(windows))]
        assert!(reading.why_slow.contains("not available"));
        assert!(reading.workloads.is_empty());
        assert!(sub.next().await.is_none());
    }

    #[cfg(not(target_os = "linux"))]
    #[tokio::test]
    async fn a_native_development_store_does_not_imply_access_to_linux_measurements() {
        let root = tempfile::tempdir().unwrap();
        let kernel = crate::LinuxKernel::new(
            root.path().join("data"),
            root.path().join("keys"),
            "127.0.0.1:0",
        )
        .unwrap()
        .at_fixed_time(1200);
        let mut sub = kernel.subscribe_machine().unwrap();
        let reading = sub.next().await.unwrap();
        assert_eq!(reading.current, empty(MachineScope::Unavailable, 1200));
        #[cfg(windows)]
        assert_eq!(reading.why_slow, WINDOWS_UNAVAILABLE);
        assert!(sub.next().await.is_none());
    }

    #[tokio::test]
    async fn slow_readers_skip_ticks_and_only_the_first_event_carries_the_last_hour() {
        let (sender, updates) = watch::channel(Feed::default());
        let mut slow = MachineSubscription::new(updates);
        let tick = |seconds: i64| {
            sender.send_modify(|feed| {
                let sample = empty(MachineScope::VirtualMachine, seconds * 1000);
                feed.publish(Duration::from_secs(seconds as u64), sample, Vec::new());
            });
        };
        for second in 0..=7200 {
            tick(second);
        }
        let first = slow.next().await.unwrap();
        assert_eq!(first.current.at_ms, 7_200_000);
        assert_eq!(first.history.len(), 120);
        assert_eq!(first.history[0].at_ms, 3_600_000);
        assert_eq!(first.history[119].at_ms, 7_170_000);
        let mut new = MachineSubscription::new(sender.subscribe());
        assert_eq!(new.next().await.unwrap(), first);
        tick(7201);
        assert!(slow.next().await.unwrap().history.is_empty());
        tick(12_000);
        let mut after_gap = MachineSubscription::new(sender.subscribe());
        assert!(after_gap.next().await.unwrap().history.is_empty());
    }
}
