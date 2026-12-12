// app/audiolib-desktop/src/waveform_peaks.rs
//! Resident whole-source peaks. Navigation touches only bins behind visible pixels.
use audiolib_audio::{WaveformData, WaveformPeak, WaveformRequest};

#[cfg(test)]
use audiolib_audio::DETAIL_PEAKS as MAX_PEAKS;
pub(crate) use audiolib_audio::{DETAIL_COLUMNS as MAX_COLUMNS, detail_request as source_request};
const FANOUT: usize = 4;

/// Each successive level summarizes four adjacent bins per channel. Use finer
/// bins at pixel boundaries so a transient cannot bleed across the viewport.
pub(crate) struct ResidentPeaks {
    base: WaveformData,
    levels: Vec<Vec<Vec<WaveformPeak>>>,
}

impl ResidentPeaks {
    pub(crate) fn new(base: WaveformData) -> Self {
        let mut levels = Vec::new();
        let mut previous = &base.peaks;
        let mut bin_frames = u64::from(base.samples_per_pixel.max(1));
        while previous.first().is_some_and(|lane| lane.len() >= FANOUT) {
            let next = previous
                .iter()
                .map(|lane| {
                    lane.chunks(FANOUT)
                        .enumerate()
                        .map(|(i, group)| {
                            let start = i as u64 * FANOUT as u64 * bin_frames;
                            let mut sum = PeakSum::default();
                            for (offset, peak) in group.iter().enumerate() {
                                let remaining = base
                                    .frames
                                    .saturating_sub(start + offset as u64 * bin_frames);
                                sum.add(peak, remaining.min(bin_frames));
                            }
                            sum.finish()
                        })
                        .collect()
                })
                .collect();
            levels.push(next);
            previous = levels.last().unwrap();
            bin_frames *= FANOUT as u64;
        }
        Self { base, levels }
    }

    /// A whole-source REAPER cache can be coarser than a zoomed-in pixel.
    /// Only decode the visible interval, and only when it adds resolution.
    pub(crate) fn refinement(&self, start: f64, end: f64, width: u32) -> Option<WaveformRequest> {
        let rate = f64::from(self.base.sample_rate);
        let a = ((start * rate).round() as u64).min(self.base.frames);
        let b = ((end * rate).round() as u64).min(self.base.frames);
        let width = width.clamp(1, 8192);
        let spp = b.saturating_sub(a).div_ceil(u64::from(width));
        (spp > 0 && spp < u64::from(self.base.samples_per_pixel)).then_some(WaveformRequest {
            start_frame: a,
            end_frame: Some(b),
            samples_per_pixel: spp as u32,
            include_colors: true,
        })
    }

    pub(crate) fn viewport(&self, start: f64, end: f64, width: u32) -> WaveformData {
        project(&self.base, &self.levels, start, end, width)
    }
}

/// Draw a verified prefix on the full timeline before the resident levels exist.
pub(crate) fn loading_overview(base: &WaveformData, width: u32) -> WaveformData {
    project(
        base,
        &[],
        0.0,
        base.frames as f64 / f64::from(base.sample_rate),
        width,
    )
}

