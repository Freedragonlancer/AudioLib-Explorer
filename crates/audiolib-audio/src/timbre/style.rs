// crates/audiolib-audio/src/timbre/style.rs
//! Reproduce the unfused CLAP Slaney frontend on the file host without any model runtime.
pub mod wire;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use rustfft::{FftPlanner, num_complex::Complex32};
use std::{
    io::{Read, Write},
    sync::OnceLock,
};
const RATE48: usize = 48000;
const WINDOW48: usize = RATE48 * 10;
/// Fixed input geometry after repeat padding.
pub const FEATURES: usize = 1001 * 64;

fn filters() -> &'static Vec<Vec<(usize, f32)>> {
    static BANK: OnceLock<Vec<Vec<(usize, f32)>>> = OnceLock::new();
    BANK.get_or_init(|| {
        let mel = |v: f64| {
            if v < 1000. {
                v * 0.015
            } else {
                15. + (v / 1000.).ln() * 27. / 6.4f64.ln()
            }
        };
        let edges: Vec<_> = (0..66)
            .map(|n| {
                let m = mel(50.) + (mel(14000.) - mel(50.)) * n as f64 / 65.;
                if m < 15. {
                    m / 0.015
                } else {
                    1000. * ((m - 15.) * 6.4f64.ln() / 27.).exp()
                }
            })
            .collect();
        (0..513)
            .map(|bin| {
                let freq = bin as f64 * 48000. / 1024.;
                edges
                    .windows(3)
                    .enumerate()
                    .filter_map(|(b, e)| {
                        let level =
                            ((freq - e[0]) / (e[1] - e[0])).min((e[2] - freq) / (e[2] - e[1]));
                        (level > 0.).then_some((b, (level * 2. / (e[2] - e[0])) as f32))
                    })
                    .collect()
            })
            .collect()
    })
}
/// Extract up to ten seconds from an already authorized representative.
pub fn spectrum(mut file: File, range: Range, cancel: &AtomicBool) -> Result<String> {
    file.rewind()?;
    let len = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, len, false, false)?;
    spectrum_with_info(file, info, range, cancel, false)?.ok_or_else(empty)
}

fn empty() -> Error {
    Error::Validation("Empty Style 128 reference".into())
}

/// Read the WAV header only once per leased file. Cloned handles have a shared cursor,
/// so intervals from the same file are consumed in order. A quiet interval returns None
/// in its original slot. I/O errors and cancellation never become silence.
pub fn spectra(file: File, ranges: &[Range], cancel: &AtomicBool) -> Result<Vec<Option<String>>> {
    spectra_with_codec(file, ranges, cancel, false)
}
/// The negotiated wire codec changes only lossless compression of the quantized bins.
pub fn spectra_with_codec(
    mut file: File,
    ranges: &[Range],
    cancel: &AtomicBool,
    binary: bool,
) -> Result<Vec<Option<String>>> {
    if ranges.is_empty() || ranges.len() > audiolib_core::style::MAX_WIRE_BATCH {
        return Err(Error::Validation("Invalid Style batch".into()));
    }
    file.rewind()?;
    let len = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, len, false, false)?;
    ranges
        .iter()
        .map(|&range| spectrum_with_info(file.try_clone()?, info.clone(), range, cancel, binary))
        .collect()
}
fn spectrum_with_info(
    file: File,
    info: crate::wav::WavInfo,
    range: Range,
    cancel: &AtomicBool,
    binary: bool,
) -> Result<Option<String>> {
    spectrum_from_decoder(Decoder::open_analysis(file, info)?, range, cancel, binary)
}

