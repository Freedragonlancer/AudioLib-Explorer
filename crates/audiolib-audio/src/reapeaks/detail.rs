// crates/audiolib-audio/src/reapeaks/detail.rs
//! AudioLib-only range, integrity and RMS companion. Never insert it into a ReaPeaks map.
use super::*;
use ring::digest::{Context, SHA256};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

/// Explicit negotiation keeps the existing JSON transport available to older clients.
pub const MEDIA_TYPE: &str = "application/vnd.audiolib.reapeaks-v1";
const MAGIC: &[u8; 8] = b"ALRP\x01\x00\x00\x00";
const FIXED: usize = 8 + 4 + 8 * 3;
const MAX_NATIVE: u64 = 128 * 1024 * 1024;
const MAX_METRICS: u64 = 17 * 1024 * 1024;

/// A bounded source view plus the source length from the same open handle.
#[derive(Debug)]
pub struct Detail {
    /// Peaks for the requested range, including RMS from the separate companion.
    pub wave: WaveformData,
    /// First frame included.
    pub start: u64,
    /// Full source frame count, even for partial responses.
    pub total: u64,
}
/// Transport and persistence share the same pair. Only the first member is a REAPER file.
pub struct Pair {
    native: Vec<u8>,
    metrics: Vec<u8>,
}

fn signature(binding: &[u8], metrics: &[u8], native: &[u8]) -> [u8; 32] {
    let mut ctx = Context::new(&SHA256);
    ctx.update(&(binding.len() as u64).to_le_bytes());
    ctx.update(binding);
    ctx.update(metrics);
    ctx.update(native);
    ctx.finish().as_ref().try_into().unwrap()
}
fn bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > max {
        return Err(invalid("unsafe cache entry"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err(invalid("cache changed during read"));
    }
    Ok(bytes)
}
fn publish(path: &Path, parts: &[&[u8]]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("missing cache parent"))?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::Builder::new().prefix(".alrp-").tempfile_in(dir)?;
    for p in parts {
        tmp.write_all(p)?;
    }
    tmp.persist(path).map_err(|e| Error::Io(e.error))?;
    Ok(())
}

