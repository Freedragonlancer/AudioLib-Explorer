// crates/audiolib-audio/src/reapeaks/mod.rs
//! Native Cockos ReaPeaks v1.1/v1.2 files. Layout: https://www.reaper.fm/sdk/reapeaks.txt.
//! No AudioLib metadata or padding is appended to an exchanged file.
use crate::{WaveformData, WaveformPeak, spectral_color};
use audiolib_core::{Error, Result};
use std::{
    io::{Read, Seek, SeekFrom},
    sync::atomic::{AtomicBool, Ordering},
};

pub mod detail;
pub mod discovery;
mod encode;
#[cfg(test)]
mod tests;
pub use encode::{ExtraMaps, encode, encode_with_extras};
pub(crate) fn valid_waveform(w: &WaveformData) -> bool {
    encode::validate(w).is_ok()
}

const SPECTRAL: i32 = -(b's' as i32);
const SPECTROGRAM: i32 = -(b'g' as i32);
const LOUDNESS: i32 = -(b'r' as i32);

fn invalid(message: &str) -> Error {
    Error::Audio(format!("Invalid ReaPeaks: {message}"))
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Source hints embedded by REAPER. Neither value alone authenticates a file.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Default)]
pub struct Stamp {
    /// Low 32 bits of the source byte count.
    pub size: u32,
    /// Low 32 bits of the source Unix timestamp in whole seconds.
    pub modified: u32,
}
impl Stamp {
    /// Create the standard on-disk stamp from source metadata.
    pub fn from_metadata(m: &std::fs::Metadata) -> Result<Self> {
        Ok(Self {
            size: m.len() as u32,
            modified: m
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as u32,
        })
    }
}
/// One recorded level in directory order.
#[derive(Debug, Clone, Copy)]
pub struct Level {
    /// Positive frame divisor or negative ASCII mode.
    pub division: i32,
    /// 32-bit slots per channel, not a byte count.
    pub count: u32,
    offset: u64,
}
/// A validated directory. Read only the requested part of a large file.
#[derive(Debug, Clone)]
pub struct Header {
    /// Paired signed peaks (RPKN) or extended floating range (RPKL).
    pub large: bool,
    /// Original sample rate.
    pub sample_rate: u32,
    /// Number of source channels.
    pub channels: u16,
    /// Source size and time hints.
    pub stamp: Stamp,
    /// In-file sample, spectral and optional analysis maps.
    pub levels: Vec<Level>,
}
/// Native envelope with explicit outward-aligned coordinates, never an exact PCM measurement.
#[derive(Debug)]
pub struct Envelope {
    /// First covered frame.
    pub start: u64,
    /// RMS is unavailable in an external file. Callers must not report zero as an RMS reading.
    pub wave: WaveformData,
}

impl Header {
    /// Parse a little-endian directory and reject impossible lengths before allocations.
    pub fn read(r: &mut (impl Read + Seek)) -> Result<Self> {
        let len = r.seek(SeekFrom::End(0))?;
        r.rewind()?;
        let mut h = [0; 18];
        r.read_exact(&mut h)?;
        let large = match &h[..4] {
            b"RPKL" => true,
            b"RPKN" => false,
            _ => return Err(invalid("expected RPKN or RPKL")),
        };
        let channels = u16::from(h[4]);
        let maps = h[5];
        let field = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
        let sample_rate = field(6);
        if channels == 0 || sample_rate == 0 || !(1..=16).contains(&maps) {
            return Err(invalid("format"));
        }
        let mut levels = Vec::with_capacity(usize::from(maps));
        let mut offset = 18 + u64::from(maps) * 8;
        let mut last = 0;
        let mut extras = false;
        for _ in 0..maps {
            let mut b = [0; 4];
            r.read_exact(&mut b)?;
            let division = i32::from_le_bytes(b);
            r.read_exact(&mut b)?;
            let count = u32::from_le_bytes(b);
            if division > 0 {
                if extras || division <= last {
                    return Err(invalid("unordered peak maps"));
                }
                last = division;
            } else {
                if last == 0 || division == 0 {
                    return Err(invalid("missing peak map"));
                }
                extras = true;
            }
            levels.push(Level {
                division,
                count,
                offset,
            });
            // All paired-peak directory counts are in four-byte units per channel,
            // including the 48-word spectrogram and two-word loudness frames.
            offset += u64::from(count) * u64::from(channels) * 4;
            if offset > len {
                return Err(invalid("truncated level"));
            }
        }
        if levels[0].count == 0 {
            return Err(invalid("empty main map"));
        }
        Ok(Self {
            large,
            sample_rate,
            channels,
            stamp: Stamp {
                modified: field(10),
                size: field(14),
            },
            levels,
        })
    }

