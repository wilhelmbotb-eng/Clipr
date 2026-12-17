//! Resource numbers for the dashboard: CPU / RAM of Clipr's own processes, GPU load, free disk.
//! The sampler is kept alive between polls because CPU usage is a delta between two refreshes.

use serde::Serialize;
use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

#[derive(Serialize, Clone, Debug, Default)]
pub struct Telemetry {
    pub cpu_total: f32,
    /// CPU used by the Clipr tray + ffmpeg, as % of the whole machine.
    pub clipr_cpu: f32,
    pub clipr_mem_mb: f32,
    pub disk_free_gb: f32,
    pub disk_total_gb: f32,
    /// NVIDIA only (via nvidia-smi). None on other GPUs.
    pub gpu: Option<u32>,
    pub gpu_encoder: Option<u32>,
}

pub struct Sampler {
    sys: System,
    gpu: Option<(Instant, Option<(u32, u32)>)>,
}

fn nvidia_smi() -> Option<(u32, u32)> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args(["--query-gpu=utilization.gpu,utilization.encoder", "--format=csv,noheader,nounits"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let out = crate::sys::hide(&mut cmd).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_nvidia_smi(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_nvidia_smi(s: &str) -> Option<(u32, u32)> {
    let line = s.lines().next()?;
    let mut it = line.split(',').map(|x| x.trim().parse::<u32>());
    Some((it.next()?.ok()?, it.next()?.ok()?))
}

impl Sampler {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        Self { sys, gpu: None }
    }

    pub fn pid_alive(&mut self, pid: u32) -> bool {
        let p = Pid::from_u32(pid);
        self.sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
        self.sys.process(p).is_some()
    }

    pub fn sample(&mut self, pids: &[u32], dir: &Path) -> Telemetry {
        self.sys.refresh_cpu_usage();
        let pids: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
        self.sys.refresh_processes(ProcessesToUpdate::Some(&pids), true);
        let cores = self.sys.cpus().len().max(1) as f32;
        let (mut cpu, mut mem) = (0.0f32, 0u64);
        for p in &pids {
            if let Some(proc_) = self.sys.process(*p) {
                cpu += proc_.cpu_usage();
                mem += proc_.memory();
            }
        }

        // Free space on the drive that holds the clips folder.
        let mut probe = dir.to_path_buf();
        while !probe.exists() && probe.pop() {}
        let probe = probe.canonicalize().unwrap_or(probe);
        let disks = Disks::new_with_refreshed_list();
        let best = disks
            .iter()
            .filter(|d| probe.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len());
        let gb = |b: u64| b as f32 / 1_073_741_824.0;

        // nvidia-smi costs a process spawn, so ask at most every 4 s.
        let stale = self.gpu.as_ref().map_or(true, |(t, _)| t.elapsed() > Duration::from_secs(4));
        if stale {
            self.gpu = Some((Instant::now(), nvidia_smi()));
        }
        let gpu = self.gpu.as_ref().and_then(|(_, g)| *g);

        Telemetry {
            cpu_total: self.sys.global_cpu_usage(),
            clipr_cpu: cpu / cores,
            clipr_mem_mb: mem as f32 / 1_048_576.0,
            disk_free_gb: best.map_or(0.0, |d| gb(d.available_space())),
            disk_total_gb: best.map_or(0.0, |d| gb(d.total_space())),
            gpu: gpu.map(|g| g.0),
            gpu_encoder: gpu.map(|g| g.1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_smi() {
        assert_eq!(parse_nvidia_smi("37, 12\n"), Some((37, 12)));
        assert_eq!(parse_nvidia_smi("N/A, N/A"), None);
    }

    #[test]
    fn samples_own_process() {
        let mut s = Sampler::new();
        let me = std::process::id();
        assert!(s.pid_alive(me));
        std::thread::sleep(Duration::from_millis(300));
        let t = s.sample(&[me], &std::env::temp_dir());
        assert!(t.clipr_mem_mb > 0.5, "memory {}", t.clipr_mem_mb);
        assert!(t.disk_total_gb > 0.0);
    }
}
