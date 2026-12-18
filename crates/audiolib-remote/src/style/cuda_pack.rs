// crates/audiolib-remote/src/style/cuda_pack.rs
//! Opt-in Windows x64 CUDA 12 / cuDNN 9 deployment. No Python or global PATH changes.
use super::{Runtime, alive, fail, install};
use audiolib_core::Result;
use ring::digest;
use std::{
    fs,
    io::{Read, Seek, Write},
    path::Path,
    sync::atomic::AtomicBool,
    time::Duration,
};

struct Package {
    url: &'static str,
    bytes: u64,
    sha: &'static str,
    // Only these exact members of digest-pinned wheels become files.
    files: &'static [(&'static str, &'static str)],
}

const PACKAGES: &[Package] = &[
    Package {
        url: "https://files.pythonhosted.org/packages/70/61/7d7b3c70186fb651d0fbd35b01dbfc8e755f69fd58f817f3d0f642df20c3/nvidia_cublas_cu12-12.8.4.1-py3-none-win_amd64.whl",
        bytes: 567544208,
        sha: "47e9b82132fa8d2b4944e708049229601448aaad7e6f296f630f2d1a32de35af",
        files: &[
            ("nvidia/cublas/bin/cublasLt64_12.dll", "cublasLt64_12.dll"),
            ("nvidia/cublas/bin/cublas64_12.dll", "cublas64_12.dll"),
            (
                "nvidia_cublas_cu12-12.8.4.1.dist-info/License.txt",
                "cublas-License.txt",
            ),
        ],
    },
    Package {
        url: "https://files.pythonhosted.org/packages/30/a5/a515b7600ad361ea14bfa13fb4d6687abf500adc270f19e89849c0590492/nvidia_cuda_runtime_cu12-12.8.90-py3-none-win_amd64.whl",
        bytes: 944318,
        sha: "c0c6027f01505bfed6c3b21ec546f69c687689aad5f1a377554bc6ca4aa993a8",
        files: &[
            ("nvidia/cuda_runtime/bin/cudart64_12.dll", "cudart64_12.dll"),
            (
                "nvidia_cuda_runtime_cu12-12.8.90.dist-info/License.txt",
                "cuda_runtime-License.txt",
            ),
        ],
    },
    Package {
        url: "https://files.pythonhosted.org/packages/3d/90/0bd6e586701b3a890fd38aa71c387dab4883d619d6e5ad912ccbd05bfd67/nvidia_cudnn_cu12-9.10.2.21-py3-none-win_amd64.whl",
        bytes: 692992268,
        sha: "c6288de7d63e6cf62988f0923f96dc339cea362decb1bf5b3141883392a7d65e",
        files: &[
            ("nvidia/cudnn/bin/cudnn64_9.dll", "cudnn64_9.dll"),
            (
                "nvidia/cudnn/bin/cudnn_graph64_9.dll",
                "cudnn_graph64_9.dll",
            ),
            ("nvidia/cudnn/bin/cudnn_ops64_9.dll", "cudnn_ops64_9.dll"),
            (
                "nvidia/cudnn/bin/cudnn_heuristic64_9.dll",
                "cudnn_heuristic64_9.dll",
            ),
            ("nvidia/cudnn/bin/cudnn_adv64_9.dll", "cudnn_adv64_9.dll"),
            ("nvidia/cudnn/bin/cudnn_cnn64_9.dll", "cudnn_cnn64_9.dll"),
            (
                "nvidia/cudnn/bin/cudnn_engines_precompiled64_9.dll",
                "cudnn_engines_precompiled64_9.dll",
            ),
            (
                "nvidia/cudnn/bin/cudnn_engines_runtime_compiled64_9.dll",
                "cudnn_engines_runtime_compiled64_9.dll",
            ),
            (
                "nvidia_cudnn_cu12-9.10.2.21.dist-info/licenses/License.txt",
                "cudnn-License.txt",
            ),
        ],
    },
    Package {
        url: "https://files.pythonhosted.org/packages/7d/ec/ce1629f1e478bb5ccd208986b5f9e0316a78538dd6ab1d0484f012f8e2a1/nvidia_cufft_cu12-11.3.3.83-py3-none-win_amd64.whl",
        bytes: 192216559,
        sha: "7a64a98ef2a7c47f905aaf8931b69a3a43f27c55530c698bb2ed7c75c0b42cb7",
        files: &[
            ("nvidia/cufft/bin/cufft64_11.dll", "cufft64_11.dll"),
            (
                "nvidia_cufft_cu12-11.3.3.83.dist-info/License.txt",
                "cufft-License.txt",
            ),
        ],
    },
    Package {
        url: "https://files.pythonhosted.org/packages/a4/e4/9b378a5466ea0bed65e5beb8e09254973c580a6522810a38afbcc45e5105/onnxruntime_gpu-1.26.0-cp312-cp312-win_amd64.whl",
        bytes: 226548963,
        sha: "5f49c44689894650990e4c8a857d2edafc276fbd79bba57ceb224bd18d25d491",
        files: &[
            ("onnxruntime/capi/onnxruntime.dll", "onnxruntime.dll"),
            (
                "onnxruntime/capi/onnxruntime_providers_shared.dll",
                "onnxruntime_providers_shared.dll",
            ),
            (
                "onnxruntime/capi/onnxruntime_providers_cuda.dll",
                "onnxruntime_providers_cuda.dll",
            ),
            ("onnxruntime/LICENSE", "LICENSE"),
            ("onnxruntime/ThirdPartyNotices.txt", "ThirdPartyNotices.txt"),
            ("onnxruntime/Privacy.md", "Privacy.md"),
        ],
    },
];
const FOLDER: &str = "cuda12-ort-1.26.0";

