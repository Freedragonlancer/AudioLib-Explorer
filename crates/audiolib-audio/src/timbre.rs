// crates/audiolib-audio/src/timbre.rs
//! CPU audio-to-audio indexing. All decoding happens off the device thread.
pub mod preview;
mod spectrum;
pub mod style;
use crate::decoder::{Decoder, ResampledDecoder};
use audiolib_core::{
    Error, Result,
    timbre::{Event, Feature, Range},
};
use std::{
    fs::File,
    io::Seek,
    sync::atomic::{AtomicBool, Ordering},
};
const RATE: usize = 16000;
const TICK: usize = 160;
// A take with a long decay still has one identity. Reserve sliding windows for continuous beds.
const WINDOW: usize = 12 * RATE;
const BLOCK: usize = 90 * RATE;
/// Bounded file analysis in original frame coordinates.
pub struct Analysis {
    pub rate: u32,
    pub frames: u64,
    pub events: Vec<Event>,
}
/// A bounded WAV shared between the two analysis passes. Never persisted or used for playback.
#[derive(Clone)]
pub struct BufferedWav {
    bytes: std::sync::Arc<[u8]>,
    info: crate::wav::WavInfo,
}
impl BufferedWav {
    /// Only short sources are buffered. Long files keep the normal streaming path.
    pub fn read(file: &mut File) -> Result<Option<Self>> {
        use std::io::{Cursor, Read};
        let len = file.metadata()?.len();
        if len > 4 * 1024 * 1024 {
            return Ok(None);
        }
        file.rewind()?;
        let mut bytes = vec![0u8; len as usize];
        file.read_exact(&mut bytes)?;
        let info = crate::wav::read_info_reader(Cursor::new(&bytes), len, false, false)?;
        Ok(Some(Self {
            bytes: bytes.into(),
            info,
        }))
    }
    /// Analyze all frames without a second filesystem read.
    pub fn analyze(
        &self,
        gap: u32,
        cancel: &AtomicBool,
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<Analysis> {
        let decoder = Decoder::open_analysis_bytes(&self.bytes, self.info.clone())?;
        analyze_decoder(decoder, Range::default(), gap, cancel, checkpoint)
    }
    /// Extract ordered intervals from the source used by DSP. Quiet slots are None.
    pub fn spectra(&self, ranges: &[Range], cancel: &AtomicBool) -> Result<Vec<Option<String>>> {
        self.spectra_with_codec(ranges, cancel, false)
    }
    /// Apply the same negotiated codec to DSP handoff hits as to reopened files.
    pub fn spectra_with_codec(
        &self,
        ranges: &[Range],
        cancel: &AtomicBool,
        binary: bool,
    ) -> Result<Vec<Option<String>>> {
        if ranges.is_empty() || ranges.len() > audiolib_core::style::MAX_WIRE_BATCH {
            return Err(Error::Validation("Invalid Style batch".into()));
        }
        ranges
            .iter()
            .map(|&range| {
                let decoder = Decoder::open_analysis_bytes(&self.bytes, self.info.clone())?;
                style::spectrum_from_decoder(decoder, range, cancel, binary)
            })
            .collect()
    }
}

/// Analyze an already authorized file. Gap is the minimum separation in milliseconds.
pub fn analyze(file: File, range: Range, gap: u32, cancel: &AtomicBool) -> Result<Analysis> {
    analyze_with_checkpoint(file, range, gap, cancel, || Ok(()))
}

/// Pause background analysis between decoder blocks and events without losing the current
/// position or holding a database transaction. The callback can also stop an external job.
pub fn analyze_with_checkpoint(
    mut file: File,
    range: Range,
    gap: u32,
    cancel: &AtomicBool,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<Analysis> {
    file.rewind()?;
    let len = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, len, false, false)?;
    analyze_decoder(
        Decoder::open_analysis(file, info)?,
        range,
        gap,
        cancel,
        checkpoint,
    )
}

fn analyze_decoder(
    decoder: Decoder,
    range: Range,
    gap: u32,
    cancel: &AtomicBool,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<Analysis> {
    if !(100..=3000).contains(&gap) {
        return Err(Error::Validation("Gap must be 100–3000 ms".into()));
    }
    let info = &decoder.info;
    let (rate, frames, channels) = (
        info.metadata.sample_rate,
        info.metadata.frames,
        usize::from(info.metadata.channels),
    );
    let end = if range.end == 0 { frames } else { range.end };
    if range.start >= end
        || end > frames
        || !(1..=64).contains(&channels)
        || !(1000..=768000).contains(&rate)
    {
        return Err(Error::Validation(
            "Invalid reference format or frame range".into(),
        ));
    }
    let mut reader = ResampledDecoder::new_bounded(decoder, RATE as u32, range.start, end)?;
    let mut processor = spectrum::Processor::new();
    let mut events = vec![];
    let mut samples = Vec::new();
    let mut levels = Vec::new();
    let mut offset = 0u64;
    let mut pending = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        checkpoint()?;
        let block = reader.next()?;
        pending.extend_from_slice(&block);
        let done = block.is_empty();
        let count = if done {
            pending.len()
        } else {
            pending.len() / (TICK * channels) * (TICK * channels)
        };
        for chunk in pending[..count].chunks(TICK * channels) {
            mix(chunk, channels, &mut samples, &mut levels);
        }
        pending.drain(..count);
        if samples.len() >= BLOCK || done {
            if samples.is_empty() {
                break;
            }
            let mut cut = samples.len();
            for (start, stop) in segments(&levels, gap) {
                let mut left = start * TICK;
                let right = (stop * TICK).min(samples.len());
                while left < right {
                    // Retain an unfinished event and enough noise context across block boundaries.
                    if !done && left + WINDOW + 4 * RATE >= samples.len() {
                        cut = left;
                        break;
                    }
                    if !done && right + 4 * RATE >= samples.len() && right - left <= WINDOW {
                        cut = left;
                        break;
                    }
                    let finish = if right - left <= WINDOW {
                        right
                    } else {
                        left + 6 * RATE
                    };
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Error::Cancelled);
                    }
                    checkpoint()?;
                    let to_frame = |i: usize| {
                        (range.start + ((offset + i as u64) * u64::from(rate) + 8000) / 16000)
                            .min(end)
                    };
                    let a = to_frame(left);
                    let b = if done && finish == samples.len() {
                        end
                    } else {
                        to_frame(finish)
                    };
                    if a < b
                        && let Some(feature) = processor.extract(&samples[left..finish], cancel)?
                    {
                        events.push(Event {
                            range: Range { start: a, end: b },
                            feature,
                        });
                        if events.len() > 32768 {
                            return Err(Error::Validation("Too many audio events in file".into()));
                        }
                    }
                    if finish == right {
                        break;
                    }
                    left = finish - 2 * RATE;
                }
                if cut < samples.len() {
                    break;
                }
            }
            if done {
                break;
            }
            if cut == samples.len() {
                cut = cut.saturating_sub(4 * RATE);
            }
            cut = cut / TICK * TICK;
            samples.drain(..cut);
            levels.drain(..cut / TICK);
            offset += cut as u64;
        }
        if done {
            break;
        }
    }
    Ok(Analysis {
        rate,
        frames,
        events,
    })
}
/// Pick diverse actual events from one reference, sharing a bounded query budget.
pub fn examples(analysis: &Analysis, limit: usize) -> Vec<Feature> {
    let events = &analysis.events;
    if events.is_empty() || limit == 0 {
        return vec![];
    }
    let mut chosen = Vec::new();
    let mut distance = vec![f32::INFINITY; events.len()];
    let mut best = 0;
    for _ in 0..limit.min(events.len()) {
        let f = &events[best].feature;
        chosen.push(f.clone());
        for (i, event) in events.iter().enumerate() {
            let d = event
                .feature
                .values
                .iter()
                .zip(&f.values)
                .map(|(&a, &b)| (a as f32 - b as f32).powi(2))
                .sum::<f32>();
            distance[i] = distance[i].min(d);
        }
        distance[best] = -1.;
        best = (0..events.len())
            .max_by(|&a, &b| distance[a].total_cmp(&distance[b]))
            .unwrap();
        if distance[best] <= 0. {
            break;
        }
    }
    chosen
}
#[derive(Clone, Copy)]
struct Level {
    rms: f32,
    peak: f32,
}
fn mix(input: &[f32], channels: usize, samples: &mut Vec<f32>, levels: &mut Vec<Level>) {
    let mut power = [0f32; 64];
    let mut peak = 0f32;
    let mut mono = 0f32;
    let start = samples.len();
    for frame in input.chunks_exact(channels) {
        let mut sum = 0.;
        for (c, &x) in frame.iter().enumerate() {
            let x = if x.is_finite() {
                x.clamp(-16., 16.)
            } else {
                0.
            };
            power[c] += x * x;
            sum += x;
            peak = peak.max(x.abs());
        }
        let x = sum / channels as f32;
        mono += x * x;
        samples.push(x);
    }
    let best = (0..channels)
        .max_by(|&a, &b| power[a].total_cmp(&power[b]))
        .unwrap();
    if mono < power[best] * 0.1 {
        for (x, f) in samples[start..]
            .iter_mut()
            .zip(input.chunks_exact(channels))
        {
            *x = if f[best].is_finite() {
                f[best].clamp(-16., 16.)
            } else {
                0.
            };
        }
    }
    levels.push(Level {
        rms: 10.
            * (power[best] / (input.len() / channels) as f32)
                .max(1e-12)
                .log10(),
        peak: 20. * peak.max(1e-6).log10(),
    });
}
fn percentile(mut xs: Vec<f32>, n: usize) -> f32 {
    let pos = (xs.len() - 1) * n / 100;
    *xs.select_nth_unstable_by(pos, f32::total_cmp).1
}
fn floor(xs: &[Level]) -> f32 {
    let v: Vec<_> = xs.iter().map(|x| x.rms).filter(|&x| x > -108.).collect();
    if v.len() < 20 {
        -108.
    } else {
        percentile(v, 10).min(-48.)
    }
}
fn segments(x: &[Level], gap: u32) -> Vec<(usize, usize)> {
    let n = x.len();
    let max = x.iter().map(|l| l.rms).fold(-120f32, f32::max);
    if max <= -119.9 {
        return vec![];
    }
    let levels = || x.iter().map(|l| l.rms).collect::<Vec<_>>();
    let low = percentile(levels(), 10);
    let high = percentile(levels(), 99);
    if high - low < 24. && max - low < 34. {
        return vec![(0, n)];
    }
    let global = floor(x);
    let beds: Vec<_> = (0..=n.div_ceil(100))
        .map(|k| {
            let i = k * 100;
            floor(&x[i.saturating_sub(400)..(i + 400).min(n)]).clamp(global - 6., global + 6.)
        })
        .collect();
    let mut runs: Vec<(usize, usize)> = vec![];
    let mut margins = Vec::with_capacity(n);
    let mut weak_runs: Vec<(usize, usize)> = vec![];
    let mut weak = Vec::with_capacity(n);
    let gap_ticks = gap.div_ceil(10) as usize;
    for (i, l) in x.iter().enumerate() {
        let p = i / 100;
        let bed = beds[p] + (beds[p + 1] - beds[p]) * (i % 100) as f32 / 100.;
        let off = (bed + 10.).min(high - 28.).max(-84.);
        let a = x[i.saturating_sub(1)].rms;
        let b = x[(i + 1).min(n - 1)].rms;
        let smooth = l.rms.clamp(a.min(b), a.max(b));
        let margin = (smooth - off - 6.).max(l.peak - off - 15.);
        margins.push((smooth - off, margin, l.rms - off));
        // Quiet foreground in a noisy gap can lack the transient required by the normal gate.
        // The floor adapts over several seconds. A step in room noise alone must not pull
        // the beginning of a later quiet take back to that transition.
        let support = bed >= -78. && smooth > bed + 4. && l.peak > bed + 12.;
        weak.push((support, l.rms - bed, l.peak - bed));
        if support {
            if let Some(last) = weak_runs.last_mut()
                && i - last.1 < gap_ticks
            {
                last.1 = i + 1;
            } else {
                weak_runs.push((i, i + 1));
            }
        }
        if smooth > off || margin > 0. {
            if let Some(last) = runs.last_mut()
                && i - last.1 < gap_ticks
            {
                last.1 = i + 1
            } else {
                runs.push((i, i + 1))
            }
        }
    }
    let mut out = vec![];
    for (a, b) in runs {
        let piece = &margins[a..b];
        let peak = piece.iter().map(|v| v.1).fold(-120., f32::max);
        let soft = piece.iter().any(|v| v.2 >= 4.)
            && piece
                .windows(piece.len().min(15))
                .any(|w| w.iter().filter(|v| v.0 > 0.).count() >= 5);
        if peak <= 0. && !soft {
            continue;
        }
        if b - a < 10
            && peak < 5.
            && x[a..b].iter().all(|v| v.rms < high - 20.)
            && margins[a.saturating_sub(12)..(b + 12).min(n)]
                .iter()
                .filter(|v| v.0 > -3.)
                .count()
                < 14
        {
            continue;
        }
        out.push((
            a.saturating_sub(4),
            (b + 12.min(gap as usize / 10 - 4)).min(n),
        ));
    }
    // Rescue only isolated events with sustained support, a level rise and a distinct peak.
    // Never split or extend a normal event, even if its decay also passes the weaker gate.
    for (a, b) in weak_runs {
        if b - a < 10
            || out
                .iter()
                .any(|&(start, end)| a < end + gap_ticks && b + gap_ticks > start)
        {
            continue;
        }
        if weak[a..b].windows(15.min(b - a)).any(|w| {
            w.iter().filter(|v| v.0).count() >= 5
                && w.iter().any(|v| v.1 >= 7.)
                && w.iter().any(|v| v.2 >= 14.)
        }) {
            out.push((
                a.saturating_sub(4),
                (b + 12.min(gap as usize / 10 - 4)).min(n),
            ));
        }
    }
    out.sort_unstable();
    if out.is_empty() {
        out.push((0, n))
    }
    out
}