impl Pair {
    /// Encode a versioned detail slice. Quantized sample peaks are never used for PCM analysis.
    pub fn new(
        w: &WaveformData,
        start: u64,
        total: u64,
        stamp: Stamp,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        if start >= total || w.frames > total - start {
            return Err(invalid("detail range"));
        }
        let large = w.peaks.iter().flatten().any(|p| p.min < -1. || p.max > 1.);
        let native = encode(w, stamp, large, cancel)?;
        let mut metrics = Vec::with_capacity(FIXED + w.peaks[0].len() * w.peaks.len() * 4);
        metrics.extend(MAGIC);
        metrics.extend((native.len() as u32).to_le_bytes());
        for n in [start, w.frames, total] {
            metrics.extend(n.to_le_bytes());
        }
        for p in w.peaks.iter().flatten() {
            metrics.extend(p.rms.to_le_bytes());
        }
        check(cancel)?;
        Ok(Self { native, metrics })
    }
    /// File size on disk, including both parts and the binding checksum.
    pub fn bytes(&self) -> u64 {
        (self.native.len() + self.metrics.len() + 32) as u64
    }
    /// A wire packet carries no filesystem paths, source names, or private cache keys.
    pub fn packet(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.bytes() as usize);
        bytes.extend(&self.metrics);
        bytes.extend(signature(&[], &self.metrics, &self.native));
        bytes.extend(&self.native);
        bytes
    }
    /// Verify all lengths and the payload digest before any Waveform allocations.
    pub fn from_packet(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < FIXED + 32 || !bytes.starts_with(MAGIC) {
            return Err(invalid("detail header"));
        }
        let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        if n as u64 > MAX_NATIVE || n > bytes.len() - FIXED - 32 {
            return Err(invalid("detail payload length"));
        }
        let (meta, native) = bytes.split_at(bytes.len() - n);
        if meta.len() as u64 > MAX_METRICS {
            return Err(invalid("detail metrics limit"));
        }
        Self::verify(&[], meta, native)
    }
    fn verify(key: &[u8], meta: &[u8], native: &[u8]) -> Result<Self> {
        if meta.len() < FIXED + 32
            || !meta.starts_with(MAGIC)
            || u32::from_le_bytes(meta[8..12].try_into().unwrap()) as usize != native.len()
        {
            return Err(invalid("detail framing"));
        }
        let (metrics, sum) = meta.split_at(meta.len() - 32);
        if signature(key, metrics, native) != sum {
            return Err(invalid("wrong identity or incomplete pair"));
        }
        Ok(Self {
            native: native.into(),
            metrics: metrics.into(),
        })
    }
    /// Commit the receipt last. Interrupted or interleaved writes become cache misses.
    pub fn store(&self, path: &Path, binding: &[u8]) -> Result<()> {
        let meta = path.with_extension("almeta");
        if path == meta || path.extension().is_none_or(|s| s != "reapeaks") {
            return Err(invalid("detail filename"));
        }
        let hash = signature(binding, &self.metrics, &self.native);
        publish(path, &[&self.native])?;
        publish(&meta, &[&self.metrics, &hash])
    }
    /// Only a complete, source-bound pair is reusable.
    pub fn load(path: &Path, binding: &[u8]) -> Result<Self> {
        let metrics = bounded(&path.with_extension("almeta"), MAX_METRICS)?;
        let native = bounded(path, MAX_NATIVE)?;
        Self::verify(binding, &metrics, &native)
    }
    /// Project an owned whole-source detail into native-aligned buckets. Merge
    /// companion RMS by energy, weighting the short last bucket by its frame count.
    pub fn project(
        &self,
        start: u64,
        end: Option<u64>,
        buckets: u32,
        colors: bool,
        cancel: &AtomicBool,
    ) -> Result<Detail> {
        let original = self.decode(cancel)?;
        if original.start != 0 || original.wave.frames != original.total {
            return Err(invalid("partial source"));
        }
        let end = end.unwrap_or(original.total).min(original.total);
        let mut r = Cursor::new(&self.native);
        let h = Header::read(&mut r)?;
        let mut env = h.envelope(&mut r, start, end, buckets, colors, cancel)?;
        env.wave.frames = env.wave.frames.min(original.total - env.start);
        let stride = u64::from(h.stride());
        let width = u64::from(env.wave.samples_per_pixel);
        for (dest, src) in env.wave.peaks.iter_mut().zip(&original.wave.peaks) {
            check(cancel)?;
            for (i, p) in dest.iter_mut().enumerate() {
                let left = env.start + i as u64 * width;
                let right = (left + width).min(env.start + env.wave.frames);
                let mut energy = 0.;
                for n in left / stride..right.div_ceil(stride) {
                    let count = (right - n * stride).min(stride);
                    energy += f64::from(src[n as usize].rms).powi(2) * count as f64;
                }
                p.rms = (energy / (right - left) as f64).sqrt() as f32;
            }
        }
        Ok(Detail {
            wave: env.wave,
            start: env.start,
            total: original.total,
        })
    }

    /// Restore timing from the receipt, not from a padded ReaPeaks tail.
    pub fn decode(&self, cancel: &AtomicBool) -> Result<Detail> {
        let mut r = Cursor::new(&self.native);
        let h = Header::read(&mut r)?;
        let word = |pos: usize| u64::from_le_bytes(self.metrics[pos..pos + 8].try_into().unwrap());
        let (start, frames, total) = (word(12), word(20), word(28));
        let count = h.levels[0].count;
        let n = u64::from(h.channels) * u64::from(count);
        if start >= total
            || frames == 0
            || frames > total - start
            || frames.div_ceil(u64::from(h.stride())) != u64::from(count)
            || n > 4_000_000
            || (self.metrics.len() - FIXED) as u64 != 4 * n
        {
            return Err(invalid("inconsistent coverage"));
        }
        let mut wave = h.envelope(&mut r, 0, frames, count, true, cancel)?.wave;
        wave.frames = frames;
        for (p, b) in wave
            .peaks
            .iter_mut()
            .flatten()
            .zip(self.metrics[FIXED..].chunks_exact(4))
        {
            p.rms = f32::from_le_bytes(b.try_into().unwrap());
            if !p.rms.is_finite() || p.rms < 0. {
                return Err(invalid("RMS"));
            }
        }
        Ok(Detail { wave, start, total })
    }
}
