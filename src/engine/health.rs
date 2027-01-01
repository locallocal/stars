//! Local desktop samples are transient. Never put host counters in the usage ledger.
use super::{Ui, Update};
use std::{
    collections::HashMap,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Disk, DiskRefreshKind, Disks, Networks, System};

const GIB: f64 = 1_073_741_824.;
const CAPACITY_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HealthSample {
    pub at: Option<Instant>,
    pub cpu: f32,
    pub memory_gb: f64,
    pub total_memory_gb: f64,
    /// Received and transmitted bytes per second over non-loopback interfaces.
    pub network: Option<(f64, f64)>,
    /// Bytes read and written per second on the system disk.
    pub disk_io: Option<(f64, f64)>,
    /// Used and total bytes on the system volume.
    pub disk_space: Option<(u64, u64)>,
}

impl HealthSample {
    /// A longer pause breaks continuity for both rates and plotted lines.
    pub(crate) const MAX_GAP: Duration = Duration::from_secs(6);
}

/// Coalesce ticks when OS queries are slow. The PTY thread never waits for a
/// device or a UI subscriber, and dropping the engine releases this worker.
pub(super) fn start(ui: Ui) -> mpsc::SyncSender<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut sampler = Sampler::default();
        while rx.recv().is_ok() && !ui.is_closed() {
            let sample = sampler.sample();
            let _ = ui.try_send(Update::Health(sample));
        }
    });
    tx
}

type Bytes = (u64, u64);

struct Counters {
    at: Instant,
    interfaces: HashMap<String, Bytes>,
    disk: Option<Bytes>,
}

impl Counters {
    fn rates(&self, previous: &Self, out: &mut HealthSample) {
        // Drop bursts of queued ticks and old baselines after suspension.
        let elapsed = self.at.saturating_duration_since(previous.at);
        if !(Duration::from_millis(250)..=HealthSample::MAX_GAP).contains(&elapsed) {
            return;
        }
        let elapsed = elapsed.as_secs_f64();
        let rate = |(rx, tx): Bytes, (old_rx, old_tx): Bytes| {
            // Restricted or unsupported counters may always read zero.
            // Do not turn missing data into idle traffic or a large first delta.
            if (old_rx, old_tx) == (0, 0) {
                return None;
            }
            Some((
                rx.checked_sub(old_rx)? as f64 / elapsed,
                tx.checked_sub(old_tx)? as f64 / elapsed,
            ))
        };
        out.disk_io = self.disk.zip(previous.disk).and_then(|(a, b)| rate(a, b));
        // Subtract before summing. Hot-plugged interfaces can already have
        // substantial lifetime totals, while other links remain measurable.
        out.network = self
            .interfaces
            .iter()
            .filter_map(|(id, &bytes)| rate(bytes, *previous.interfaces.get(id)?))
            .reduce(|(r, t), (next_r, next_t)| (r + next_r, t + next_t));
    }
}

fn loopback(name: &str, addresses: &[sysinfo::IpNetwork]) -> bool {
    name == "lo"
        || name == "lo0"
        || name.starts_with("Loopback Pseudo-Interface")
        || (!addresses.is_empty() && addresses.iter().all(|ip| ip.addr.is_loopback()))
}

fn system_volume() -> Option<Disk> {
    // APFS volumes can report the same physical device counters. Select
    // exactly one mount and query only this device on subsequent ticks.
    #[cfg(windows)]
    let root = format!(
        "{}\\",
        std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
    );
    #[cfg(not(windows))]
    let root = "/";
    let disks = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing());
    Vec::<Disk>::from(disks)
        .into_iter()
        .find(|d| d.mount_point() == Path::new(&root))
}

#[derive(Default)]
struct Sampler {
    system: System,
    volume: Option<Disk>,
    capacity_at: Option<Instant>,
    previous: Option<Counters>,
}

