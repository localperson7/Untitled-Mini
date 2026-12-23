//! GPU telemetry without spawning processes:
//! NVIDIA through NVML (loaded at runtime), AMD through sysfs.

use std::fs;
use std::path::{Path, PathBuf};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};

#[derive(Debug, Clone, PartialEq)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: &'static str,
    pub util_pct: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub fan_pct: Option<u32>,
    pub clock_mhz: Option<u32>,
}

pub struct GpuProbe {
    nvml: Option<Nvml>,
    drm_root: PathBuf,
}

impl GpuProbe {
    pub fn new() -> Self {
        Self {
            nvml: Nvml::init().ok(),
            drm_root: PathBuf::from("/sys/class/drm"),
        }
    }

    pub fn read(&self) -> Vec<GpuInfo> {
        let mut gpus = self.nvml.as_ref().map(read_nvidia).unwrap_or_default();
        gpus.extend(read_amd_sysfs(&self.drm_root));
        gpus
    }
}

fn read_nvidia(nvml: &Nvml) -> Vec<GpuInfo> {
    let count = nvml.device_count().unwrap_or(0);
    (0..count)
        .filter_map(|i| nvml.device_by_index(i).ok())
        .map(|dev| {
            let mem = dev.memory_info().ok();
            GpuInfo {
                name: dev.name().unwrap_or_else(|_| "NVIDIA GPU".into()),
                vendor: "NVIDIA",
                util_pct: dev.utilization_rates().ok().map(|u| f64::from(u.gpu)),
                vram_used: mem.as_ref().map(|m| m.used),
                vram_total: mem.as_ref().map(|m| m.total),
                temp_c: dev
                    .temperature(TemperatureSensor::Gpu)
                    .ok()
                    .map(|t| t as f32),
                power_w: dev.power_usage().ok().map(|mw| mw as f32 / 1000.0),
                fan_pct: dev.fan_speed(0).ok(),
                clock_mhz: dev.clock_info(Clock::Graphics).ok(),
            }
        })
        .collect()
}

/// Reads AMD GPUs from `<root>/cardN/device`. `root` is injectable for tests.
pub fn read_amd_sysfs(root: &Path) -> Vec<GpuInfo> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut cards: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_card_node)
        })
        .collect();
    cards.sort();

    cards
        .iter()
        .filter_map(|card| {
            let dev = card.join("device");
            let vendor = read_trimmed(&dev.join("vendor"))?;
            if vendor != "0x1002" {
                return None;
            }
            let card_name = card.file_name()?.to_string_lossy().into_owned();
            let name = read_trimmed(&dev.join("product_name"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Radeon ({card_name})"));
            Some(GpuInfo {
                name,
                vendor: "AMD",
                util_pct: read_number(&dev.join("gpu_busy_percent")).map(|v| v as f64),
                vram_used: read_number(&dev.join("mem_info_vram_used")),
                vram_total: read_number(&dev.join("mem_info_vram_total")),
                temp_c: read_hwmon_temp(&dev.join("hwmon")),
                power_w: None,
                fan_pct: None,
                clock_mhz: None,
            })
        })
        .collect()
}

/// `card0`, `card12` — but not connector nodes like `card1-DP-1`.
fn is_card_node(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_number(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse().ok()
}

fn read_hwmon_temp(hwmon_dir: &Path) -> Option<f32> {
    fs::read_dir(hwmon_dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|e| read_number(&e.path().join("temp1_input")))
        .map(|milli| milli as f32 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn recognises_only_card_nodes() {
        assert!(is_card_node("card0"));
        assert!(is_card_node("card12"));
        assert!(!is_card_node("card1-DP-1"));
        assert!(!is_card_node("renderD128"));
        assert!(!is_card_node("card"));
    }

    #[test]
    fn reads_amd_card_and_skips_other_vendors() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(&root.join("card1/device/vendor"), "0x10de\n");
        let amd = root.join("card2/device");
        write(&amd.join("vendor"), "0x1002\n");
        write(&amd.join("gpu_busy_percent"), "17\n");
        write(&amd.join("mem_info_vram_used"), "1048576\n");
        write(&amd.join("mem_info_vram_total"), "2097152\n");
        write(&amd.join("hwmon/hwmon5/temp1_input"), "45500\n");
        write(&root.join("card2-DP-4/status"), "connected\n");

        let gpus = read_amd_sysfs(root);
        assert_eq!(gpus.len(), 1);
        let gpu = &gpus[0];
        assert_eq!(gpu.name, "Radeon (card2)");
        assert_eq!(gpu.util_pct, Some(17.0));
        assert_eq!(gpu.vram_used, Some(1_048_576));
        assert_eq!(gpu.vram_total, Some(2_097_152));
        assert_eq!(gpu.temp_c, Some(45.5));
    }

    #[test]
    fn missing_root_yields_no_gpus() {
        assert!(read_amd_sysfs(Path::new("/definitely/not/here")).is_empty());
    }
}
