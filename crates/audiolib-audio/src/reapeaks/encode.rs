// crates/audiolib-audio/src/reapeaks/encode.rs
//! Interleaved little-endian peak maps. A published .reapeaks contains Cockos data only.
use super::*;

/// Optional original-resolution auxiliary maps, ordered like sample levels 2..N.
/// Each inner vector is time-major and channel-interleaved. Loudness entries are
/// K-weighted powers (M/S), not decibels, and spectrogram bins are unsigned 12-bit values.
#[derive(Default, Debug, PartialEq)]
pub struct ExtraMaps {
    /// Packed on disk as two 12-bit samples per three bytes.
    pub spectrogram: Vec<Vec<[u16; 128]>>,
    /// Packed on disk as two little-endian floats per channel.
    pub loudness: Vec<Vec<[f32; 2]>>,
}

fn quantize(value: f32, large: bool) -> i16 {
    let x = if !large {
        value * 32768.
    } else if value.abs() <= 1. {
        value * 24576.
    } else {
        value.signum() * (24576. + 1024. * value.abs().log2())
    };
    x.round() as i16
}

/// Encode paired peaks, deriving two coarser levels when the source resolution permits.
pub fn encode(
    wave: &WaveformData,
    stamp: Stamp,
    large: bool,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    encode_with_extras(wave, stamp, large, &ExtraMaps::default(), cancel)
}

pub(crate) fn validate(w: &WaveformData) -> Result<()> {
    let spp = w.samples_per_pixel;
    if w.channels == 0
        || w.channels > 255
        || w.sample_rate == 0
        || w.frames == 0
        || w.sample_rate > i32::MAX as u32
        || spp == 0
        || spp > i32::MAX as u32
        || w.peaks.len() != usize::from(w.channels)
    {
        return Err(invalid("source format"));
    }
    let n = w.frames.div_ceil(u64::from(spp));
    if n.saturating_mul(u64::from(w.channels)) > 4_000_000
        || w.peaks.iter().any(|row| {
            row.len() as u64 != n
                || row.iter().any(|p| {
                    !p.min.is_finite()
                        || !p.max.is_finite()
                        || p.min > p.max
                        || !p.rms.is_finite()
                        || p.rms < 0.
                        || !p.dominant_hz.is_finite()
                        || p.dominant_hz < 0.
                        || !(0.0..=1.0).contains(&p.tonality)
                })
        })
    {
        return Err(invalid("bad peak data"));
    }
    Ok(())
}

/// Write a standard file with optional spectrogram and loudness levels.
pub fn encode_with_extras(
    w: &WaveformData,
    stamp: Stamp,
    large: bool,
    extra: &ExtraMaps,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    check(cancel)?;
    validate(w)?;
    let channels = usize::from(w.channels);
    let spp = w.samples_per_pixel;
    let mut steps = vec![spp];
    for d in [w.sample_rate / 20, w.sample_rate] {
        if d > *steps.last().unwrap() {
            steps.push(d);
        }
    }
    let colors = w.peaks.iter().flatten().any(|p| p.color.is_some());
    let mut directory = Vec::new();
    for spectral in [false, true] {
        if spectral && !colors {
            break;
        }
        for &step in &steps {
            directory.push((
                if spectral { SPECTRAL } else { step as i32 },
                w.frames.div_ceil(u64::from(step)) as u32,
            ));
        }
    }
    for (kind, words, sizes) in [
        (
            SPECTROGRAM,
            48,
            extra.spectrogram.iter().map(Vec::len).collect::<Vec<_>>(),
        ),
        (
            LOUDNESS,
            2,
            extra.loudness.iter().map(Vec::len).collect::<Vec<_>>(),
        ),
    ] {
        if !sizes.is_empty() && sizes.len() + 1 != steps.len() {
            return Err(invalid("auxiliary level count"));
        }
        for (idx, n) in sizes.into_iter().enumerate() {
            if !n.is_multiple_of(channels)
                || (n / channels) as u64 > w.frames.div_ceil(u64::from(steps[idx + 1]))
            {
                return Err(invalid("auxiliary level coverage"));
            }
            directory.push((kind, (n / channels) as u32 * words));
        }
    }
    let len = 18
        + directory.len() * 8
        + directory
            .iter()
            .map(|(_, n)| *n as usize * 4 * channels)
            .sum::<usize>();
    if len > 256 * 1024 * 1024 {
        return Err(invalid("file size limit"));
    }
    let mut out = Vec::with_capacity(len);
    out.extend(if large { b"RPKL" } else { b"RPKN" });
    out.extend([w.channels as u8, directory.len() as u8]);
    for v in [w.sample_rate, stamp.modified, stamp.size] {
        out.extend(v.to_le_bytes());
    }
    for (tag, n) in &directory {
        out.extend(tag.to_le_bytes());
        out.extend(n.to_le_bytes());
    }
    let base = u64::from(spp);
    for spectral in [false, true] {
        if spectral && !colors {
            break;
        }
        for &d in &steps {
            let step = u64::from(d);
            for i in 0..w.frames.div_ceil(step) {
                if i.is_multiple_of(2048) {
                    check(cancel)?;
                }
                let a = (i * step / base) as usize;
                let b = ((i + 1) * step).min(w.frames).div_ceil(base) as usize;
                for row in &w.peaks {
                    let group = &row[a..b];
                    if spectral {
                        let mut strongest = &group[0];
                        let mut best = 0.;
                        for p in group {
                            let strength = p.min.abs().max(p.max.abs());
                            if strength > best {
                                strongest = p;
                                best = strength;
                            }
                        }
                        let hz = strongest.dominant_hz.round().min(32767.) as u32;
                        let density = (strongest.tonality * 16383.).round() as u32;
                        out.extend((hz | (density << 15)).to_le_bytes());
                    } else {
                        let mut max = group[0].max;
                        let mut min = group[0].min;
                        for p in &group[1..] {
                            max = max.max(p.max);
                            min = min.min(p.min);
                        }
                        out.extend(quantize(max, large).to_le_bytes());
                        out.extend(quantize(min, large).to_le_bytes());
                    }
                }
            }
        }
    }
    for frame in extra.spectrogram.iter().flatten() {
        check(cancel)?;
        for pair in frame.chunks_exact(2) {
            if pair[0] > 4095 || pair[1] > 4095 {
                return Err(invalid("spectrogram range"));
            }
            out.extend([
                (pair[0] >> 4) as u8,
                ((pair[0] & 15) << 4 | (pair[1] & 15)) as u8,
                (pair[1] >> 4) as u8,
            ]);
        }
    }
    for pair in extra.loudness.iter().flatten() {
        check(cancel)?;
        for &power in pair {
            if !power.is_finite() || power < 0. {
                return Err(invalid("loudness power"));
            }
            out.extend(power.to_le_bytes());
        }
    }
    debug_assert_eq!(out.len(), len);
    Ok(out)
}