impl Sampler {
    fn sample(&mut self) -> HealthSample {
        let mut refresh = DiskRefreshKind::nothing().with_io_usage();
        if self
            .capacity_at
            .is_none_or(|at| at.elapsed() >= CAPACITY_INTERVAL)
        {
            self.volume = system_volume();
            self.capacity_at = Some(Instant::now());
            refresh = refresh.with_storage();
        }
        let volume = self
            .volume
            .as_mut()
            .and_then(|disk| disk.refresh_specifics(refresh).then_some(disk));
        let mut sample = HealthSample::default();
        let mut disk_io = None;
        if let Some(disk) = volume {
            let total = disk.total_space();
            if total > 0 && disk.available_space() <= total {
                sample.disk_space = Some((total - disk.available_space(), total));
            }
            let usage = disk.usage();
            disk_io = Some((usage.total_read_bytes, usage.total_written_bytes));
        }

        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let interfaces = Networks::new_with_refreshed_list()
            .iter()
            .filter(|(name, data)| !loopback(name, data.ip_networks()))
            .map(|(name, data)| {
                (
                    name.clone(),
                    (data.total_received(), data.total_transmitted()),
                )
            })
            .collect();
        let now = Counters {
            at: Instant::now(),
            interfaces,
            disk: disk_io,
        };
        sample.at = Some(now.at);
        sample.cpu = self.system.global_cpu_usage();
        sample.memory_gb = self.system.used_memory() as f64 / GIB;
        sample.total_memory_gb = self.system.total_memory() as f64 / GIB;
        if let Some(previous) = &self.previous {
            now.rates(previous, &mut sample);
        }
        self.previous = Some(now);
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(at: Instant, interfaces: &[(&str, Bytes)], disk: Option<Bytes>) -> Counters {
        Counters {
            at,
            interfaces: interfaces
                .iter()
                .map(|(key, value)| (key.to_string(), *value))
                .collect(),
            disk,
        }
    }

    #[test]
    fn actual_interval_and_common_interfaces_determine_transfer_rates() {
        let t = Instant::now();
        let old = counters(
            t,
            &[("a", (10, 40)), ("b", (100, 100)), ("removed", (9999, 111))],
            Some((98, 80)),
        );
        let now = counters(
            t + Duration::from_millis(1500),
            &[
                ("a", (20, 60)),
                ("b", (120, 125)),
                ("new", (999_999, 888_888)),
            ],
            Some((128, 98)),
        );
        let mut sample = HealthSample::default();
        now.rates(&old, &mut sample);
        assert_eq!(sample.network, Some((20., 30.)));
        assert_eq!(sample.disk_io, Some((20., 12.)));
    }

    #[test]
    fn reset_missing_or_replaced_counters_do_not_look_like_activity() {
        let t = Instant::now();
        let old = counters(t, &[("en0", (10, 40))], Some((10, 20)));
        let later = t + Duration::from_secs(2);
        for now in [
            counters(later, &[("en0", (4, 50))], Some((120, 1))),
            counters(later, &[("en1", (500, 480))], None),
            counters(later, &[], None),
        ] {
            let mut sample = HealthSample::default();
            now.rates(&old, &mut sample);
            assert_eq!((sample.network, sample.disk_io), (None, None));
        }
        let idle = counters(later, &[("en0", (10, 40))], Some((10, 20)));
        let mut sample = HealthSample::default();
        idle.rates(&old, &mut sample);
        assert_eq!(sample.network, Some((0., 0.)));
        assert_eq!(sample.disk_io, Some((0., 0.)));
    }

    #[test]
    fn inaccessible_counters_are_neither_an_idle_link_nor_a_valid_baseline() {
        let t = Instant::now();
        let old = counters(t, &[("en0", (0, 0))], Some((0, 0)));
        for bytes in [(0, 0), (1_000_000, 500_000)] {
            let now = counters(t + Duration::from_secs(1), &[("en0", bytes)], Some(bytes));
            let mut sample = HealthSample::default();
            now.rates(&old, &mut sample);
            assert_eq!((sample.network, sample.disk_io), (None, None));
        }
    }

    #[test]
    fn stale_and_bunched_samples_require_a_new_baseline() {
        let t = Instant::now();
        let old = counters(t, &[("en0", (10, 40))], Some((10, 20)));
        for interval in [
            Duration::ZERO,
            Duration::from_millis(10),
            Duration::from_secs(3600),
        ] {
            let now = counters(t + interval, &[("en0", (20, 70))], Some((30, 70)));
            let mut sample = HealthSample::default();
            now.rates(&old, &mut sample);
            assert_eq!((sample.network, sample.disk_io), (None, None));
        }
    }

    #[test]
    fn excludes_loopbacks_without_dropping_ordinary_lan_interfaces() {
        for name in ["lo", "lo0", "Loopback Pseudo-Interface 1"] {
            assert!(loopback(name, &[]));
        }
        let ip = |addr: &str| sysinfo::IpNetwork {
            addr: addr.parse().unwrap(),
            prefix: 8,
        };
        assert!(loopback("virtual", &[ip("127.0.0.1"), ip("::1")]));
        assert!(!loopback("en0", &[ip("192.168.0.1")]));
    }

    #[test]
    fn first_sample_reports_no_rates() {
        let mut sampler = Sampler::default();
        let sample = sampler.sample();
        assert!(sample.at.is_some());
        assert_eq!((sample.network, sample.disk_io), (None, None));
    }
}
