//! The worker supervisor is the only place that knows which jobs belong to a
//! terminal. Its processor allowance is the workspace's, not the service's.

use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use {std::io, tokio::net::unix::pipe};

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

#[cfg(target_os = "linux")]
pub(crate) async fn report_session(reports: pipe::Sender) -> io::Result<()> {
    use std::path::Path;

    let procfs = Path::new("/proc");
    let group = super::counters::group_dir(procfs, Path::new("/sys/fs/cgroup"));
    let mut interval = Interval::default();
    loop {
        // The service may not have a machine subscriber yet. Never build a
        // backlog or keep walking the process tree for an unread pipe.
        if rustix::io::ioctl_fionread(&reports)? == 0 {
            let group = group.clone();
            let (totals, cores) = tokio::task::spawn_blocking(move || {
                (
                    super::process::session(procfs, std::process::id()),
                    group.as_deref().and_then(super::counters::capacity),
                )
            })
            .await?;
            let report = interval.measure(
                Instant::now(),
                crate::linux::wall_time_ms(),
                totals,
                cores,
                rustix::param::clock_ticks_per_second(),
                rustix::param::page_size() as u64,
            );
            send(&reports, report)?;
        } else {
            interval = Interval::default();
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(target_os = "linux")]
fn send(reports: &pipe::Sender, report: Report) -> io::Result<()> {
    use rustix::io::Errno;

    // One nonblocking write below PIPE_BUF: a whole report or none at all.
    match rustix::io::write(reports, &report.encode()) {
        Ok(super::report::SIZE) | Err(Errno::AGAIN | Errno::INTR) => Ok(()),
        Ok(_) => Err(io::ErrorKind::WriteZero.into()),
        Err(e) => Err(e.into()),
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

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_full_pipe_drops_the_report_without_delaying_the_next_one() {
        use tokio::io::AsyncReadExt;

        let (worker, mut service) = pipe::pipe().unwrap();
        let mut sent = 0;
        while let Ok(n) = rustix::io::write(&worker, &[0; 4096]) {
            sent += n;
        }
        assert!(sent > 0);
        let mut report = Report {
            at_ms: 1234,
            processor_percent: None,
            resident_bytes: Some(800),
        };
        send(&worker, report).unwrap();
        service.read_exact(&mut vec![0; sent]).await.unwrap();
        report.at_ms += 1000;
        send(&worker, report).unwrap();
        drop(worker);
        let mut bytes = Vec::new();
        service.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, report.encode());
    }
}