    /// Native resolution (frames per pair).
    pub fn stride(&self) -> u32 {
        self.levels[0].division.unsigned_abs()
    }
    /// End of the padded final peak, not the source duration.
    pub fn coverage(&self) -> u64 {
        u64::from(self.stride()) * u64::from(self.levels[0].count)
    }
    fn map(&self, tag: i32, n: usize) -> Option<Level> {
        self.levels
            .iter()
            .copied()
            .filter(|m| m.division == tag)
            .nth(n)
    }
    /// Number of spectral words at the finest scale, if recorded.
    pub fn spectral_count(&self) -> Option<u32> {
        self.map(SPECTRAL, 0).map(|m| m.count)
    }
    /// Read the finest peaks covering a half-open interval. Reduce aligned groups by extrema.
    pub fn envelope(
        &self,
        r: &mut (impl Read + Seek),
        start: u64,
        end: u64,
        buckets: u32,
        colors: bool,
        cancel: &AtomicBool,
    ) -> Result<Envelope> {
        let stride = u64::from(self.stride());
        if buckets == 0 || start >= end || end > self.coverage() {
            return Err(Error::Validation("Outside cached coverage".into()));
        }
        let first = start / stride;
        let stop = end.div_ceil(stride);
        let group = (stop - first).div_ceil(u64::from(buckets));
        let width = u32::try_from(group * stride).map_err(|_| invalid("bucket width overflow"))?;
        let count = (stop - first).div_ceil(group) as usize;
        let channels = usize::from(self.channels);
        if count * channels > 4_000_000 || (stop - first) * channels as u64 > 16_777_216 {
            return Err(Error::Validation("Narrow the requested peak range".into()));
        }
        let mut wave = WaveformData {
            channels: self.channels,
            sample_rate: self.sample_rate,
            frames: (stop - first) * stride,
            samples_per_pixel: width,
            peaks: vec![Vec::with_capacity(count); channels],
        };
        let mut audio = Vec::new();
        let mut spectra = Vec::new();
        let mut pos = first;
        while pos < stop {
            check(cancel)?;
            let n = (stop - pos).min(4096);
            self.block(r, self.levels[0], pos, n, &mut audio)?;
            if let Some(spec) = self.map(SPECTRAL, 0).filter(|_| colors) {
                self.block(r, spec, pos, n, &mut spectra)?;
            }
            for (j, w) in audio.chunks_exact(4).enumerate() {
                let row = &mut wave.peaks[j % channels];
                let max = decode(i16::from_le_bytes([w[0], w[1]]), self.large);
                let min = decode(i16::from_le_bytes([w[2], w[3]]), self.large);
                if min > max {
                    return Err(invalid("inverted min/max"));
                }
                let new = (pos - first + (j / channels) as u64).is_multiple_of(group);
                if new {
                    row.push(WaveformPeak {
                        min,
                        max,
                        ..Default::default()
                    });
                }
                let p = row.last_mut().expect("first sample opens a bucket");
                let strongest = new || max.abs().max(min.abs()) > p.max.abs().max(p.min.abs());
                p.min = p.min.min(min);
                p.max = p.max.max(max);
                if strongest {
                    p.dominant_hz = 0.;
                    p.tonality = 0.;
                    p.color = None;
                    if let Some(bytes) = spectra.get(j * 4..j * 4 + 4) {
                        let packed = u32::from_le_bytes(bytes.try_into().unwrap());
                        p.dominant_hz = (packed & 0x7fff) as f32;
                        p.tonality = ((packed >> 15) & 0x3fff) as f32 / 16383.;
                        p.color = Some(spectral_color(p.dominant_hz, p.tonality, 1., 0.38));
                    }
                }
            }
            pos += n;
        }
        Ok(Envelope {
            start: first * stride,
            wave,
        })
    }
    fn block(
        &self,
        r: &mut (impl Read + Seek),
        level: Level,
        pos: u64,
        n: u64,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let amount = n.min(u64::from(level.count).saturating_sub(pos));
        let step = u64::from(self.channels) * 4;
        out.resize((amount * step) as usize, 0);
        if amount > 0 {
            r.seek(SeekFrom::Start(level.offset + pos * step))?;
            r.read_exact(out)?;
        }
        Ok(())
    }
}

