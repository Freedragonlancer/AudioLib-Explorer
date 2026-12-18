// crates/audiolib-remote/src/style/install.rs
//! Client-only, opt-in deployment. Network input never specifies native paths or filenames.
use super::{Runtime, fail};
use audiolib_core::{
    Error, Result,
    style::{MODEL_BYTES, active_model, legacy},
};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

struct Package {
    url: &'static str,
    bytes: usize,
    sha: &'static str,
    library: &'static str,
}

/// Pinned public encoder. Legacy packs must be supplied locally or by their private mirror.
pub const MODEL_RELEASE: &str = "https://github.com/Freedragonlancer/AudioLib-Models/releases/download/style128-cc0-v1.0.0/style128.onnx";
type Response = ureq::http::Response<ureq::Body>;

// Only GitHub's fixed release endpoint may redirect. Signed CDN links are transient:
// never log them, forward server credentials, or follow a second Location.
fn asset_url(location: &str) -> Result<&str> {
    let invalid = || fail("Invalid GitHub asset redirect / 模型下载地址不受信任");
    let uri = location.parse::<ureq::http::Uri>().map_err(|_| invalid())?;
    if uri.scheme_str() != Some("https")
        || uri.authority().map(|a| a.as_str()) != Some("release-assets.githubusercontent.com")
        || !uri.path().starts_with("/github-production-release-asset/")
        || location.contains(['#', '\\'])
    {
        return Err(invalid());
    }
    Ok(location)
}

fn release_request(url: &str, cancel: &AtomicBool) -> Result<Option<Response>> {
    let agent = crate::client::agent(Duration::from_secs(25), Duration::from_secs(180));
    let mut next = url.to_owned();
    for hop in 0..=1 {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // A network outage can still be recovered via the user's bound LAN mirror.
        let Ok(response) = agent.get(&next).call() else {
            return Ok(None);
        };
        match response.status().as_u16() {
            200 => return Ok(Some(response)),
            301 | 302 | 303 | 307 | 308 if hop == 0 => {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| fail("Missing GitHub asset URL"))?;
                next = asset_url(location)?.to_owned();
            }
            403 | 404 | 408 | 429 | 500..=599 => return Ok(None),
            status => return Err(fail(format!("GitHub Release HTTP {status}"))),
        }
    }
    Err(fail("Too many GitHub redirects"))
}

// The PyPI wheels are ZIP containers. Only these pinned native files and notices
// are extracted. No Python interpreter or package installation is involved.
fn package() -> Result<Package> {
    let (url, bytes, sha, library) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => (
            "https://files.pythonhosted.org/packages/44/fc/026d0a7162b9c2153dac292baea9e027c42304dc1d9dc6f8ff5b4cfbaedd/onnxruntime-1.26.0-cp312-cp312-win_amd64.whl",
            13026427,
            "a26374dc7fbcaae593601086b242120e13f2310558df0991da6dd8b8fac00414",
            "onnxruntime.dll",
        ),
        ("macos", "aarch64") => (
            "https://files.pythonhosted.org/packages/81/b1/d111b1df656761f980d9e298a60039a9cb66036b1d039e777537743d0ac3/onnxruntime-1.26.0-cp312-cp312-macosx_14_0_arm64.whl",
            18016624,
            "05b028781b322ad74b57ce5b50aa5280bb1fe96ceec334628ade681e0b24c1ac",
            "libonnxruntime.1.26.0.dylib",
        ),
        ("linux", "x86_64") => (
            "https://files.pythonhosted.org/packages/7c/43/2a4e04f8dbeffad19bbcced4bcd4289bf478921518437404d6b92bdf213b/onnxruntime-1.26.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
            18185439,
            "9b6dd70599005bd1bf29779f04a91978b92b5e719c11a20068a8f8e535f725b6",
            "libonnxruntime.so.1.26.0",
        ),
        ("linux", "aarch64") => (
            "https://files.pythonhosted.org/packages/f6/a0/3f9d896a0385a36bd04345d6d0b802821a5782adde562e7e135f6bb71c73/onnxruntime-1.26.0-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl",
            16052692,
            "91f2bb870a4b9224eba0a6728c1fa7a9e552b8e59e1083c51fbbc3d013f2b5c0",
            "libonnxruntime.so.1.26.0",
        ),
        _ => {
            return Err(fail(
                "Use a manual runtime for this platform / 此平台请手动配置运行库",
            ));
        }
    };
    Ok(Package {
        url,
        bytes,
        sha,
        library,
    })
}

