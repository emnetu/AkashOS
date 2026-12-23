//! The worker supervisor is the only place that knows which jobs belong to a
//! terminal. Its processor allowance is the workspace's, not the service's.

use std::time::{Duration, Instant};

use super::{counters::percent, report::Report};

#[derive(Default)]
struct Interval {
    previous: Option<(Instant, u64, f64)>,
}

impl Interval {
    fn measure(
        &mut self,
        now: Instant,
        at_ms: i64,
        totals: Option<(Option<u64>, Option<u64>)>,
        cores: Option<f64>,
        hz: u64,
        page_bytes: u64,
    ) -> Report {
        let (ticks, pages) = totals.unwrap_or((None, None));
        let prior = self.previous.take();
        let processor_percent = ticks.zip(cores).and_then(|(ticks, cores)| {
            self.previous = Some((now, ticks, cores));
            let (then, previous, capacity) = prior?;
            let budget = now.checked_duration_since(then)?.as_secs_f64() * cores * hz as f64;
            if capacity != cores || budget <= 0.0 {
                return None;
            }
            Some(percent(ticks.checked_sub(previous)? as f64, budget))
        });
        Report {
            at_ms,
            processor_percent,
            resident_bytes: pages.and_then(|n| n.checked_mul(page_bytes)),
        }
    }
}

#[cfg(all(target_os = "linux", feature = "pty-worker"))]
pub struct SessionMeter {
    group: Option<std::path::PathBuf>,
    last: Option<Instant>,
    interval: Interval,
    pending: Option<([u8; super::report::SIZE], usize)>,
}

#[cfg(all(target_os = "linux", feature = "pty-worker"))]
impl SessionMeter {
    pub fn start() -> Self {
        use std::path::Path;
        Self {
            group: super::counters::group_dir(Path::new("/proc"), Path::new("/sys/fs/cgroup")),
            last: None,
            interval: Interval::default(),
            pending: None,
        }
    }

    /// Called in the existing lease loop. Never change the socket's blocking
    /// mode, wait for space, or queue a second report behind a partial write.
    pub fn update(&mut self, lease: &std::os::unix::net::UnixStream) -> std::io::Result<()> {
        use rustix::{
            io::Errno,
            net::{SendFlags, send},
        };
        use std::path::Path;

        let now = Instant::now();
        if self.pending.is_none()
            && self
                .last
                .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(1))
        {
            self.last = Some(now);
            let report = self.interval.measure(
                now,
                crate::linux::wall_time_ms(),
                super::process::session(Path::new("/proc"), std::process::id()),
                self.group.as_deref().and_then(super::counters::capacity),
                rustix::param::clock_ticks_per_second(),
                rustix::param::page_size() as u64,
            );
            self.pending = Some((report.encode(), 0));
        }
        if let Some((frame, written)) = &mut self.pending {
            match send(
                lease,
                &frame[*written..],
                SendFlags::DONTWAIT | SendFlags::NOSIGNAL,
            ) {
                Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    *written += n;
                    if *written == frame.len() {
                        self.pending = None;
                    }
                }
                Err(Errno::AGAIN | Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_shares_use_the_workers_quota_and_do_not_invent_idle_ticks() {
        let mut interval = Interval::default();
        let start = Instant::now();
        let mut measure = |seconds, ticks, capacity| {
            interval.measure(
                start + Duration::from_secs(seconds),
                8000,
                Some((ticks, Some(4))),
                capacity,
                100,
                4096,
            )
        };
        let first = measure(0, Some(20), Some(0.5));
        assert_eq!(first.resident_bytes, Some(16_384));
        assert_eq!(first.processor_percent, None);
        assert_eq!(
            measure(2, Some(80), Some(0.5)).processor_percent,
            Some(60.0)
        );
        assert_eq!(measure(3, Some(84), Some(1.0)).processor_percent, None);
        assert_eq!(measure(4, None, Some(1.0)).processor_percent, None);
        assert_eq!(measure(5, Some(95), Some(1.0)).processor_percent, None);
        assert_eq!(measure(6, Some(95), None).processor_percent, None);
    }

    #[cfg(all(target_os = "linux", feature = "pty-worker"))]
    #[test]
    fn a_full_lease_does_not_block_or_replace_a_partially_written_frame() {
        use rustix::net::{SendFlags, send};
        use std::{io::Read, os::unix::net::UnixStream};

        let (worker, mut service) = UnixStream::pair().unwrap();
        worker
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut sent = 0;
        while let Ok(n) = send(&worker, &[0; 4096], SendFlags::DONTWAIT) {
            sent += n;
        }
        let mut meter = SessionMeter::start();
        let frame = Report {
            at_ms: 1234,
            processor_percent: None,
            resident_bytes: Some(800),
        }
        .encode();
        meter.pending = Some((frame, 3));
        meter.update(&worker).unwrap();
        assert_eq!(meter.pending, Some((frame, 3)));
        service.read_exact(&mut vec![0; sent]).unwrap();
        meter.update(&worker).unwrap();
        assert!(meter.pending.is_none());
        let mut bytes = [0; super::super::report::SIZE - 3];
        service.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, frame[3..]);
    }
}