fn decode(sample: i16, large: bool) -> f32 {
    let v = f32::from(sample);
    if !large {
        v / 32768.
    } else if v.abs() <= 24576. {
        v / 24576.
    } else {
        v.signum() * ((v.abs() - 24576.) / 1024.).exp2()
    }
}

/// A bounded slice from optional level 2 or 3 of an external ReaPeaks file.
#[derive(Debug, Default)]
pub struct Analysis {
    /// Number of frames represented by a column.
    pub divisor: u32,
    /// Time-major, interleaved by channel. An absent map yields an empty vector.
    pub spectrogram: Vec<[u16; 128]>,
    /// Time-major per-channel K-weighted mean square powers, M then S.
    pub loudness: Vec<[f32; 2]>,
}
impl Header {
    /// Read at most 32,768 channel-columns, without loading the complete recording.
    pub fn analysis(
        &self,
        r: &mut (impl Read + Seek),
        level: usize,
        first: u32,
        count: u32,
    ) -> Result<Analysis> {
        if count == 0 || count.saturating_mul(u32::from(self.channels)) > 32768 || level == 0 {
            return Err(invalid("analysis range"));
        }
        let divisor = self
            .levels
            .get(level)
            .filter(|m| m.division > 0)
            .ok_or_else(|| invalid("analysis level"))?
            .division as u32;
        let mut out = Analysis {
            divisor,
            ..Default::default()
        };
        let mut bytes = Vec::new();
        for (tag, words) in [(SPECTROGRAM, 48_u64), (LOUDNESS, 2)] {
            let Some(m) = self.map(tag, level - 1) else {
                continue;
            };
            if !u64::from(m.count).is_multiple_of(words) {
                return Err(invalid("partial analysis map"));
            }
            self.block(
                r,
                m,
                u64::from(first) * words,
                u64::from(count) * words,
                &mut bytes,
            )?;
            if tag == SPECTROGRAM {
                for frame in bytes.chunks_exact(192) {
                    let mut bins = [0u16; 128];
                    for (pair, p) in bins.chunks_exact_mut(2).zip(frame.chunks_exact(3)) {
                        pair[0] = u16::from(p[0]) << 4 | u16::from(p[1] >> 4);
                        pair[1] = u16::from(p[2]) << 4 | u16::from(p[1] & 15);
                    }
                    out.spectrogram.push(bins);
                }
            } else {
                for p in bytes.chunks_exact(8) {
                    let a = f32::from_le_bytes(p[..4].try_into().unwrap());
                    let b = f32::from_le_bytes(p[4..].try_into().unwrap());
                    if !a.is_finite() || !b.is_finite() || a < 0. || b < 0. {
                        return Err(invalid("loudness map"));
                    }
                    out.loudness.push([a, b]);
                }
            }
        }
        Ok(out)
    }
}
