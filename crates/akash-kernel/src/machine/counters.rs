//! The container path never reads machine-wide CPU or memory counters.

use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader},
    path::{Component, Path, PathBuf},
    time::Duration,
};

use akash_proto::{MachineSample, MachineScope};

use super::empty;

pub(super) struct Counters {
    procfs: PathBuf,
    group: Option<PathBuf>,
    scope: MachineScope,
    previous: Option<Observation>,
}

struct Observation {
    time: Duration,
    cpu: Option<Processor>,
    links: Option<Links>,
}

type Links = BTreeMap<String, (u64, u64)>;

#[derive(Clone, Copy)]
enum Processor {
    System { busy: u64, total: u64 },
    Group { used_us: u64, cores: f64 },
}

impl Counters {
    pub(super) fn new(scope: MachineScope, procfs: &Path, groups: &Path) -> Self {
        let group = match scope {
            MachineScope::Container | MachineScope::WorkspaceContainer => group_dir(procfs, groups),
            _ => None,
        };
        Self {
            procfs: procfs.to_owned(),
            group,
            scope,
            previous: None,
        }
    }

    /// The second result is the processor budget for this interval, in the
    /// same units as the per-process counters in /proc/<pid>/stat.
    pub(super) fn read(
        &mut self,
        time: Duration,
        at_ms: i64,
        ticks_per_second: u64,
    ) -> (MachineSample, Option<f64>) {
        let mut sample = empty(self.scope, at_ms);
        let cpu = match self.scope {
            MachineScope::Computer | MachineScope::VirtualMachine => {
                if let Ok(memory) = fs::read_to_string(self.procfs.join("meminfo")) {
                    sample.memory_limit_bytes = kib(&memory, "MemTotal:");
                    sample.memory_used_bytes = sample
                        .memory_limit_bytes
                        .and_then(|total| total.checked_sub(kib(&memory, "MemAvailable:")?));
                }
                system_cpu(&self.procfs)
            }
            MachineScope::Container | MachineScope::WorkspaceContainer => {
                self.group.as_deref().and_then(|group| {
                    let read = |name| fs::read_to_string(group.join(name)).ok();
                    sample.memory_used_bytes =
                        read("memory.current").and_then(|s| s.trim().parse().ok());
                    sample.memory_limit_bytes =
                        read("memory.max").and_then(|s| s.trim().parse().ok());
                    let stats = read("cpu.stat")?;
                    let used_us = stats
                        .lines()
                        .find_map(|s| s.strip_prefix("usage_usec "))?
                        .trim()
                        .parse()
                        .ok()?;
                    Some(Processor::Group {
                        used_us,
                        cores: capacity(group)?,
                    })
                })
            }
            MachineScope::Unavailable => return (sample, None),
        };
        let current = Observation {
            cpu,
            time,
            links: links(&self.procfs),
        };
        let mut budget = None;
        if let Some(last) = &self.previous
            && let Some(elapsed) = time.checked_sub(last.time)
            && !elapsed.is_zero()
        {
            if let (Some(before), Some(after)) = (last.cpu, cpu)
                && let Some((percent, ticks)) = after.change(before, elapsed, ticks_per_second)
            {
                sample.processor_percent = Some(percent);
                budget = Some(ticks);
            }
            if let (Some(before), Some(after)) = (&last.links, &current.links)
                && before.keys().eq(after.keys())
            {
                let rate = |counter: fn(&(u64, u64)) -> u64| {
                    let change = before.iter().try_fold(0_u64, |sum, (link, old)| {
                        sum.checked_add(counter(after.get(link)?).checked_sub(counter(old))?)
                    })?;
                    let nanos = elapsed.as_nanos();
                    u64::try_from((u128::from(change) * 1_000_000_000 + nanos / 2) / nanos).ok()
                };
                sample.network_in_bytes_per_second = rate(|v| v.0);
                sample.network_out_bytes_per_second = rate(|v| v.1);
            }
        }
        self.previous = Some(current);
        (sample, budget)
    }
}

impl Processor {
    fn change(self, before: Self, elapsed: Duration, ticks_per_second: u64) -> Option<(f32, f64)> {
        let (used, ticks) = match (self, before) {
            (Self::System { busy, total }, Self::System { busy: b, total: t }) => {
                (busy.checked_sub(b)? as f64, total.checked_sub(t)? as f64)
            }
            (
                Self::Group { used_us, cores },
                Self::Group {
                    used_us: u,
                    cores: c,
                },
            ) if cores == c => {
                let hz = ticks_per_second as f64;
                (
                    used_us.checked_sub(u)? as f64 * hz / 1_000_000.0,
                    elapsed.as_secs_f64() * cores * hz,
                )
            }
            _ => return None,
        };
        (ticks > 0.0).then(|| (percent(used, ticks), ticks))
    }
}