/// Analyze explicit user-selected reference files locally. Budget all paths fairly.
pub fn add_references(
    query: &mut audiolib_core::timbre::Query,
    paths: &[std::path::PathBuf],
    range: Range,
    cancel: &AtomicBool,
) -> Result<()> {
    use audiolib_core::timbre::MAX_REFERENCES;
    if paths.len() + query.features.len() + query.refs.len() > MAX_REFERENCES {
        return Err(Error::Validation("At most 16 audio references".into()));
    }
    for (i, path) in paths.iter().enumerate() {
        let file = File::open(audiolib_core::validate_audio_path(path, &[])?)?;
        let audio = analyze(file, range, 500, cancel)?;
        let budget = (MAX_REFERENCES - query.features.len()) / (paths.len() - i + query.refs.len());
        let selected = examples(&audio, budget);
        if selected.is_empty() {
            return Err(Error::Validation(
                "Reference contains no active audio".into(),
            ));
        }
        query.features.extend(selected);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn analyze_samples(samples: &[i16], channels: u16, range: Range, gap: u32) -> Analysis {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.wav");
        let bytes: Vec<_> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        crate::tests::write_wav(&path, 16000, channels, 16, 1, &bytes, false, false);
        analyze(
            File::open(path).unwrap(),
            range,
            gap,
            &AtomicBool::new(false),
        )
        .unwrap()
    }
    #[test]
    fn long_file_can_be_interrupted_before_the_first_event() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.wav");
        crate::tests::write_wav(
            &path,
            16000,
            1,
            16,
            1,
            &vec![0; 16000 * 2 * 60],
            false,
            false,
        );
        let blocks = std::cell::Cell::new(0);
        let result = analyze_with_checkpoint(
            File::open(path).unwrap(),
            Range::default(),
            500,
            &AtomicBool::new(false),
            || {
                blocks.set(blocks.get() + 1);
                if blocks.get() == 3 {
                    Err(Error::Cancelled)
                } else {
                    Ok(())
                }
            },
        );
        assert!(matches!(result, Err(Error::Cancelled)));
        assert_eq!(blocks.get(), 3);
    }
    #[test]
    fn tonal_noise_silence_and_range() {
        let mut rng = 17u32;
        let x: Vec<i16> = (0..48000)
            .map(|i| {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                match i {
                    3200..13000 => {
                        (9000. * (std::f32::consts::TAU * 440. * i as f32 / 16000.).sin()) as i16
                    }
                    27000..39500 => (rng >> 18) as i16 - 8192,
                    _ => 0,
                }
            })
            .collect();
        let result = analyze_samples(&x, 1, Range::default(), 500);
        assert_eq!(result.events.len(), 2);
        let a = &result.events[0];
        let b = &result.events[1];
        a.feature.validate().unwrap();
        b.feature.validate().unwrap();
        assert!(a.feature.fractions().0 > 0.7 && b.feature.fractions().1 > 0.7);
        assert_eq!(a.feature.values.len(), 384);
        assert!(
            a.feature.values[344..356]
                .iter()
                .filter(|&&v| v >= 24)
                .count()
                > 8
        );
        assert_ne!(a.feature.values[304..344], b.feature.values[304..344]);
        assert!(
            a.feature.values[356..364]
                .iter()
                .copied()
                .map(u16::from)
                .sum::<u16>()
                > b.feature.values[356..364]
                    .iter()
                    .copied()
                    .map(u16::from)
                    .sum::<u16>()
        );
        assert!((420..=460).contains(&a.feature.peak_hz));
        assert!(a.range.end < b.range.start);
        let part = analyze_samples(
            &x,
            1,
            Range {
                start: 30000,
                end: 35000,
            },
            500,
        );
        assert_eq!(
            part.events[0].range,
            Range {
                start: 30000,
                end: 35000
            }
        );
        assert!(
            analyze_samples(&[0; 6400], 1, Range::default(), 500)
                .events
                .is_empty()
        );
    }
    #[test]
    fn preserves_weak_and_antiphase_samples_and_bridges_internal_pause() {
        let mut seed = 13u32;
        let x: Vec<i16> = (0..16000 * 60)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let pos = i % 64000;
                let amp = if i / 64000 % 3 == 2 { 210. } else { 14000. };
                let s = if (5000..19400).contains(&pos) && !(9500..12380).contains(&pos) {
                    (amp * (i as f32 * 0.18).sin()) as i16
                } else {
                    0
                };
                let v = s + ((seed >> 27) as i16 - 16);
                [v, -v]
            })
            .collect();
        let result = analyze_samples(&x, 2, Range::default(), 500);
        assert_eq!(result.events.len(), 15);
        for (i, e) in result.events.iter().enumerate() {
            let center = i as u64 * 64000 + 11000;
            assert!(e.range.start < center && center < e.range.end);
        }
        assert_eq!(examples(&result, 2).len(), 2);
    }
    #[test]
    fn noisy_gap_rescues_a_quiet_take_without_promoting_short_floor_fluctuations() {
        let levels: Vec<_> = (0..1500)
            .map(|i| {
                let (rms, peak) = match i {
                    50..=140 | 1320..=1400 => (-12., -6.),
                    810..=811 => (-49., -41.),
                    1040..=1070 => (-51., -42.),
                    0..=740 => (-66., -61.),
                    _ => (-60., -55.),
                };
                Level { rms, peak }
            })
            .collect();
        let cuts = segments(&levels, 500);
        assert_eq!(cuts.len(), 3);
        assert_eq!(cuts[1], (1036, 1083));
    }

    #[test]
    fn separate_long_rings_retain_their_own_tails() {
        let x: Vec<_> = (0..16000 * 20)
            .map(|i| {
                let time = (i % 160000) as f32 / 16000.;
                if (0.5..9.).contains(&time) {
                    (10000. * (-0.3 * time).exp() * (i as f32 * 0.12).sin()) as i16
                } else {
                    0
                }
            })
            .collect();
        let a = analyze_samples(&x, 1, Range::default(), 500);
        assert_eq!(a.events.len(), 2);
        for (i, item) in a.events.iter().enumerate() {
            let start = i as u64 * 160000;
            assert!(item.range.start <= start + 8000 && item.range.end >= start + 144000);
            assert!(item.range.end < start + 160000);
        }
    }
    #[test]
    fn long_continuous_signal_covers_block_edges_without_unbounded_events() {
        let x: Vec<_> = (0..16000 * 96)
            .map(|i| (6000. * (i as f32 * 0.12).sin()) as i16)
            .collect();
        let a = analyze_samples(&x, 1, Range::default(), 500);
        assert_eq!(a.events[0].range.start, 0);
        assert_eq!(a.events.last().unwrap().range.end, x.len() as u64);
        assert!(
            a.events
                .windows(2)
                .all(|w| w[0].range.end >= w[1].range.start && w[1].range.start > w[0].range.start)
        );
        assert!(a.events.len() < 30);
    }
}