pub(super) fn installed(root: &Path) -> Option<Runtime> {
    let dir = root.join(FOLDER);
    if !dir.is_dir()
        || !PACKAGES
            .iter()
            .flat_map(|p| p.files)
            .all(|(_, file)| dir.join(file).is_file())
    {
        return None;
    }
    Some(Runtime {
        library: dir.join("onnxruntime.dll"),
        cuda: Some(dir.clone()),
        cudnn: Some(dir),
    })
}

fn copy_checked(
    mut source: impl Read,
    mut out: impl Write,
    size: u64,
    cancel: &AtomicBool,
    mut tick: impl FnMut(u64),
) -> Result<String> {
    let mut digest = digest::Context::new(&digest::SHA256);
    let mut buf = vec![0u8; 256 * 1024];
    let mut n = 0;
    loop {
        alive(cancel)?;
        let count = source.read(&mut buf)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > size {
            return Err(fail("CUDA file exceeds expected size"));
        }
        digest.update(&buf[..count]);
        out.write_all(&buf[..count])?;
        tick(n);
    }
    if n != size {
        return Err(fail("Incomplete CUDA file / GPU 文件不完整"));
    }
    Ok(install::hex_digest(digest.finish()))
}

fn fetch(pkg: &Package, stage: &Path, cancel: &AtomicBool, tick: impl FnMut(u64)) -> Result<()> {
    alive(cancel)?;
    let mut response = crate::client::agent(Duration::from_secs(30), Duration::from_secs(1800))
        .get(pkg.url)
        .call()
        .map_err(|_| fail("GPU download failed / GPU 组件下载失败"))?;
    if response.status() != 200 {
        return Err(fail(format!("GPU download HTTP {}", response.status())));
    }
    // At most one compressed wheel on disk. Never run a wheel's code or extract untrusted paths.
    let mut tmp = tempfile::tempfile_in(stage)?;
    let sha = copy_checked(
        response.body_mut().as_reader(),
        &mut tmp,
        pkg.bytes,
        cancel,
        tick,
    )?;
    if sha != pkg.sha {
        return Err(fail("GPU package SHA-256 mismatch / GPU 组件校验失败"));
    }
    tmp.rewind()?;
    let mut zip = zip::ZipArchive::new(tmp).map_err(fail)?;
    for &(source, name) in pkg.files {
        alive(cancel)?;
        let mut entry = zip.by_name(source).map_err(fail)?;
        let size = entry.size();
        if !entry.is_file() || size == 0 || size > 800 * 1024 * 1024 {
            return Err(fail("Invalid CUDA archive member"));
        }
        let mut out = fs::File::create_new(stage.join(name))?;
        copy_checked(&mut entry, &mut out, size, cancel, |_| {})?;
        out.sync_all()?;
    }
    Ok(())
}

pub(super) fn deploy(root: &Path, cancel: &AtomicBool, progress: impl Fn(u64, u64)) -> Result<()> {
    if !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return Err(fail(
            "CUDA auto-install requires Windows x64 / 自动安装 CUDA 仅支持 Windows x64",
        ));
    }
    let dest = root.join(FOLDER);
    if dest.try_exists()? {
        return Err(fail(
            "Incomplete GPU runtime preserved / 已保留不完整的 GPU 目录，请检查后重试",
        ));
    }
    let total = PACKAGES.iter().map(|p| p.bytes).sum();
    let stage = tempfile::Builder::new().prefix(".cuda-").tempdir_in(root)?;
    let mut offset = 0;
    for package in PACKAGES {
        fetch(package, stage.path(), cancel, |n| {
            progress(offset + n, total)
        })?;
        offset += package.bytes;
    }
    alive(cancel)?;
    if dest.try_exists()? {
        return Err(fail("GPU installation directory changed"));
    }
    fs::rename(stage.path(), dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_size_and_cancels_before_commit() {
        let flag = AtomicBool::new(false);
        let mut data = Vec::new();
        let sha = copy_checked(&b"abc"[..], &mut data, 3, &flag, |_| {}).unwrap();
        assert_eq!(
            sha,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        for n in [2, 4] {
            assert!(copy_checked(&b"abc"[..], std::io::sink(), n, &flag, |_| {}).is_err());
        }
        assert!(matches!(
            copy_checked(&b"abc"[..], std::io::sink(), 3, &true.into(), |_| {}),
            Err(audiolib_core::Error::Cancelled)
        ));
    }
}