pub(super) fn percent(used: f64, available: f64) -> f32 {
    // A quota period can straddle the sample boundary.
    (100.0 * used / available).min(100.0) as f32
}

fn system_cpu(procfs: &Path) -> Option<Processor> {
    let mut line = String::new();
    BufReader::new(fs::File::open(procfs.join("stat")).ok()?)
        .read_line(&mut line)
        .ok()?;
    let mut fields = line.split_ascii_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let mut total = 0_u64;
    let mut busy = 0_u64;
    // Guest ticks are already in user/nice. Idle, I/O wait and stolen time
    // aren't work this machine did.
    for i in 0..8 {
        let ticks = fields.next()?.parse().ok()?;
        total = total.checked_add(ticks)?;
        if !matches!(i, 3 | 4 | 7) {
            busy = busy.checked_add(ticks)?;
        }
    }
    Some(Processor::System { busy, total })
}

fn kib(memory: &str, key: &str) -> Option<u64> {
    memory
        .lines()
        .find_map(|s| s.strip_prefix(key))?
        .strip_suffix("kB")?
        .trim()
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

pub(super) fn group_dir(procfs: &Path, groups: &Path) -> Option<PathBuf> {
    let membership = fs::read_to_string(procfs.join("self/cgroup")).ok()?;
    let path = membership.lines().find_map(|s| s.strip_prefix("0::/"))?;
    let path = Path::new(path);
    if !path.components().all(|p| matches!(p, Component::Normal(_))) {
        return None;
    }
    // In a private cgroup namespace both paths usually say `/`. With a
    // subtree mount, membership can include a prefix already in the mount.
    let Ok(info) = fs::read_to_string(procfs.join("self/mountinfo")) else {
        return Some(groups.join(path));
    };
    mounted_group(&info, groups, path)
}

fn mounted_group(info: &str, groups: &Path, path: &Path) -> Option<PathBuf> {
    info.lines().find_map(|line| {
        let (mount, source) = line.split_once(" - ")?;
        source.strip_prefix("cgroup2 ")?;
        let mut fields = mount.split_ascii_whitespace();
        let root = fields.nth(3)?.strip_prefix('/')?;
        let target = Path::new(fields.next()?);
        target.strip_prefix(groups).ok()?;
        Some(target.join(path.strip_prefix(root).ok()?))
    })
}

pub(super) fn capacity(group: &Path) -> Option<f64> {
    let cpus = fs::read_to_string(group.join("cpuset.cpus.effective"))
        .ok()
        .and_then(|s| cpu_count(s.trim()))
        .map(f64::from);
    let max = fs::read_to_string(group.join("cpu.max")).ok()?;
    let mut fields = max.split_ascii_whitespace();
    let quota = fields.next()?;
    let period: u64 = fields.next()?.parse().ok()?;
    if period == 0 || fields.next().is_some() {
        return None;
    }
    if quota == "max" {
        return cpus;
    }
    let allowed = quota.parse::<u64>().ok()? as f64 / period as f64;
    (allowed > 0.0).then(|| cpus.map_or(allowed, |n| allowed.min(n)))
}

fn cpu_count(list: &str) -> Option<u32> {
    let mut last = None;
    let mut count = 0_u32;
    for part in list.split(',') {
        let (start, end) = part.split_once('-').unwrap_or((part, part));
        let (start, end) = (start.parse::<u32>().ok()?, end.parse::<u32>().ok()?);
        if last.is_some_and(|prior| prior >= start) {
            return None;
        }
        count = count.checked_add(end.checked_sub(start)?.checked_add(1)?)?;
        last = Some(end);
    }
    Some(count)
}

fn links(procfs: &Path) -> Option<Links> {
    let text = fs::read_to_string(procfs.join("self/net/dev")).ok()?;
    let mut links = Links::new();
    for row in text.lines().skip(2) {
        let (device, counts) = row.rsplit_once(':')?;
        let device = device.trim();
        if device == "lo" {
            continue;
        }
        let mut fields = counts.split_ascii_whitespace();
        let received = fields.next()?.parse().ok()?;
        let sent = fields.nth(7)?.parse().ok()?;
        links.insert(device.to_owned(), (received, sent));
    }
    (!links.is_empty()).then_some(links)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(root: &Path, device: &str, rx: u64, tx: u64) {
        fs::create_dir_all(root.join("self/net")).unwrap();
        let text = format!(
            "Inter-|\n face |\nlo: {tx} 0 0 0 0 0 0 0 {rx}\n {device}: {rx} 0 0 0 0 0 0 0 {tx}\n"
        );
        fs::write(root.join("self/net/dev"), text).unwrap();
    }

    #[test]
    fn container_rates_use_its_fractional_quota_and_real_elapsed_time() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let group = root.join("service");
        fs::create_dir(&group).unwrap();
        network(root, "eth0", 200, 40);
        fs::write(root.join("self/cgroup"), "0::/service\n").unwrap();
        fs::write(root.join("meminfo"), "MemTotal: 123456 kB\n").unwrap();
        fs::write(group.join("cpu.max"), "50000 100000\n").unwrap();
        fs::write(group.join("cpu.stat"), "usage_usec 3000\n").unwrap();
        fs::write(group.join("memory.current"), "42\n").unwrap();
        fs::write(group.join("memory.max"), "max\n").unwrap();
        let mut counters = Counters::new(MachineScope::Container, root, root);
        let (first, _) = counters.read(Duration::ZERO, 1000, 100);
        assert_eq!(first.memory_used_bytes, Some(42));
        assert_eq!(first.memory_limit_bytes, None);
        assert_eq!(first.processor_percent, None);
        assert_eq!(first.network_out_bytes_per_second, None);

        fs::write(group.join("memory.max"), "1080\n").unwrap();
        fs::write(group.join("cpu.stat"), "usage_usec 503000\n").unwrap();
        network(root, "eth0", 260, 44);
        let (second, ticks) = counters.read(Duration::from_secs(2), 900, 100);
        assert_eq!(second.processor_percent, Some(50.0));
        assert_eq!(ticks, Some(100.0));
        assert_eq!(second.memory_limit_bytes, Some(1080));
        assert_eq!(second.network_in_bytes_per_second, Some(30));
        assert_eq!(second.network_out_bytes_per_second, Some(2));

        fs::write(group.join("cpu.stat"), "usage_usec 1\n").unwrap();
        network(root, "eth0", 0, 44);
        let (reset, _) = counters.read(Duration::from_secs(3), 901, 100);
        assert_eq!(reset.processor_percent, None);
        assert_eq!(reset.network_in_bytes_per_second, None);
        assert_eq!(reset.network_out_bytes_per_second, Some(0));
        network(root, "eth1", 50_000, 44);
        let (changed, _) = counters.read(Duration::from_secs(4), 902, 100);
        assert_eq!(changed.network_in_bytes_per_second, None);
    }

    #[test]
    fn no_fallback_to_host_totals_when_a_controller_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("self")).unwrap();
        fs::write(root.join("self/cgroup"), "0::/\n").unwrap();
        fs::write(
            root.join("meminfo"),
            "MemTotal: 500 kB\nMemAvailable: 200 kB\n",
        )
        .unwrap();
        fs::write(root.join("cpu.max"), "max 100000").unwrap();
        fs::write(root.join("cpuset.cpus.effective"), "0-1,3,5-6").unwrap();
        assert_eq!(capacity(root), Some(5.0));
        fs::write(root.join("memory.max"), "3000").unwrap();
        let mut c = Counters::new(MachineScope::Container, root, root);
        let (sample, _) = c.read(Duration::ZERO, 10, 100);
        assert_eq!(sample.memory_used_bytes, None);
        assert_eq!(sample.memory_limit_bytes, Some(3000));
        fs::write(root.join("self/cgroup"), "0::/../foreign").unwrap();
        assert_eq!(group_dir(root, root), None);
    }

    #[test]
    fn resolve_only_our_own_subtree_of_the_unified_hierarchy() {
        let mounts = "1 0 0:1 / /sys/fs/cgroup ro - tmpfs tmpfs ro
2 1 0:2 /apps/7 /sys/fs/cgroup/unified ro - cgroup2 cgroup rw";
        let groups = Path::new("/sys/fs/cgroup");
        assert_eq!(
            mounted_group(mounts, groups, Path::new("apps/7/service")),
            Some(groups.join("unified").join("service"))
        );
        assert_eq!(mounted_group(mounts, groups, Path::new("apps/72")), None);
        let private = "2 1 0:2 / /sys/fs/cgroup ro - cgroup2 cgroup rw";
        assert_eq!(
            mounted_group(private, groups, Path::new("")),
            Some(groups.to_owned())
        );
    }

    #[test]
    fn system_samples_use_available_memory_and_do_not_count_guest_ticks_twice() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(
            root.join("meminfo"),
            "MemTotal: 500 kB\nMemAvailable: 200 kB\n",
        )
        .unwrap();
        for scope in [MachineScope::Computer, MachineScope::VirtualMachine] {
            let mut counters = Counters::new(scope, root, root);
            fs::write(root.join("stat"), "cpu 10 0 5 40 1 1 2 1 2 1\n").unwrap();
            counters.read(Duration::ZERO, 300, 100);
            fs::write(root.join("stat"), "cpu 40 0 25 90 1 1 2 1 14 3\n").unwrap();
            let (sample, _) = counters.read(Duration::from_secs(1), 1300, 100);
            assert_eq!(sample.scope, scope);
            assert_eq!(sample.memory_used_bytes, Some(300 * 1024));
            assert_eq!(sample.memory_limit_bytes, Some(500 * 1024));
            assert_eq!(sample.processor_percent, Some(50.0));
        }
    }
}