pub(super) fn directory() -> Result<PathBuf> {
    let base = match std::env::var_os("AUDIOLIB_STYLE_DIR") {
        Some(path) => PathBuf::from(path),
        None => audiolib_core::config::AppConfig::default_root()?.join(if legacy() {
            "style128"
        } else {
            "style128-cc0-v1"
        }),
    };
    if !base.is_absolute() {
        return Err(fail("Absolute model directory required"));
    }
    Ok(base)
}

/// Inspect configuration without loading any libraries or touching the network.
pub fn configured() -> bool {
    let Ok(root) = directory() else { return false };
    let Some(cfg) = fs::read(root.join("runtime.json"))
        .ok()
        .and_then(|s| serde_json::from_slice::<Runtime>(&s).ok())
    else {
        return false;
    };
    cfg.library.is_absolute()
        && cfg.library.is_file()
        && configured_model(&root.join("style128.onnx")).unwrap_or(false)
}

// The two encoders have exactly the same length. Stream verification on the deployment
// worker so an explicit directory containing the wrong generation cannot report Ready.
fn configured_model(path: &Path) -> std::io::Result<bool> {
    let mut file = fs::File::open(path)?.take(MODEL_BYTES as u64 + 1);
    let meta = file.get_ref().metadata()?;
    if !meta.is_file() || meta.len() != MODEL_BYTES as u64 {
        return Ok(false);
    }
    let mut sha = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    Ok(hex_digest(sha.finish()) == active_model())
}

pub(super) fn hex_digest(sha: ring::digest::Digest) -> String {
    sha.as_ref().iter().map(|v| format!("{v:02x}")).collect()
}

pub(super) fn verified(data: &[u8], bytes: usize, sha: &str) -> bool {
    data.len() == bytes && hex_digest(ring::digest::digest(&ring::digest::SHA256, data)) == sha
}

fn download(url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    let uri = url
        .parse::<ureq::http::Uri>()
        .map_err(|_| fail("Invalid download URL"))?;
    if uri.scheme_str() != Some("https")
        || uri.host().is_none()
        || uri.authority().is_some_and(|v| v.as_str().contains('@'))
    {
        return Err(fail("HTTPS model mirror required / 模型镜像须使用 HTTPS"));
    }
    // No AudioLib cookies or bearer token on the public transport, no redirects.
    let response = crate::client::agent(Duration::from_secs(25), Duration::from_secs(180))
        .get(url)
        .call()
        .map_err(|_| fail("Download failed / 下载失败，请检查网络或镜像"))?;
    if response.status() != 200 {
        return Err(fail(format!("Download HTTP {}", response.status())));
    }
    Ok(response)
}

fn read_checked(
    mut input: impl Read,
    bytes: usize,
    sha: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(bytes);
    let mut buf = vec![0u8; 128 * 1024];
    while data.len() <= bytes {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if n > bytes - data.len() {
            return Err(fail("Unexpected size / 下载内容超过预期大小"));
        }
        data.extend_from_slice(&buf[..n]);
        progress(data.len() as u64);
    }
    if !verified(&data, bytes, sha) {
        return Err(fail("Unexpected size or SHA-256 / 文件长度或校验值不匹配"));
    }
    Ok(data)
}

fn unpack(data: Vec<u8>, pkg: &Package, stage: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(fail)?;
    for file in [
        pkg.library,
        "LICENSE",
        "ThirdPartyNotices.txt",
        "Privacy.md",
    ] {
        let name = if file == pkg.library {
            format!("onnxruntime/capi/{file}")
        } else {
            format!("onnxruntime/{file}")
        };
        let mut raw = archive.by_name(&name).map_err(fail)?;
        if !raw.is_file() || raw.size() == 0 || raw.size() > 64 * 1024 * 1024 {
            return Err(fail("Unexpected runtime member"));
        }
        let mut dest = fs::File::create_new(stage.join(file))?;
        std::io::copy(&mut raw, &mut dest)?;
        dest.sync_all()?;
    }
    Ok(())
}

/// A missing mirror is a source selection step, not a damaged installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    /// The configuration exists or has just been installed. Open the encoder to verify it.
    Ready,
    /// No configured model file, local distribution, or server mirror.
    ChooseSource,
}

/// Optionally stage a model next to the app or inside this profile, without sharing
/// settings, runtime configuration, credentials or library data between profiles.
fn local_distribution() -> Option<PathBuf> {
    let roots = [
        audiolib_core::config::AppConfig::default_root().ok(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf)),
    ];
    roots
        .into_iter()
        .flatten()
        .map(|root| root.join("models").join("style128.onnx"))
        .find(|p| p.is_absolute() && p.is_file())
}

fn server_model(
    server: Option<&crate::RemoteClient>,
) -> Result<Option<ureq::http::Response<ureq::Body>>> {
    let Some(server) = server else {
        return Ok(None);
    };
    match server.style_model_response() {
        Ok(response) => Ok(Some(response)),
        Err(crate::RemoteError::NotFound(_)) => Ok(None),
        Err(other) => Err(other.into()),
    }
}