fn project(
    base: &WaveformData,
    levels: &[Vec<Vec<WaveformPeak>>],
    start: f64,
    end: f64,
    width: u32,
) -> WaveformData {
    let rate = f64::from(base.sample_rate);
    let start = ((start * rate).round() as u64).min(base.frames);
    let end = ((end * rate).round() as u64).clamp(start, base.frames);
    let span = end - start;
    let width = u64::from(width.max(1));
    let edge = |x| start + span / width * x + (span % width) * x / width;
    let spp = u64::from(base.samples_per_pixel.max(1));
    let peaks = base
        .peaks
        .iter()
        .enumerate()
        .map(|(channel, lane)| {
            // Beyond one sample per pixel, connect the original sample centres.
            // Round each centre to its nearest display column so even a single
            // full-scale hit still reaches the original amplitude. No smoothing
            // or synthetic samples enter the peak file or the analysis API.
            if spp == 1 && span > 1 && span < width && end <= lane.len() as u64 {
                return expand_samples(&lane[start as usize..end as usize], width);
            }
            (0..width)
                .map(|x| {
                    let a = edge(x).min(base.frames.saturating_sub(1));
                    let b = edge(x + 1).max(a + 1).min(base.frames);
                    let mut i = (a / spp) as usize;
                    let limit = (b.div_ceil(spp) as usize).min(lane.len());
                    if i + 1 == limit {
                        return lane[i].clone();
                    }
                    let mut sum = PeakSum::default();
                    while i < limit {
                        let mut level = 0;
                        let mut step = 1;
                        while level < levels.len()
                            && step * FANOUT <= limit - i
                            && i.is_multiple_of(step * FANOUT)
                            && i as u64 * spp >= a
                            && (i + step * FANOUT) as u64 * spp <= b
                        {
                            step *= FANOUT;
                            level += 1;
                        }
                        let peak = if level == 0 {
                            &lane[i]
                        } else {
                            &levels[level - 1][channel][i / step]
                        };
                        let overlap = b.min((i + step) as u64 * spp) - a.max(i as u64 * spp);
                        sum.add(peak, overlap);
                        i += step;
                    }
                    sum.finish()
                })
                .collect()
        })
        .collect();
    WaveformData {
        frames: span,
        sample_rate: base.sample_rate,
        channels: base.channels,
        samples_per_pixel: span.div_ceil(width).clamp(1, u64::from(u32::MAX)) as u32,
        peaks,
    }
}

fn expand_samples(lane: &[WaveformPeak], width: u64) -> Vec<WaveformPeak> {
    let n = lane.len() as u64;
    let center = |i: u64| ((2 * i + 1) * width) / (2 * n);
    let mut i = 0;
    (0..width)
        .map(|x| {
            while i + 1 < n && center(i + 1) <= x {
                i += 1;
            }
            let mut sample = lane[i as usize].clone();
            if i + 1 < n && x > center(i) {
                let t = (x - center(i)) as f32 / (center(i + 1) - center(i)) as f32;
                let next = &lane[i as usize + 1];
                sample.min += (next.min - sample.min) * t;
                sample.max += (next.max - sample.max) * t;
                sample.rms += (next.rms - sample.rms) * t;
            }
            sample
        })
        .collect()
}

#[derive(Default)]
struct PeakSum {
    peak: WaveformPeak,
    energy: f64,
    tone: f64,
    frames: u64,
    strongest: f32,
}

impl PeakSum {
    fn add(&mut self, value: &WaveformPeak, frames: u64) {
        if self.frames == 0 {
            self.peak = value.clone();
        } else {
            self.peak.min = self.peak.min.min(value.min);
            self.peak.max = self.peak.max.max(value.max);
        }
        let strength = value.min.abs().max(value.max.abs());
        if strength > self.strongest {
            self.strongest = strength;
            self.peak.dominant_hz = value.dominant_hz;
        }
        self.frames += frames;
        self.energy += f64::from(value.rms).powi(2) * frames as f64;
        self.tone += f64::from(value.tonality) * frames as f64;
    }

