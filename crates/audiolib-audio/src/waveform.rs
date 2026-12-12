// crates/audiolib-audio/src/waveform.rs
use crate::decoder::Decoder;
use crate::spectral::{SpectralAnalyzer, spectral_color};
use audiolib_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::UNIX_EPOCH,
};

const MAX_CACHE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CACHE_FILES: usize = 2_000;
const MAX_CACHE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

/// Deterministic 64-bit FNV-1a hasher for persistent disk cache filenames.
struct Fnv1a64(u64);

impl Fnv1a64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;

    fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_u128(&mut self, value: u128) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn finish(self) -> u64 {
        self.0
    }
}

/// Waveform algorithm/cache version; part of every cache key (and of the server's
/// waveform ETag), so a change invalidates cached peaks everywhere.
// Version 4 subtracts broadband energy and fades non-tonal peaks to black.
// Earlier concentration values and precomputed gray-noise colors are stale.
pub const CACHE_VERSION: u32 = 4;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WaveformRequest {
    pub samples_per_pixel: u32,
    pub start_frame: u64,
    pub end_frame: Option<u64>,
    pub include_colors: bool,
}
impl Default for WaveformRequest {
    fn default() -> Self {
        Self {
            samples_per_pixel: 512,
            start_frame: 0,
            end_frame: None,
            include_colors: true,
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WaveformPeak {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
    pub color: Option<[u8; 3]>,
    /// Dominant source frequency, independent of audition Pitch and Rate.
    #[serde(default)]
    pub dominant_hz: f32,
    /// Dominant tonal energy after broadband-floor subtraction (0 = noise, 1 = tone).
    #[serde(default)]
    pub tonality: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WaveformData {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub samples_per_pixel: u32,
    pub peaks: Vec<Vec<WaveformPeak>>,
}
#[derive(Serialize, Deserialize)]
struct Cache {
    version: u32,
    fingerprint: u64,
    waveform: WaveformData,
}

/// Stream per-channel peaks, retaining the final incomplete bucket and no full-file PCM.
pub fn waveform(path: &Path, request: WaveformRequest) -> Result<WaveformData> {
    waveform_with_cancel(path, request, &AtomicBool::new(false))
}
/// Cancellable variant for a latest-selection Waveform worker.
pub fn waveform_with_cancel(
    path: &Path,
    request: WaveformRequest,
    cancel: &AtomicBool,
) -> Result<WaveformData> {
    waveform_with_read_buffer(path, request, cancel, 0)
}
/// [`waveform_with_cancel`] reading a plain file through a `read_buffer`-byte buffer
/// (0 = unbuffered), for whole-file passes over slow network storage. The output is
/// identical to the unbuffered path.
pub fn waveform_with_read_buffer(
    path: &Path,
    request: WaveformRequest,
    cancel: &AtomicBool,
    read_buffer: usize,
) -> Result<WaveformData> {
    if request.samples_per_pixel == 0 {
        return Err(Error::Validation(
            "Waveform samples_per_pixel must be positive".into(),
        ));
    }
    waveform_from_decoder(
        Decoder::open_with_read_buffer(path, read_buffer)?,
        request,
        cancel,
    )
}
/// Decode a bounded Waveform from a single opened file. Returns the peaks and full
/// source frame count from that handle, including when its path is replaced.
pub fn waveform_file_range(
    file: fs::File,
    start: u64,
    end: Option<u64>,
    buckets: u32,
    colors: bool,
    cancel: &AtomicBool,
) -> Result<(WaveformData, u64)> {
    let (decoder, request, total) = range_decoder(file, start, end, buckets, colors)?;
    Ok((waveform_from_decoder(decoder, request, cancel)?, total))
}

/// Measure the exact interval in a single decode pass. This never reads a peak cache.
pub fn waveform_file_range_measured(
    file: fs::File,
    start: u64,
    end: Option<u64>,
    buckets: u32,
    colors: bool,
    cancel: &AtomicBool,
) -> Result<(WaveformData, u64, crate::measure::Measurements)> {
    let (decoder, request, total) = range_decoder(file, start, end, buckets, colors)?;
    let m = &decoder.info.metadata;
    let frames = request.end_frame.unwrap_or(total) - start;
    if frames > u64::from(m.sample_rate) * 86400 {
        return Err(Error::Validation(
            "Narrow the measurement interval to 24 hours".into(),
        ));
    }
    let mut meter = crate::measure::Meter::new(m.sample_rate, m.channels, frames);
    let data = waveform_observed(decoder, request, cancel, |frame| meter.push(frame))?;
    Ok((data, total, meter.finish()))
}

fn range_decoder(
    mut file: fs::File,
    start: u64,
    end: Option<u64>,
    buckets: u32,
    colors: bool,
) -> Result<(Decoder, WaveformRequest, u64)> {
    use std::io::Seek;
    file.rewind()?;
    let length = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, length, false, false)?;
    let total = info.metadata.frames;
    let end = end.unwrap_or(total).min(total);
    if buckets == 0 {
        return Err(Error::Validation(
            "Waveform buckets must be positive".into(),
        ));
    }
    if start >= end {
        return Err(Error::Validation(format!(
            "The frame range {start}..{end} is empty for a file of {total} frames"
        )));
    }
    let request = WaveformRequest {
        samples_per_pixel: u32::try_from((end - start).div_ceil(u64::from(buckets)))
            .unwrap_or(u32::MAX),
        start_frame: start,
        end_frame: Some(end),
        include_colors: colors,
    };
    let decoder = Decoder::open_local_file(file, info)?;
    Ok((decoder, request, total))
}

/// Whole-file summary of `buckets` columns (`samples_per_pixel = ceil(frames / buckets)`,
/// at least 1) from a single open: the frame count comes from the decoder's own header
/// parse, which stops at the `data` chunk, so trailing chunks (ID3, SMED, iXML, ...) are
/// never read. Identical to probing first and calling [`waveform_with_read_buffer`].
pub fn summary_waveform_with_read_buffer(
    path: &Path,
    buckets: u32,
    cancel: &AtomicBool,
    read_buffer: usize,
) -> Result<WaveformData> {
    let decoder = Decoder::open_with_read_buffer(path, read_buffer)?;
    let samples_per_pixel = u32::try_from(
        decoder
            .info
            .metadata
            .frames
            .div_ceil(u64::from(buckets.max(1))),
    )
    .unwrap_or(u32::MAX)
    .max(1);
    waveform_from_decoder(
        decoder,
        WaveformRequest {
            samples_per_pixel,
            start_frame: 0,
            end_frame: None,
            include_colors: false,
        },
        cancel,
    )
}
pub(crate) fn waveform_from_decoder(
    decoder: Decoder,
    request: WaveformRequest,
    cancel: &AtomicBool,
) -> Result<WaveformData> {
    waveform_observed(decoder, request, cancel, |_| {})
}
pub(crate) fn waveform_observed(
    mut decoder: Decoder,
    request: WaveformRequest,
    cancel: &AtomicBool,
    mut observe: impl FnMut(&[f32]),
) -> Result<WaveformData> {
    let metadata = decoder.info.metadata.clone();
    let end = request
        .end_frame
        .unwrap_or(metadata.frames)
        .min(metadata.frames);
    let start = request.start_frame.min(end);
    let frames = end - start;
    let bins = frames.div_ceil(u64::from(request.samples_per_pixel));
    if bins.saturating_mul(u64::from(metadata.channels)) > 4_000_000 {
        return Err(Error::Validation(
            "Waveform request exceeds 4 million peaks; increase samples_per_pixel".into(),
        ));
    }
    decoder.seek(start)?;
    let channels = usize::from(metadata.channels);
    let mut peaks = vec![Vec::with_capacity(bins as usize); channels];
    let mut min = vec![f32::INFINITY; channels];
    let mut max = vec![f32::NEG_INFINITY; channels];
    let mut sum = vec![0.0_f64; channels];
    let mut analyzer = request
        .include_colors
        .then(|| SpectralAnalyzer::new(metadata.sample_rate, channels));
    let mut features = if request.include_colors {
        vec![vec![FeatureAccumulator::default(); bins as usize]; channels]
    } else {
        Vec::new()
    };
    let mut processed = 0_u64;
    let mut count = 0_u32;
    let mut remaining = frames;
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let samples = decoder.read(remaining.min(4096) as usize)?;
        if samples.is_empty() {
            return Err(Error::Audio(
                "Unexpected end of WAV while computing Waveform".into(),
            ));
        }
        remaining -= (samples.len() / channels) as u64;
        for frame in samples.chunks_exact(channels) {
            observe(frame);
            for channel in 0..channels {
                let sample = frame[channel];
                min[channel] = min[channel].min(sample);
                max[channel] = max[channel].max(sample);
                sum[channel] += f64::from(sample) * f64::from(sample);
            }
            processed += 1;
            if let Some(analyzer) = &mut analyzer {
                analyzer.push(frame);
                collect_features(
                    analyzer,
                    processed,
                    request.samples_per_pixel,
                    &mut features,
                );
            }
            count += 1;
            if count == request.samples_per_pixel {
                flush(&mut peaks, &mut min, &mut max, &mut sum, count);
                count = 0;
            }
        }
    }
    if count > 0 {
        flush(&mut peaks, &mut min, &mut max, &mut sum, count);
    }
    if let Some(analyzer) = &mut analyzer {
        let zero = vec![0.0; channels];
        for _ in 0..analyzer.size() / 2 + analyzer.hop() {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            processed += 1;
            analyzer.push(&zero);
            collect_features(
                analyzer,
                processed,
                request.samples_per_pixel,
                &mut features,
            );
        }
        for (channel_peaks, channel_features) in peaks.iter_mut().zip(features) {
            let known: Vec<_> = channel_features
                .iter()
                .enumerate()
                .filter(|(_, value)| value.count > 0)
                .collect();
            let mut cursor = 0;
            for (index, peak) in channel_peaks.iter_mut().enumerate() {
                if known.is_empty() {
                    continue;
                }
                while cursor + 1 < known.len()
                    && known[cursor + 1].0.abs_diff(index) <= known[cursor].0.abs_diff(index)
                {
                    cursor += 1;
                }
                let (_, feature) = known[cursor];
                peak.dominant_hz = if feature.weight > 1e-12 {
                    (feature.log_hz / feature.weight).exp() as f32
                } else {
                    0.0
                };
                peak.tonality = feature.tonality / feature.count as f32;
                peak.color = Some(spectral_color(peak.dominant_hz, peak.tonality, 1.0, 0.38));
            }
        }
    }
    Ok(WaveformData {
        sample_rate: metadata.sample_rate,
        channels: metadata.channels,
        frames,
        samples_per_pixel: request.samples_per_pixel,
        peaks,
    })
}

#[derive(Clone, Copy, Default)]
struct FeatureAccumulator {
    log_hz: f64,
    weight: f64,
    tonality: f32,
    count: u32,
}

fn collect_features(
    analyzer: &mut SpectralAnalyzer,
    processed: u64,
    samples_per_pixel: u32,
    features: &mut [Vec<FeatureAccumulator>],
) {
    if !processed.is_multiple_of(analyzer.hop() as u64) || processed < analyzer.size() as u64 / 2 {
        return;
    }
    let index = ((processed - analyzer.size() as u64 / 2) / u64::from(samples_per_pixel)) as usize;
    for (channel, features) in features.iter_mut().enumerate() {
        if let Some(value) = features.get_mut(index) {
            let feature = analyzer.analyze(channel);
            // Random noise frequencies must not pull a brief tone's hue away
            // from its actual pitch when multiple windows share one pixel.
            let weight = f64::from(feature.tonality).powi(2);
            value.log_hz += f64::from(feature.frequency.max(1.0)).ln() * weight;
            value.weight += weight;
            value.tonality += feature.tonality;
            value.count += 1;
        }
    }
}

fn flush(
    peaks: &mut [Vec<WaveformPeak>],
    min: &mut [f32],
    max: &mut [f32],
    sum: &mut [f64],
    count: u32,
) {
    for channel in 0..peaks.len() {
        peaks[channel].push(WaveformPeak {
            min: min[channel],
            max: max[channel],
            rms: (sum[channel] / f64::from(count)).sqrt() as f32,
            ..Default::default()
        });
        min[channel] = f32::INFINITY;
        max[channel] = f32::NEG_INFINITY;
        sum[channel] = 0.0;
    }
}

/// Disk cache keyed by source identity/size/mtime, zoom request, and algorithm version.
pub fn cached_waveform(
    path: &Path,
    cache_dir: &Path,
    request: WaveformRequest,
) -> Result<WaveformData> {
    cached_waveform_with_cancel(path, cache_dir, request, &AtomicBool::new(false))
}
fn detail_fingerprint(
    canonical: &Path,
    metadata: &fs::Metadata,
    request: &WaveformRequest,
) -> Result<u64> {
    let canonical_bytes = canonical.as_os_str().as_encoded_bytes();
    let mut hasher = Fnv1a64::new();
    hasher.write_u64(canonical_bytes.len() as u64);
    hasher.write_bytes(canonical_bytes);
    hasher.write_u64(metadata.len());
    hasher.write_u128(
        metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    hasher.write_u32(CACHE_VERSION);
    hasher.write_u32(request.samples_per_pixel);
    hasher.write_u64(request.start_frame);
    match request.end_frame {
        Some(end) => {
            hasher.write_bytes(&[1]);
            hasher.write_u64(end);
        }
        None => hasher.write_bytes(&[0]),
    }
    hasher.write_bytes(&[u8::from(request.include_colors)]);
    Ok(hasher.finish())
}

/// Limit of resident columns in a whole-source detail.
pub const DETAIL_COLUMNS: usize = 128 * 1024;
/// Limit of resident peak pairs across all channels.
pub const DETAIL_PEAKS: usize = 512 * 1024;

/// Shared identity for the desktop resident detail and the agent's private-cache lookup.
pub fn detail_request(frames: u64, channels: u16) -> WaveformRequest {
    let columns = DETAIL_COLUMNS.min(DETAIL_PEAKS / usize::from(channels.max(1)));
    WaveformRequest {
        start_frame: 0,
        end_frame: Some(frames),
        samples_per_pixel: frames
            .div_ceil(columns as u64)
            .clamp(1, u64::from(u32::MAX)) as u32,
        include_colors: true,
    }
}

/// Read a complete, verified private detail without creating or migrating a cache.
/// The returned frame count is exact. Peak amplitude still has native quantization.
pub fn resident_detail(
    path: &Path,
    cache_dir: &Path,
    cancel: &AtomicBool,
) -> Result<crate::reapeaks::detail::Pair> {
    let meta = fs::metadata(path)?;
    let info = crate::wav::read_info(path)?.metadata;
    let req = detail_request(info.frames, info.channels);
    let key = detail_fingerprint(&path.canonicalize()?, &meta, &req)?;
    let file = cache_dir.join(format!("al-detail-{key:016x}.reapeaks"));
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    crate::reapeaks::detail::Pair::load(&file, &key.to_le_bytes())
}

/// Cancellable fingerprinted cache lookup/generation.
pub fn cached_waveform_with_cancel(
    path: &Path,
    cache_dir: &Path,
    request: WaveformRequest,
    cancel: &AtomicBool,
) -> Result<WaveformData> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let metadata = fs::metadata(path)?;
    let canonical = path.canonicalize()?;
    let fingerprint = detail_fingerprint(&canonical, &metadata, &request)?;
    let native = cache_dir.join(format!("al-detail-{fingerprint:016x}.reapeaks"));
    let legacy = cache_dir.join(format!("{fingerprint:016x}.json"));
    let binding = fingerprint.to_le_bytes();
    use crate::reapeaks::{Stamp, detail::Pair};
    let fits = |w: &WaveformData| {
        w.samples_per_pixel == request.samples_per_pixel
            && request
                .end_frame
                .is_none_or(|end| w.frames <= end.saturating_sub(request.start_frame))
    };
    if let Ok(pair) = Pair::load(&native, &binding)
        && let Ok(entry) = pair.decode(cancel)
        && entry.start == request.start_frame
        && fits(&entry.wave)
    {
        return Ok(entry.wave);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let info = crate::wav::read_info(path)?.metadata;
    let total = info.frames;
    let frames = request
        .end_frame
        .unwrap_or(total)
        .min(total)
        .saturating_sub(request.start_frame);
    // v4 fingerprints intentionally remain stable. Only upgrade a structurally valid
    // cache for this exact version and coverage. The old file remains usable by v1.2.
    let reusable = || -> Option<WaveformData> {
        let meta = fs::symlink_metadata(&legacy).ok()?;
        if !meta.is_file() || meta.len() > MAX_CACHE_FILE_BYTES {
            return None;
        }
        let file = fs::File::open(&legacy).ok()?;
        let cache: Cache =
            serde_json::from_reader(std::io::BufReader::new(file.take(MAX_CACHE_FILE_BYTES)))
                .ok()?;
        let w = cache.waveform;
        (cache.version == CACHE_VERSION
            && cache.fingerprint == fingerprint
            && fits(&w)
            && w.frames == frames
            && w.channels == info.channels
            && w.sample_rate == info.sample_rate
            && crate::reapeaks::valid_waveform(&w))
        .then_some(w)
    };
    let mut wave = match reusable() {
        Some(wave) => wave,
        None => waveform_with_cancel(path, request.clone(), cancel)?,
    };
    for p in wave.peaks.iter_mut().flatten() {
        if p.color.is_some() {
            p.color = Some(spectral_color(p.dominant_hz, p.tonality, 1., 0.38));
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let now = fs::metadata(path)?;
    if canonical != path.canonicalize()?
        || now.len() != metadata.len()
        || now.modified()? != metadata.modified()?
        || now.created().ok() != metadata.created().ok()
    {
        return Err(Error::Audio(
            "Source changed during Waveform generation".into(),
        ));
    }
    // A disabled/unwritable cache must not prevent playback or destroy the legacy file.
    if wave.frames > 0
        && let Ok(pair) = Pair::new(
            &wave,
            request.start_frame,
            total,
            Stamp::from_metadata(&metadata)?,
            cancel,
        )
        && !cancel.load(Ordering::Acquire)
        && pair.store(&native, &binding).is_ok()
    {
        prune_cache_dir(cache_dir, &native);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    Ok(wave)
}

/// Keep the list database, shared REAPER files and all unrelated files outside the budget.
fn prune_cache_dir(cache_dir: &Path, keep: &Path) {
    prune_to_limits(cache_dir, keep, MAX_CACHE_FILES, MAX_CACHE_TOTAL_BYTES);
}

fn prune_to_limits(cache_dir: &Path, keep: &Path, max_files: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let binary = name.starts_with("al-detail-") && name.ends_with(".reapeaks");
        let Some(stem) = (if binary {
            name.strip_prefix("al-detail-")
                .and_then(|s| s.strip_suffix(".reapeaks"))
        } else {
            name.strip_suffix(".json")
        }) else {
            continue;
        };
        if stem.len() != 16 || !stem.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(fingerprint) = u64::from_str_radix(stem, 16) else {
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mut len = meta.len();
        if binary {
            let Ok(extra) = fs::symlink_metadata(path.with_extension("almeta")) else {
                continue;
            };
            if !extra.is_file() {
                continue;
            }
            len = len.saturating_add(extra.len());
        }
        total_bytes = total_bytes.saturating_add(len);
        files.push((
            path,
            len,
            meta.modified().unwrap_or(UNIX_EPOCH),
            fingerprint,
            binary,
        ));
    }
    let mut count = files.len();
    if count <= max_files && total_bytes <= max_bytes {
        return;
    }
    files.sort_by_key(|item| item.2);
    for (path, len, _, id, binary) in files {
        if count <= max_files && total_bytes <= max_bytes {
            break;
        }
        if path == keep {
            continue;
        }
        let owned = if binary {
            crate::reapeaks::detail::Pair::load(&path, &id.to_le_bytes()).is_ok()
        } else {
            owns_cache_entry(&path, id)
        };
        if owned && fs::remove_file(&path).is_ok() {
            if binary {
                let _ = fs::remove_file(path.with_extension("almeta"));
            }
            count = count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn owns_cache_entry(path: &Path, fingerprint: u64) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut header = Vec::new();
    if file.take(96).read_to_end(&mut header).is_err() {
        return false;
    }
    let Some((version, fields)) = header
        .strip_prefix(br#"{"version":"#)
        .and_then(|rest| std::str::from_utf8(rest).ok())
        .and_then(|rest| rest.split_once(','))
    else {
        return false;
    };
    version
        .parse::<u32>()
        .is_ok_and(|v| (1..=CACHE_VERSION).contains(&v))
        && fields.starts_with(&format!(r#""fingerprint":{fingerprint},"waveform":{{"#))
}

#[cfg(test)]
mod eviction_tests {
    use super::*;

    #[test]
    fn evicts_only_owned_waveforms_and_retains_current_entry() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |id| dir.path().join(format!("{id:016x}.json"));
        for (id, version) in [
            (1, CACHE_VERSION),
            (2, CACHE_VERSION),
            (4, CACHE_VERSION - 1),
        ] {
            fs::write(
                entry(id),
                format!(r#"{{"version":{version},"fingerprint":{id},"waveform":{{}}}}"#),
            )
            .unwrap();
        }
        let settings = dir.path().join("settings.json");
        fs::write(&settings, "{}").unwrap();
        fs::write(entry(3), "unrelated file").unwrap();
        prune_to_limits(dir.path(), &entry(2), 0, 0);
        assert!(!entry(1).exists() && !entry(4).exists());
        assert!(entry(2).is_file() && entry(3).is_file() && settings.is_file());
    }
}
