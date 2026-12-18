// crates/audiolib-remote/src/style/device.rs
//! Client-only provider selection. Installation is always an explicit, separate operation.
use super::{Encoder, Runtime, alive, cuda_pack, fail, install};
use audiolib_core::{Error, Result};
use std::{fs, path::Path, sync::atomic::AtomicBool};

/// The preference belongs to this model pack and is independent of library choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Prefer a local CUDA provider. Fall back to CPU when unavailable.
    #[default]
    Auto,
    /// Require successful GPU inference.
    Cuda,
    /// Skip all GPU initialization.
    Cpu,
}
impl Mode {
    /// Parse the same values as AUDIOLIB_STYLE_DEVICE.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "cpu" => Ok(Self::Cpu),
            "cuda" => Ok(Self::Cuda),
            "auto" => Ok(Self::Auto),
            _ => Err(fail("Choose auto, cuda or cpu / 请选择自动、CUDA 或 CPU")),
        }
    }
    /// Read a process override or the durable preference. Missing preferences keep legacy Auto.
    pub fn current() -> Result<Self> {
        if let Some(v) = std::env::var_os("AUDIOLIB_STYLE_DEVICE") {
            return Self::parse(&v.to_string_lossy());
        }
        Self::read(&install::directory()?)
    }
    fn read(root: &Path) -> Result<Self> {
        match fs::read(root.join("device.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(fail),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::Auto),
            Err(e) => Err(e.into()),
        }
    }
    fn save(self, root: &Path) -> Result<()> {
        let tmp = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(tmp.as_file(), &self).map_err(fail)?;
        tmp.as_file().sync_all()?;
        tmp.persist(root.join("device.json")).map_err(|e| e.error)?;
        Ok(())
    }
}

fn missing_pack() -> Error {
    fail("client model pack not configured / 请配置本机模型包")
}

fn base(root: &Path) -> Result<Runtime> {
    let config = fs::read(root.join("runtime.json")).map_err(|_| missing_pack())?;
    let cfg: Runtime = serde_json::from_slice(&config).map_err(fail)?;
    if !cfg.library.is_absolute()
        || !cfg.library.is_file()
        || [&cfg.cuda, &cfg.cudnn]
            .into_iter()
            .flatten()
            .any(|v| !v.is_absolute())
    {
        return Err(fail("use absolute local runtime paths"));
    }
    Ok(cfg)
}

fn native_cuda(cfg: &Runtime) -> bool {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        let Some(dir) = cfg.library.parent() else {
            return false;
        };
        let complete =
            |folder: &Path, names: &[&str]| names.iter().all(|name| folder.join(name).is_file());
        complete(
            dir,
            &[
                "onnxruntime_providers_cuda.dll",
                "onnxruntime_providers_shared.dll",
            ],
        ) && cfg
            .cuda
            .as_deref()
            .is_none_or(|p| complete(p, ort::ep::cuda::CUDA_DYLIBS))
            && cfg
                .cudnn
                .as_deref()
                .is_none_or(|p| complete(p, ort::ep::cuda::CUDNN_DYLIBS))
    }
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        cfg.cuda.is_some()
            || cfg.cudnn.is_some()
            || cfg
                .library
                .parent()
                .is_some_and(|p| p.join("libonnxruntime_providers_cuda.so").is_file())
    }
}

// Only follow explicitly configured runtime paths within this profile. No PATH searches,
// arbitrary sibling DLLs, reads from another profile or use of the old model itself.
fn available(root: &Path) -> Option<Runtime> {
    cuda_pack::installed(root)
        .or_else(|| base(root).ok().filter(native_cuda))
        .or_else(|| {
            if std::env::var_os("AUDIOLIB_STYLE_DIR").is_some() || audiolib_core::style::legacy() {
                return None;
            }
            let legacy = root.parent()?.join("style128");
            base(&legacy)
                .ok()
                .filter(native_cuda)
                .or_else(|| cuda_pack::installed(&legacy))
        })
}

/// Cheap file-only check, suitable for status probes. Verification requires real inference.
pub fn reusable() -> bool {
    install::directory()
        .ok()
        .and_then(|root| available(&root))
        .is_some()
}

pub(super) fn runtime(root: &Path, mode: Mode) -> Result<Runtime> {
    // A reusable CUDA runtime can predate the active model. Preserve Auto's DSP
    // fallback until that model is installed, without masking invalid weights.
    if !root.join("style128.onnx").try_exists()? {
        return Err(missing_pack());
    }
    if mode != Mode::Cpu
        && let Some(cfg) = available(root)
    {
        return Ok(cfg);
    }
    base(root)
}

/// A changed native library must be loaded before the next session in a fresh process.
pub struct Selection {
    /// True if another ONNX Runtime library is already loaded by this process.
    pub restart: bool,
    /// A recoverable problem during automatic setup. Explicit CUDA never falls back.
    pub warning: Option<String>,
    /// Backend selected after a probe, if a restart is unnecessary.
    pub backend: Option<&'static str>,
}

/// Apply an explicit device choice. Never fetch components from a status or query call.
pub fn apply(mode: Mode, cancel: &AtomicBool, progress: impl Fn(u64, u64)) -> Result<Selection> {
    let root = install::directory()?;
    alive(cancel)?;
    if std::env::var_os("AUDIOLIB_STYLE_DEVICE").is_some() && mode != Mode::current()? {
        return Err(fail(
            "AUDIOLIB_STYLE_DEVICE overrides this device / 环境变量已指定设备",
        ));
    }
    if !install::configured() {
        return Err(fail("client model pack not configured / 请先安装模型"));
    }
    let mut warning = None;
    if mode != Mode::Cpu && available(&root).is_none() {
        let download = mode == Mode::Cuda
            || (cfg!(all(target_os = "windows", target_arch = "x86_64"))
                && super::metrics::gpu().is_some());
        if download && let Err(e) = cuda_pack::deploy(&root, cancel, progress) {
            if mode == Mode::Cuda || matches!(e, Error::Cancelled) {
                return Err(e);
            }
            warning = Some(e.to_string());
        }
    }
    alive(cancel)?;
    let cfg = runtime(&root, mode)?;
    let restart = Encoder::needs_restart(&cfg, mode);
    let backend = if restart {
        None
    } else {
        let encoder = Encoder::verify_for(mode)?;
        if encoder.fallback().is_some() && warning.is_none() {
            warning = encoder.fallback().map(str::to_owned);
        }
        Some(encoder.backend())
    };
    alive(cancel)?;
    mode.save(&root)?;
    Ok(Selection {
        restart,
        warning,
        backend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_alone_does_not_enable_style() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let library = root.join("runtime.dll");
        fs::write(&library, b"fixture").unwrap();
        fs::write(
            root.join("runtime.json"),
            serde_json::json!({"library":library}).to_string(),
        )
        .unwrap();
        assert!(base(root).is_ok());
        assert!(matches!(
            runtime(root, Mode::Auto),
            Err(Error::Validation(msg)) if msg.contains("client model pack not configured")
        ));
    }

    #[test]
    fn device_is_atomic_and_per_pack() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        for mode in [Mode::Cpu, Mode::Cuda, Mode::Auto] {
            mode.save(a.path()).unwrap();
            assert_eq!(Mode::read(a.path()).unwrap(), mode);
            assert_eq!(Mode::read(b.path()).unwrap(), Mode::Auto);
        }
        fs::write(a.path().join("device.json"), b"invalid").unwrap();
        assert!(Mode::read(a.path()).is_err());
        assert!(Mode::parse("gpu").is_err());
    }
}