pub(super) fn spectrum_from_decoder(
    decoder: Decoder,
    range: Range,
    cancel: &AtomicBool,
    binary: bool,
) -> Result<Option<String>> {
    let info = &decoder.info;
    let rate = info.metadata.sample_rate;
    let channels = usize::from(info.metadata.channels);
    let end = if range.end == 0 {
        info.metadata.frames
    } else {
        range.end
    };
    if range.start >= end
        || end > info.metadata.frames
        || !(1000..=768000).contains(&rate)
        || !(1..=64).contains(&channels)
    {
        return Err(Error::Validation(
            "Invalid Style 128 source interval".into(),
        ));
    }
    let end = end.min(range.start.saturating_add(u64::from(rate) * 10));
    let mut reader = ResampledDecoder::new_bounded(decoder, RATE48 as u32, range.start, end)?;
    let mut samples = Vec::with_capacity(WINDOW48);
    let mut levels = vec![];
    while samples.len() < WINDOW48 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let block = reader.next()?;
        if block.is_empty() {
            break;
        }
        for chunk in block.chunks(480 * channels) {
            mix(chunk, channels, &mut samples, &mut levels);
        }
    }
    samples.truncate(WINDOW48);
    let len = samples.len();
    if len == 0 {
        return Err(empty());
    }
    if levels.iter().all(|l| l.peak < -108.) {
        return Ok(None);
    }
    for _ in 1..WINDOW48 / len {
        samples.extend_from_within(..len);
    }
    samples.resize(WINDOW48, 0.);
    let hann: [f32; 1024] =
        std::array::from_fn(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 1024.).cos());
    let mut buffer = [Complex32::default(); 1024];
    let mut bins = Vec::with_capacity(FEATURES);
    let fft = FftPlanner::new().plan_fft_forward(1024);
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    let bank = filters();
    for frame in 0..=1000 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let start = frame * 480;
        for (i, v) in buffer.iter_mut().enumerate() {
            let p = (start + i).abs_diff(512usize);
            let at = if p >= WINDOW48 {
                2 * WINDOW48 - p - 2
            } else {
                p
            };
            *v = Complex32::new(samples[at] * hann[i], 0.);
        }
        fft.process_with_scratch(&mut buffer, &mut scratch);
        let mut energies = [0f32; 64];
        for (v, bins) in buffer.iter().zip(bank) {
            let power = v.norm_sqr();
            for &(b, w) in bins {
                energies[b] += power * w;
            }
        }
        // Half-dB payload. Byte zero means -100 dB, with silence padding highly compressible.
        let bytes = energies.map(|e| (e.max(1e-10).log10() * 20. + 200.).round() as u8);
        bins.extend_from_slice(&bytes);
    }
    let bytes = if binary {
        zstd::bulk::compress(&bins, 1)?
    } else {
        let mut compressed = ZlibEncoder::new(Vec::new(), Compression::fast());
        compressed.write_all(&bins)?;
        compressed.finish()?
    };
    Ok(Some(STANDARD.encode(bytes)))
}
/// Decode bounded data only. Do not allow compressed responses to choose tensor dimensions.
pub fn unpack(encoded: &str) -> Result<Vec<f32>> {
    let invalid = || Error::Validation("Invalid Style 128 spectrogram".into());
    if encoded.len() > 100_000 {
        return Err(invalid());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    let output = if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        if zstd::zstd_safe::find_frame_compressed_size(&bytes).ok() != Some(bytes.len()) {
            return Err(invalid());
        }
        zstd::bulk::decompress(&bytes, FEATURES).map_err(|_| invalid())?
    } else {
        let mut bins = Vec::with_capacity(FEATURES);
        ZlibDecoder::new(&bytes[..])
            .take(FEATURES as u64 + 1)
            .read_to_end(&mut bins)?;
        bins
    };
    if output.len() != FEATURES {
        return Err(invalid());
    }
    Ok(output.into_iter().map(|v| v as f32 * 0.5 - 100.).collect())
}
/// Select real diverse intervals using the same boundaries used for DSP retrieval.
pub fn inputs(file: File, range: Range, budget: usize, cancel: &AtomicBool) -> Result<Vec<String>> {
    let analysis = analyze(file.try_clone()?, range, 500, cancel)?;
    let selected = examples(&analysis, budget.min(16));
    if selected.is_empty() {
        return Err(Error::Validation("No active audio".into()));
    }
    let mut file = file;
    file.rewind()?;
    let len = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, len, false, false)?;
    let mut out = Vec::new();
    for feature in selected {
        let event = analysis
            .events
            .iter()
            .find(|e| e.feature == feature)
            .ok_or_else(|| Error::Validation("Missing event".into()))?;
        if let Some(item) =
            spectrum_with_info(file.try_clone()?, info.clone(), event.range, cancel, false)?
        {
            out.push(item);
        }
    }
    if out.is_empty() {
        return Err(empty());
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn style_spectrum_handles_polarity_padding_and_bounded_input() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("source.wav");
        let data: Vec<_> = (0..16000)
            .flat_map(|i| {
                let v = (28000. * (i as f32 * 0.17).sin()) as i16;
                [v, -v].into_iter().flat_map(i16::to_le_bytes)
            })
            .collect();
        crate::tests::write_wav(&path, 16000, 2, 16, 1, &data, false, false);
        let fast = spectra_with_codec(
            File::open(&path).unwrap(),
            &[Range::default()],
            &false.into(),
            true,
        )
        .unwrap();
        let enc = spectrum(File::open(path).unwrap(), Range::default(), &false.into()).unwrap();
        let x = unpack(&enc).unwrap();
        assert_eq!(x.len(), FEATURES);
        assert_eq!(unpack(fast[0].as_ref().unwrap()).unwrap(), x);
        let bomb = zstd::bulk::compress(&vec![0; FEATURES + 1], 1).unwrap();
        assert!(unpack(&STANDARD.encode(bomb)).is_err());
        assert!(x.iter().any(|&e| e > 0.));
        assert!(unpack("bad").is_err());
        assert!(unpack(&"0".repeat(100001)).is_err());
    }
}