fn public_model(cancel: &AtomicBool) -> Result<Option<Response>> {
    if legacy() {
        Ok(None)
    } else {
        release_request(MODEL_RELEASE, cancel)
    }
}

/// Install independently of the user's library. Resolve the authenticated mirror only
/// when the public release is unavailable. An integrity failure is always terminal.
pub fn install_auto(
    selected: Option<&Path>,
    link: Option<&str>,
    cancel: &AtomicBool,
    progress: impl Fn(u64, u64),
    mirror: impl FnOnce() -> Result<Option<crate::RemoteClient>>,
) -> Result<Setup> {
    install_with_source(selected, link, cancel, progress, || {
        if let Some(response) = public_model(cancel)? {
            return Ok(Some(response));
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        server_model(mirror()?.as_ref())
    })
}

/// Obtain the canonical encoder plus a CPU runtime. A supplied server explicitly
/// selects a private mirror. Never replace an existing pack.
pub fn install(
    server: Option<&crate::RemoteClient>,
    selected: Option<&Path>,
    cancel: &AtomicBool,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    match install_from(server, selected, None, cancel, progress)? {
        Setup::Ready => Ok(()),
        Setup::ChooseSource => Err(fail(
            "Model unavailable. Use --model-file or AUDIOLIB_STYLE_MODEL_URL / 模型暂不可用，请指定 --model-file 或配置 HTTPS 镜像",
        )),
    }
}

/// Use an explicit, one-off HTTPS link or file if supplied. Neither the URL nor
/// credentials are stored. A missing server mirror never disables local installation.
pub fn install_from(
    server: Option<&crate::RemoteClient>,
    selected: Option<&Path>,
    link: Option<&str>,
    cancel: &AtomicBool,
    progress: impl Fn(u64, u64),
) -> Result<Setup> {
    install_with_source(selected, link, cancel, progress, || match server {
        Some(_) => server_model(server),
        None => public_model(cancel),
    })
}

fn install_with_source(
    selected: Option<&Path>,
    link: Option<&str>,
    cancel: &AtomicBool,
    progress: impl Fn(u64, u64),
    automatic: impl FnOnce() -> Result<Option<Response>>,
) -> Result<Setup> {
    let root = directory()?;
    if configured() {
        return Ok(Setup::Ready);
    }
    if root.try_exists()? {
        return Err(fail(
            "Existing pack preserved. Check model version and runtime.json / 已保留原目录，请检查模型版本和 runtime.json",
        ));
    }
    let parent = root
        .parent()
        .ok_or_else(|| fail("Invalid deployment path"))?;
    let pkg = package()?;
    let total = (MODEL_BYTES + pkg.bytes) as u64;
    progress(0, total);
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let mut local = selected.map(Path::to_path_buf);
    let mut url = link.map(str::to_owned);
    if local.is_none() && url.is_none() {
        local = std::env::var_os("AUDIOLIB_STYLE_MODEL_FILE").map(PathBuf::from);
        url = std::env::var("AUDIOLIB_STYLE_MODEL_URL").ok();
        if local.is_none() && url.is_none() {
            local = local_distribution();
        }
    }
    let tick = |n| progress(n, total);
    let model = if let Some(file) = local.as_deref() {
        if !file.is_absolute() || !file.is_file() {
            return Err(fail("Invalid local ONNX model"));
        }
        read_checked(
            fs::File::open(file)?,
            MODEL_BYTES,
            active_model(),
            cancel,
            tick,
        )?
    } else {
        let mut response = match url.as_deref() {
            Some(MODEL_RELEASE) => release_request(MODEL_RELEASE, cancel)?,
            Some(url) => Some(download(url)?),
            None => automatic()?,
        };
        let Some(ref mut response) = response else {
            return Ok(Setup::ChooseSource);
        };
        read_checked(
            response.body_mut().as_reader(),
            MODEL_BYTES,
            active_model(),
            cancel,
            tick,
        )?
    };
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let tick = |n| progress(MODEL_BYTES as u64 + n, total);
    // An offline distribution can contain the exact platform wheel alongside
    // the ONNX. Never load an arbitrary neighboring DLL or runtime.json.
    let archive = std::env::var_os("AUDIOLIB_STYLE_RUNTIME_ARCHIVE")
        .map(PathBuf::from)
        .or_else(|| {
            local
                .as_deref()?
                .parent()
                .map(|p| p.join(pkg.url.rsplit('/').next().unwrap()))
                .filter(|p| p.is_file())
        });
    let runtime = if let Some(path) = archive {
        read_checked(fs::File::open(path)?, pkg.bytes, pkg.sha, cancel, tick)?
    } else {
        let mut response = download(pkg.url)?;
        read_checked(
            response.body_mut().as_reader(),
            pkg.bytes,
            pkg.sha,
            cancel,
            tick,
        )?
    };
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".style128-")
        .tempdir_in(parent)?;
    unpack(runtime, &pkg, stage.path())?;
    let write = |name: &str, bytes: &[u8]| -> Result<()> {
        let mut out = fs::File::create_new(stage.path().join(name))?;
        out.write_all(bytes)?;
        out.sync_all()?;
        Ok(())
    };
    write("style128.onnx", &model)?;
    let settings = serde_json::json!({"library":root.join(pkg.library)});
    write(
        "runtime.json",
        &serde_json::to_vec_pretty(&settings).map_err(fail)?,
    )?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if root.try_exists()? {
        return Err(fail("Installation directory changed"));
    }
    fs::rename(stage.path(), &root)?;
    Ok(Setup::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_deployment_only_accepts_the_github_release_cdn() {
        let url = "https://release-assets.githubusercontent.com/github-production-release-asset/123/uuid?sig=redacted";
        assert_eq!(asset_url(url).unwrap(), url);
        for invalid in [
            "http://release-assets.githubusercontent.com/github-production-release-asset/a",
            "https://release-assets.githubusercontent.com.example.org/github-production-release-asset/a",
            "https://evil@release-assets.githubusercontent.com/github-production-release-asset/a",
            "https://release-assets.githubusercontent.com:8443/github-production-release-asset/a",
            "https://release-assets.githubusercontent.com/other/a",
            "//release-assets.githubusercontent.com/github-production-release-asset/a",
        ] {
            assert!(asset_url(invalid).is_err());
        }
        assert!(matches!(
            release_request(MODEL_RELEASE, &AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
    }

    #[test]
    fn style_deployment_github_missing_falls_back_without_sending_auth() {
        use crate::test_server::{TestResponse, TestServer};
        let server = TestServer::start(|req| {
            assert!(
                req.header("authorization").is_none()
                    && req.header("x-audiolib-library-id").is_none()
            );
            if req.path == "/moved" {
                return TestResponse::bytes(302, vec![])
                    .with_header("Location", "https://example.invalid/asset");
            }
            TestResponse::json(404, "{}")
        });
        let cancel = AtomicBool::new(false);
        assert!(release_request(&server.url, &cancel).unwrap().is_none());
        assert!(release_request(&format!("{}/moved", server.url), &cancel).is_err());
    }

    #[test]
    #[ignore = "Live anonymous GitHub release download using a tiny public checksum fixture"]
    fn github_release_real_asset_redirect() {
        let response=release_request("https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.7.1/AudioLibExplorer-v1.7.1-win-x64-portable.zip.sha256",&AtomicBool::new(false)).unwrap().unwrap();
        let bytes = response.into_body().read_to_vec().unwrap();
        assert!(verified(
            &bytes,
            111,
            "bf6394c6b433402ef7a345cb60ec68780ed94c5f0aa9ac2602713ed7565a185e"
        ));
    }
    #[test]
    fn style_deployment_distinguishes_absent_mirror_from_auth_or_server_failure() {
        use crate::test_server::{TestResponse, TestServer};
        assert!(server_model(None).unwrap().is_none());
        for status in [404, 401, 403, 409, 503] {
            let server = TestServer::start(move |req| {
                assert_eq!(req.path, "/api/v1/timbre/style/model");
                assert_eq!(req.header("X-AudioLib-Library-Id"), Some("test-style"));
                TestResponse::json(status, "{}")
            });
            let client = crate::RemoteClient::new(&server.url, "")
                .unwrap()
                .with_library_id("test-style")
                .unwrap();
            let result = server_model(Some(&client));
            if status == 404 {
                assert!(result.unwrap().is_none())
            } else {
                assert!(result.is_err())
            }
        }
    }

    #[test]
    fn style_deployment_rejects_tampering_cancellation_and_insecure_sources() {
        let flag = AtomicBool::new(false);
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(
            read_checked(b"abc".as_slice(), 3, sha, &flag, |_| {}).unwrap(),
            b"abc"
        );
        assert!(read_checked(b"abd".as_slice(), 3, sha, &flag, |_| {}).is_err());
        assert!(read_checked(b"abcd".as_slice(), 3, sha, &flag, |_| {}).is_err());
        assert!(download("http://example.invalid/model").is_err());
        assert!(download("https://name:pass@example.invalid/model").is_err());
        flag.store(true, Ordering::Release);
        assert!(matches!(
            read_checked(b"abc".as_slice(), 3, sha, &flag, |_| {}),
            Err(Error::Cancelled)
        ));
    }
}
