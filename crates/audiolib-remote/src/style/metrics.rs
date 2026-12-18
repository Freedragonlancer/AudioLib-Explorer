// crates/audiolib-remote/src/style/metrics.rs
//! Client measurements only. Never attribute another worker's committed clips to this GPU.
use super::Work;
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Board totals, including other processes. NVIDIA WDDM may hide per-process usage.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Gpu {
    pub name: String,
    pub used_mib: u64,
    pub total_mib: u64,
}

fn parse_gpu(row: &str) -> Option<Gpu> {
    let mut parts = row.trim().rsplitn(3, ',');
    let total_mib = parts.next()?.trim().parse().ok()?;
    let used_mib = parts.next()?.trim().parse().ok()?;
    let name = parts.next()?.trim().to_owned();
    if name.is_empty() || used_mib > total_mib || total_mib == 0 {
        return None;
    }
    Some(Gpu {
        name,
        used_mib,
        total_mib,
    })
}

pub(super) fn gpu() -> Option<Gpu> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let path = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
            .join("System32/nvidia-smi.exe");
        if !path.is_absolute() {
            return None;
        }
        let mut cmd = Command::new(path);
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/nvidia-smi");
    let visible = std::env::var("CUDA_VISIBLE_DEVICES").unwrap_or_else(|_| "0".into());
    let id = visible.split(',').next()?.trim();
    if id.is_empty() || id == "-1" {
        return None;
    }
    let mut child = cmd
        .args([
            "--query-gpu=name,memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .arg(format!("--id={id}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > Duration::from_secs(2) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_gpu(std::str::from_utf8(&output.stdout).ok()?)
}

pub(super) struct Meter {
    start: Instant,
    base: u64,
    sample: Option<Instant>,
    probe: Option<std::thread::JoinHandle<Option<Gpu>>>,
}
impl Meter {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            base: 0,
            sample: None,
            probe: None,
        }
    }
    pub fn reset(&mut self, work: &mut Work) {
        self.start = Instant::now();
        self.base = work.processed;
        work.clips_per_second = 0.;
    }
    pub fn update(&mut self, work: &mut Work) {
        let dt = self.start.elapsed().as_secs_f64();
        if dt > 0.0 && work.processed > self.base {
            work.clips_per_second = (work.processed - self.base) as f64 / dt;
        }
        if dt >= 3.0 {
            self.base = work.processed;
            self.start = Instant::now();
        }
        if work.backend != "CUDA" {
            work.gpu = None;
            return;
        }
        if self.probe.as_ref().is_some_and(|h| h.is_finished()) {
            work.gpu = self.probe.take().and_then(|h| h.join().ok().flatten());
        }
        if self.sample.is_none() {
            work.gpu = gpu();
            self.sample = Some(Instant::now());
        } else if self.probe.is_none()
            && self
                .sample
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(4))
        {
            self.probe = std::thread::Builder::new()
                .name("style-vram".into())
                .spawn(gpu)
                .ok();
            self.sample = Some(Instant::now());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_valid_board_totals() {
        let gpu = parse_gpu("NVIDIA RTX, 123, 24576\r\n").unwrap();
        assert_eq!(gpu.used_mib, 123);
        assert_eq!(gpu.total_mib, 24576);
        for row in ["", "A, N/A, 32", "A, 33,32", "A,0,0"] {
            assert!(parse_gpu(row).is_none());
        }
    }
}
