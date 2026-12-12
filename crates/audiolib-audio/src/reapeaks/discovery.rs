// crates/audiolib-audio/src/reapeaks/discovery.rs
//! Bounded lookup of existing adjacent files or REAPER's configured SHA-1 tree.
//! Source paths are looked up directly. A cache root is never searched recursively.
use super::*;
use crate::{WaveformRequest, pcm_layout::SampleKind};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

/// Consult an explicit root first, then a caller-selected or platform REAPER profile.
/// Read just the two relevant keys, never copy project paths or any other preferences.
pub fn configured_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("AUDIOLIB_REAPER_CACHE") {
        let path = PathBuf::from(dir);
        return path.is_absolute().then_some(path);
    }
    let ini = std::env::var_os("AUDIOLIB_REAPER_INI")
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(windows) {
                Some(PathBuf::from(std::env::var_os("APPDATA")?).join("REAPER/reaper.ini"))
            } else if cfg!(target_os = "macos") {
                Some(
                    PathBuf::from(std::env::var_os("HOME")?)
                        .join("Library/Application Support/REAPER/reaper.ini"),
                )
            } else {
                Some(
                    std::env::var_os("XDG_CONFIG_HOME")
                        .map(PathBuf::from)
                        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?
                        .join("REAPER/reaper.ini"),
                )
            }
        })?;
    if !ini.is_absolute() || !ini.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    File::open(&ini)
        .ok()?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)
        .ok()?;
    profile_root(&String::from_utf8_lossy(&buf))
}

fn profile_root(ini: &str) -> Option<PathBuf> {
    let (mut enabled, mut inside, mut dir) = (false, false, None);
    for line in ini.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[REAPER]");
            continue;
        }
        if inside && let Some((key, v)) = line.split_once('=') {
            if key.eq_ignore_ascii_case("altpeaks") {
                enabled = v.trim() == "1"
            }
            if key.eq_ignore_ascii_case("altpeakspath") {
                dir = Some(PathBuf::from(v.trim()));
            }
        }
    }
    dir.filter(|d| enabled && d.is_absolute())
}

/// Adjacent cache. Preserve the source extension, including BWF.
pub fn adjacent(source: &Path) -> PathBuf {
    let mut path = source.as_os_str().to_owned();
    path.push(".reapeaks");
    path.into()
}

/// SHA-1 is used only as a filename for interoperability, never for source verification.
pub fn hashed(root: &Path, source: &Path) -> PathBuf {
    let s = source.to_string_lossy();
    let path = if cfg!(windows) {
        let normal = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let normal = normal
            .strip_prefix(r"UNC\")
            .map(|rest| format!(r"\\{rest}"))
            .unwrap_or_else(|| normal.to_owned());
        normal.replace('/', "\\")
    } else {
        s.to_string()
    };
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, path.to_lowercase().as_bytes());
    let mut hex = String::with_capacity(40);
    use std::fmt::Write;
    for v in hash.as_ref() {
        write!(&mut hex, "{v:02x}").unwrap();
    }
    root.join(&hex[..2]).join(format!("{hex}.reapeaks"))
}

fn candidates(path: &Path, root: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = vec![adjacent(path)];
    if let Some(file) = path.file_name()
        && let Some(parent) = path.parent()
    {
        paths.push(adjacent(&parent.join("peaks").join(file)));
    }
    if let Some(dir) = root {
        paths.push(hashed(dir, path));
        if let Ok(canonical) = path.canonicalize() {
            let resolved = hashed(dir, &canonical);
            if !paths.contains(&resolved) {
                paths.push(resolved);
            }
        }
    }
    paths
}

/// A cache linked by the original path and validated against its header hints.
/// Precision actions must verify the original audio independently.
pub struct Shared {
    /// Absolute path of the matched .reapeaks file.
    pub path: PathBuf,
    /// Source duration comes from the original's header, not padded cache coverage.
    pub frames: u64,
    /// Verified shape and native levels.
    pub header: Header,
    file: File,
    metadata: fs::Metadata,
}
impl Shared {
    /// Look up the specified source and only accept matching, complete main maps.
    pub fn find(source: &Path, root: Option<&Path>) -> Option<Self> {
        let path = std::path::absolute(source).ok()?;
        let mut original = None;
        for candidate in candidates(&path, root) {
            let Ok(meta) = fs::symlink_metadata(&candidate) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let Ok(mut file) = File::open(&candidate) else {
                continue;
            };
            let Ok(h) = Header::read(&mut file) else {
                continue;
            };
            let (stamp, info) = original.get_or_insert_with(|| {
                (
                    fs::metadata(&path)
                        .ok()
                        .and_then(|m| Stamp::from_metadata(&m).ok()),
                    crate::wav::read_info(&path).ok(),
                )
            });
            let info = &info.as_ref()?.metadata;
            if Some(h.stamp) != *stamp
                || info.channels != h.channels
                || info.sample_rate != h.sample_rate
                || info.frames.div_ceil(u64::from(h.stride())) != u64::from(h.levels[0].count)
            {
                continue;
            }
            return Some(Self {
                path: candidate,
                frames: info.frames,
                header: h,
                file,
                metadata: meta,
            });
        }
        None
    }

