//! Live system metrics: CPU, memory, GPU and disks.

pub mod gpu;
pub mod history;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sysinfo::{Components, Disks, System};

pub use gpu::GpuInfo;
pub use history::History;

const HISTORY_LEN: usize = 240;
const DISK_REFRESH: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default)]
pub struct HostInfo {
    pub hostname: String,
    pub os: String,
    pub kernel: String,
    pub cpu_brand: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiskInfo {
    pub device: String,
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub available: u64,
}

impl DiskInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub cpu_pct: f64,
    pub per_core: Vec<f64>,
    pub cpu_freq_mhz: u64,
    pub cpu_temp_c: Option<f32>,
    pub load_avg: Option<[f64; 3]>,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub uptime_s: Option<u64>,
    pub gpus: Vec<GpuInfo>,
    pub disks: Vec<DiskInfo>,
}

pub struct Collector {
    sys: System,
    disks: Option<Disks>,
    components: Option<Components>,
    gpu: gpu::GpuProbe,
    last_disk_refresh: Instant,
    pub host: HostInfo,
    pub snapshot: Snapshot,
    pub cpu_history: History,
    pub mem_history: History,
    pub gpu_history: History,
}

impl Collector {
    /// Fails only if the core system source cannot be opened; disks and
    /// sensors are optional and simply stay empty when unavailable.
    pub fn new() -> Result<Self, String> {
        let mut sys = System::new().map_err(|e| format!("cannot read system info: {e}"))?;
        sys.refresh_cpu_all();
        sys.refresh_memory();
        let host = HostInfo {
            hostname: System::host_name().unwrap_or_else(|_| "localhost".into()),
            os: System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.into()),
            kernel: System::kernel_version().unwrap_or_default(),
            cpu_brand: sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .unwrap_or_default(),
        };
        let mut collector = Self {
            sys,
            disks: Disks::new_with_refreshed_list().ok(),
            components: Components::new_with_refreshed_list().ok(),
            gpu: gpu::GpuProbe::new(),
            last_disk_refresh: Instant::now(),
            host,
            snapshot: Snapshot::default(),
            cpu_history: History::new(HISTORY_LEN),
            mem_history: History::new(HISTORY_LEN),
            gpu_history: History::new(HISTORY_LEN),
        };
        collector.snapshot.disks = collect_disks(collector.disks.as_ref());
        Ok(collector)
    }

    /// Refreshes every source and appends to the history buffers.
    pub fn refresh(&mut self) {
        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        if let Some(components) = self.components.as_mut() {
            components.refresh(false);
        }
        if self.last_disk_refresh.elapsed() >= DISK_REFRESH {
            if let Some(disks) = self.disks.as_mut() {
                disks.refresh(true);
            }
            self.last_disk_refresh = Instant::now();
        }

        let load = System::load_average()
            .ok()
            .map(|l| [l.one, l.five, l.fifteen]);
        let cpus = self.sys.cpus();
        let snap = Snapshot {
            cpu_pct: f64::from(self.sys.global_cpu_usage()),
            per_core: cpus.iter().map(|c| f64::from(c.usage())).collect(),
            cpu_freq_mhz: cpus.iter().map(|c| c.frequency()).max().unwrap_or(0),
            cpu_temp_c: self.components.as_ref().and_then(cpu_temperature),
            load_avg: load,
            mem_total: self.sys.total_memory(),
            mem_used: self.sys.used_memory(),
            mem_available: self.sys.available_memory(),
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
            uptime_s: System::uptime().ok(),
            gpus: self.gpu.read(),
            disks: collect_disks(self.disks.as_ref()),
        };

        if !snap.per_core.is_empty() {
            self.cpu_history.push(snap.cpu_pct.round() as u64);
        }
        if snap.mem_total > 0 {
            self.mem_history
                .push(crate::format::percent(snap.mem_used, snap.mem_total).round() as u64);
        }
        if let Some(gpu_util) = snap.gpus.iter().filter_map(|g| g.util_pct).reduce(f64::max) {
            self.gpu_history.push(gpu_util.round() as u64);
        }
        self.snapshot = snap;
    }
}

fn cpu_temperature(components: &Components) -> Option<f32> {
    const PREFERRED: [&str; 4] = ["tctl", "tdie", "package id 0", "cpu"];
    PREFERRED.iter().find_map(|wanted| {
        components
            .iter()
            .find(|c| c.label().to_lowercase().contains(wanted))
            .and_then(|c| c.temperature())
    })
}

fn collect_disks(disks: Option<&Disks>) -> Vec<DiskInfo> {
    let Some(disks) = disks else {
        return Vec::new();
    };
    let raw = disks
        .iter()
        .map(|d| DiskInfo {
            device: d.name().to_string_lossy().into_owned(),
            mount: d.mount_point().to_string_lossy().into_owned(),
            fs: d.file_system().to_string_lossy().into_owned(),
            total: d.total_space(),
            available: d.available_space(),
        })
        .collect();
    dedupe_disks(raw)
}

/// Btrfs subvolumes show the same device at many mount points
/// (`/`, `/home`, `/var/log` …). Keep one entry per device — the shortest mount —
/// and drop pseudo filesystems with no capacity.
pub fn dedupe_disks(disks: Vec<DiskInfo>) -> Vec<DiskInfo> {
    let mut best: HashMap<String, DiskInfo> = HashMap::new();
    for disk in disks.into_iter().filter(|d| d.total > 0) {
        #[cfg(windows)]
        let key = disk.mount.to_lowercase();
        #[cfg(not(windows))]
        let key = disk.device.clone();
        match best.get(&key) {
            Some(existing) if existing.mount.len() <= disk.mount.len() => {}
            _ => {
                best.insert(key, disk);
            }
        }
    }
    let mut out: Vec<DiskInfo> = best.into_values().collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(device: &str, mount: &str, total: u64) -> DiskInfo {
        DiskInfo {
            device: device.into(),
            mount: mount.into(),
            fs: "btrfs".into(),
            total,
            available: total / 2,
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn dedupes_btrfs_subvolumes_keeping_shortest_mount() {
        let out = dedupe_disks(vec![
            disk("/dev/nvme0n1p2", "/home", 1000),
            disk("/dev/nvme0n1p2", "/", 1000),
            disk("/dev/nvme0n1p2", "/var/log", 1000),
            disk("/dev/nvme0n1p1", "/boot", 100),
            disk("tmpfs", "/tmp", 0),
        ]);
        let mounts: Vec<&str> = out.iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(mounts, vec!["/", "/boot"]);
    }

    #[cfg(windows)]
    #[test]
    fn keeps_distinct_windows_volumes_with_matching_names() {
        let out = dedupe_disks(vec![disk("Data", "C:\\", 1000), disk("Data", "D:\\", 2000)]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn used_space_never_underflows() {
        let d = DiskInfo {
            available: 10,
            total: 5,
            ..disk("x", "/", 5)
        };
        assert_eq!(d.used(), 0);
    }
}
