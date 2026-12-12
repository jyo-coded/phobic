//! Hardware scan. Runs only after the user agrees, and nothing leaves the machine.
//!
//! GPUs come from the engine's own device list (`llama-server --list-devices`), because that is exactly what the
//! engine can use, with real free memory. Before the engine is installed, `nvidia-smi` is the fallback.
//! WMI's AdapterRAM is never used: it is 32-bit and caps just under 4 GB.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Gpu {
    /// Engine device id, e.g. "Vulkan1" (empty when it came from nvidia-smi)
    pub device: String,
    pub name: String,
    #[ts(type = "number")]
    pub vram_mb: u64,
    #[ts(type = "number")]
    pub free_mb: u64,
    /// Integrated GPUs share system RAM; they are listed but not preferred
    pub integrated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Hardware {
    pub os: String,
    pub cpu: String,
    #[ts(type = "number")]
    pub threads: usize,
    #[ts(type = "number")]
    pub ram_mb: u64,
    #[ts(type = "number")]
    pub ram_free_mb: u64,
    #[ts(type = "number")]
    pub disk_free_mb: u64,
    pub gpus: Vec<Gpu>,
}

impl Hardware {
    /// The discrete GPU with the most free memory, if any.
    pub fn best_gpu(&self) -> Option<&Gpu> {
        self.gpus.iter().filter(|g| !g.integrated).max_by_key(|g| g.free_mb)
    }
}

pub fn scan(engine_server: Option<&Path>, data_dir: &Path) -> Hardware {
    use sysinfo::{Disks, System};
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_cpu_all();
    let cpu = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);

    let disks = Disks::new_with_refreshed_list();
    let data = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let disk_free_mb = disks
        .list()
        .iter()
        .filter(|d| path_starts_with(&data, d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space() / 1_048_576)
        .unwrap_or(0);

    let mut gpus = engine_server.map(list_devices).unwrap_or_default();
    if gpus.is_empty() {
        gpus = nvidia_smi();
    }
    Hardware {
        os: format!("{} {}", std::env::consts::OS, System::os_version().unwrap_or_default()),
        cpu,
        threads,
        ram_mb: sys.total_memory() / 1_048_576,
        ram_free_mb: sys.available_memory() / 1_048_576,
        disk_free_mb,
        gpus,
    }
}

fn path_starts_with(path: &Path, prefix: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase().replace("\\\\?\\", "");
    let q = prefix.to_string_lossy().to_lowercase();
    p.starts_with(&q)
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes in the desktop app
    }
    cmd
}

/// Parses `llama-server --list-devices`, e.g. `  Vulkan1: NVIDIA GeForce RTX 3050 Laptop GPU (3962 MiB, 3359 MiB free)`.
pub fn parse_devices(text: &str) -> Vec<Gpu> {
    let re = regex::Regex::new(r"^\s*(\S+): (.+) \((\d+) MiB, (\d+) MiB free\)\s*$").unwrap();
    text.lines()
        .filter_map(|line| re.captures(line))
        .map(|c| {
            let name = c[2].to_string();
            let lower = name.to_lowercase();
            // AMD "Radeon(TM) Graphics" and Intel UHD/Iris are integrated parts sharing system RAM
            let integrated = lower.contains("radeon(tm) graphics")
                || lower.contains("intel(r) uhd")
                || lower.contains("iris")
                || lower == "amd radeon graphics";
            Gpu { device: c[1].to_string(), name, vram_mb: c[3].parse().unwrap_or(0), free_mb: c[4].parse().unwrap_or(0), integrated }
        })
        .collect()
}

fn list_devices(server: &Path) -> Vec<Gpu> {
    match hidden(Command::new(server).arg("--list-devices")).output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            parse_devices(&text)
        }
        Err(_) => Vec::new(),
    }
}

fn nvidia_smi() -> Vec<Gpu> {
    let out = hidden(Command::new("nvidia-smi").args(["--query-gpu=name,memory.total,memory.free", "--format=csv,noheader,nounits"]))
        .output();
    let Ok(out) = out else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let parts: Vec<_> = l.split(',').map(str::trim).collect();
            (parts.len() == 3).then(|| Gpu {
                device: String::new(),
                name: parts[0].to_string(),
                vram_mb: parts[1].parse().unwrap_or(0),
                free_mb: parts[2].parse().unwrap_or(0),
                integrated: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_device_list() {
        let text = "Available devices:\n  Vulkan0: AMD Radeon(TM) Graphics (8034 MiB, 7632 MiB free)\n  Vulkan1: NVIDIA GeForce RTX 3050 Laptop GPU (3962 MiB, 3359 MiB free)\n";
        let gpus = parse_devices(text);
        assert_eq!(gpus.len(), 2);
        assert!(gpus[0].integrated && !gpus[1].integrated);
        assert_eq!((gpus[1].device.as_str(), gpus[1].vram_mb, gpus[1].free_mb), ("Vulkan1", 3962, 3359));
        let hw = Hardware { os: String::new(), cpu: String::new(), threads: 1, ram_mb: 0, ram_free_mb: 0, disk_free_mb: 0, gpus };
        assert_eq!(hw.best_gpu().unwrap().device, "Vulkan1");
    }
}