    /// Read measured peaks and verify the cache did not change during the operation.
    pub fn read(
        &mut self,
        start: u64,
        end: u64,
        buckets: u32,
        colors: bool,
        cancel: &AtomicBool,
    ) -> Result<Envelope> {
        if end > self.frames {
            return Err(Error::Validation("Range exceeds original".into()));
        }
        let mut result =
            self.header
                .envelope(&mut self.file, start, end, buckets, colors, cancel)?;
        result.wave.frames = result.wave.frames.min(self.frames - result.start);
        let after = fs::metadata(&self.path)?;
        if after.len() != self.metadata.len() || after.modified()? != self.metadata.modified()? {
            return Err(invalid("external cache changed"));
        }
        Ok(result)
    }
}

/// Publish one complete, standalone REAPER file. The caller chooses the location.
/// Never truncate an existing file (including a concurrent REAPER writer).
pub fn generate(
    source: &Path,
    target: &Path,
    peaks_per_second: u32,
    cancel: &AtomicBool,
) -> Result<()> {
    generate_with_loudness(source, target, peaks_per_second, false, cancel)
}

/// As [`generate`], with optional per-channel momentary and short-term K-weighted powers.
/// The 20 Hz and 1 Hz levels are computed from the same source handle as the peaks.
pub fn generate_with_loudness(
    source: &Path,
    target: &Path,
    peaks_per_second: u32,
    loudness: bool,
    cancel: &AtomicBool,
) -> Result<()> {
    check(cancel)?;
    if !(1..=4000).contains(&peaks_per_second)
        || !target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("reapeaks"))
    {
        return Err(Error::Validation(
            "Expected .reapeaks and 1..4000 peaks per second".into(),
        ));
    }
    let mut file = File::open(source)?;
    let meta = file.metadata()?;
    let info = crate::wav::read_info_reader(&mut file, meta.len(), false, false)?;
    let large = info
        .pcm_layout
        .is_some_and(|l| matches!(l.kind, SampleKind::Float));
    let frames = info.metadata.frames;
    let rate = info.metadata.sample_rate;
    let width = (rate / peaks_per_second).max(1);
    let channels = info.metadata.channels;
    let decoder = crate::decoder::Decoder::open_local_file(file, info)?;
    let request = WaveformRequest {
        samples_per_pixel: width,
        ..Default::default()
    };
    let mut extra = ExtraMaps::default();
    let wave = if loudness {
        if rate < 8000 || !rate.is_multiple_of(20) || width >= rate / 20 {
            return Err(Error::Validation(
                "Loudness maps require a rate >=8000 divisible by 20 and >20 peaks/s".into(),
            ));
        }
        let mut meter = crate::measure::Powers::new(rate, channels);
        let mut fine = Vec::new();
        let channels = usize::from(channels);
        let w = crate::waveform::waveform_observed(decoder, request, cancel, |frame| {
            if meter.push(frame) {
                fine.extend(meter.values().map(|v| [v[0] as f32, v[1] as f32]));
            }
        })?;
        // REAPER 7 holds the last complete 50 ms power through a partial
        // interval. Only a shorter-than-one-block recording needs zero padding.
        if fine.is_empty() && frames > 0 {
            meter.finish_block();
            fine.extend(meter.values().map(|v| [v[0] as f32, v[1] as f32]));
        } else if !frames.is_multiple_of(u64::from(rate / 20)) {
            fine.extend_from_within(fine.len() - channels..);
        }
        let coarse = average_seconds(&fine, channels);
        extra.loudness = vec![fine, coarse];
        w
    } else {
        crate::waveform::waveform_from_decoder(decoder, request, cancel)?
    };
    if wave.frames != frames {
        return Err(invalid("incomplete source"));
    }
    let bytes = encode_with_extras(&wave, Stamp::from_metadata(&meta)?, large, &extra, cancel)?;
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".alrp-")
        .tempfile_in(parent)?;
    use std::io::Write;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    let now = fs::metadata(source)?;
    if meta.len() != now.len()
        || meta.modified()? != now.modified()?
        || meta.created().ok() != now.created().ok()
    {
        return Err(invalid("source changed during generation"));
    }
    check(cancel)?;
    tmp.persist_noclobber(target)
        .map_err(|e| Error::Io(e.error))?;
    Ok(())
}

// Each 1 Hz entry averages twenty 50 ms powers independently per channel.
// An incomplete second does not contribute a separate 1 Hz entry.
fn average_seconds(fine: &[[f32; 2]], channels: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(fine.len() / 20);
    for second in fine.chunks_exact(20 * channels) {
        for channel in 0..channels {
            out.push(std::array::from_fn(|i| {
                let sum: f64 = second[channel..]
                    .iter()
                    .step_by(channels)
                    .map(|p| f64::from(p[i]))
                    .sum();
                (sum / 20.) as f32
            }));
        }
    }
    out
}