    fn finish(mut self) -> WaveformPeak {
        if self.frames > 0 {
            self.peak.rms = (self.energy / self.frames as f64).sqrt() as f32;
            self.peak.tonality = (self.tone / self.frames as f64) as f32;
        }
        self.peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform_view::{WaveView, render_waveform_layers};
    use std::time::Instant;

    #[test]
    fn waveform_resident_levels_preserve_transients_at_edges_and_partial_tail() {
        let base = WaveformData {
            sample_rate: 1000,
            channels: 2,
            frames: 205,
            samples_per_pixel: 2,
            peaks: (0..2)
                .map(|ch| {
                    (0..103)
                        .map(|i| {
                            let v = if i == 19 || (i == 102 && ch == 1) {
                                1.0
                            } else {
                                0.1
                            };
                            WaveformPeak {
                                min: -v,
                                max: v,
                                rms: v,
                                ..Default::default()
                            }
                        })
                        .collect()
                })
                .collect(),
        };
        let resident = ResidentPeaks::new(base);
        let full = resident.viewport(0., 0.205, 1);
        assert_eq!(full.peaks[0][0].max, 1.0);
        assert!((full.peaks[1][0].rms - ((3.0_f32 + 202.0 * 0.01) / 205.0).sqrt()).abs() < 1e-5);
        let left = resident.viewport(0.0, 0.038, 5);
        assert!(left.peaks[0].iter().all(|p| p.max == 0.1));
        let right = resident.viewport(0.040, 0.205, 165);
        assert!(right.peaks[0].iter().all(|p| p.max == 0.1));
        assert_eq!(right.peaks[1][164].max, 1.0);
        let tail = resident.viewport(0.204, 0.205, 64);
        assert!(tail.peaks[1].iter().all(|p| p.max == 1.0));
        for channels in [1, 2, 6, 32, 256] {
            let frames = 4_000_000_017_u64;
            let req = source_request(frames, channels);
            let columns = frames.div_ceil(u64::from(req.samples_per_pixel));
            assert!(
                columns <= MAX_COLUMNS as u64 && columns * u64::from(channels) <= MAX_PEAKS as u64
            );
        }
    }

    #[test]
    fn waveform_sample_zoom_connects_actual_points_without_peak_loss_or_spill() {
        let data = WaveformData {
            sample_rate: 1000,
            channels: 1,
            frames: 5,
            samples_per_pixel: 1,
            peaks: vec![
                [-0.9, 0., 1., -0.5, 0.9]
                    .into_iter()
                    .map(|v| WaveformPeak {
                        min: v,
                        max: v,
                        ..Default::default()
                    })
                    .collect(),
            ],
        };
        let resident = ResidentPeaks::new(data);
        let zoomed = resident.viewport(0.001, 0.004, 12);
        let p = &zoomed.peaks[0];
        assert_eq!(
            (p[0].max, p[4].max, p[6].max, p[8].max, p[11].max),
            (0., 0.5, 1., 0.25, -0.5)
        );
        assert_eq!(resident.viewport(0.001, 0.004, 1).peaks[0][0].max, 1.);
    }

    #[test]
    fn waveform_continuous_zoom_renders_complete_stereo_views() {
        let columns = MAX_COLUMNS;
        let rate = 48000;
        let spp = 24;
        let frames = columns as u64 * u64::from(spp);
        let duration = frames as f64 / f64::from(rate);
        let lane = (0..columns)
            .map(|i| {
                let v = 0.25 + (i % 101) as f32 / 150.;
                WaveformPeak {
                    min: -v,
                    max: v,
                    rms: v * 0.6,
                    dominant_hz: 440.,
                    tonality: 0.7,
                    ..Default::default()
                }
            })
            .collect::<Vec<_>>();
        let resident = ResidentPeaks::new(WaveformData {
            sample_rate: rate,
            channels: 2,
            frames,
            samples_per_pixel: spp,
            peaks: vec![lane.clone(), lane],
        });
        assert!(resident.refinement(0., duration, 1440).is_none());
        let detail = resident.refinement(0.25, 0.26, 1440).unwrap();
        assert_eq!(
            (
                detail.start_frame,
                detail.end_frame,
                detail.samples_per_pixel
            ),
            (12000, Some(12480), 1)
        );
        assert!(resident.refinement(duration, duration + 1., 1440).is_none());
        for studio in [false, true] {
            let mut samples = Vec::new();
            for i in 0..96 {
                let view = WaveView {
                    zoom: 2_f64.powf(f64::from(i % 32) * 7.0 / 31.0),
                    scroll: f64::from(i) / 96.0,
                    ..Default::default()
                };
                let (a, b) = view.range(duration);
                let start = Instant::now();
                let data = resident.viewport(a, b, 1440);
                let (pixels, mask) = render_waveform_layers(&data, 1440, 96, view, studio);
                samples.push(start.elapsed());
                assert_eq!(pixels.as_bytes().len(), 1440 * 96 * 4);
                assert!(data.peaks.iter().flatten().all(|p| p.max >= 0.25));
                assert_eq!(mask.is_some(), studio);
            }
            samples.sort_unstable();
            eprintln!(
                "resident waveform, 1440x96 stereo, studio={studio}, 96 views: p50={:?}, p95={:?}",
                samples[48], samples[91]
            );
        }
    }
}
