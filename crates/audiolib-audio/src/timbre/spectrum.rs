// crates/audiolib-audio/src/timbre/spectrum.rs
//! Share each short-time spectrum across Mel features, peak/noise cues and autocorrelation.
use super::{AtomicBool, Error, Feature, Ordering, Result, TICK};
use audiolib_core::timbre::{BASE_DIMS, DIMS};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::sync::Arc;
const N: usize = 512;
const LEN: usize = 400;
const BANDS: usize = 48;
const EPS: f32 = 1e-18;
pub(super) struct Processor {
    fft: Arc<dyn Fft<f32>>,
    ifft: Arc<dyn Fft<f32>>,
    window: [f32; LEN],
    filters: Vec<Vec<(usize, f32)>>,
    dct: [[f32; BANDS]; 20],
    scratch: Vec<Complex32>,
}
struct Frame {
    mel: [f32; BANDS],
    rms: f32,
    peak: usize,
    contrast: f32,
    peak_hz: f32,
    brightness: f32,
    roughness: f32,
    flat: f32,
    ac: f32,
    flux: f32,
}
fn normalize(z: &mut [f32], weight: f32) {
    let scale = weight / z.iter().map(|x| x * x).sum::<f32>().sqrt().max(EPS);
    z.iter_mut().for_each(|x| *x *= scale);
}
impl Processor {
    pub(super) fn new() -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(N);
        let ifft = planner.plan_fft_inverse(N);
        let mel = |hz: f32| (1. + hz / 700.).ln();
        let step = (mel(7600.) - mel(40.)) / 49.;
        let filters = (0..=N / 2)
            .map(|k| {
                let m = (mel(k as f32 * 31.25) - mel(40.)) / step;
                (0..BANDS)
                    .filter_map(|b| {
                        let w = 1. - (m - (b + 1) as f32).abs();
                        (w > 0.).then_some((b, w))
                    })
                    .collect()
            })
            .collect();
        let scratch = vec![
            Complex32::default();
            fft.get_inplace_scratch_len()
                .max(ifft.get_inplace_scratch_len())
        ];
        Self {
            fft,
            ifft,
            filters,
            dct: std::array::from_fn(|k| {
                std::array::from_fn(|i| {
                    let phase =
                        std::f32::consts::PI * (k + 1) as f32 * (i as f32 + 0.5) / BANDS as f32;
                    phase.cos() * (2. / BANDS as f32).sqrt()
                })
            }),
            scratch,
            window: std::array::from_fn(|i| {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / LEN as f32).cos()
            }),
        }
    }
    fn frame(&mut self, x: &[f32], prev: &mut [f32; 257]) -> Frame {
        let mut buf = [Complex32::default(); N];
        let dc = x.iter().sum::<f32>() / x.len() as f32;
        let shift = (LEN - x.len()) / 2;
        for (i, &v) in x.iter().enumerate() {
            buf[shift + i].re = (v - dc) * self.window[shift + i];
        }
        self.fft.process_with_scratch(&mut buf, &mut self.scratch);
        let mut power = [0.; 257];
        let mut mel = [0.; BANDS];
        let mut peak = 1;
        for k in 1..=256 {
            power[k] = buf[k].norm_sqr();
            if power[k] > power[peak] {
                peak = k
            }
            for &(band, w) in &self.filters[k] {
                mel[band] += power[k] * w;
            }
        }
        let total = power.iter().sum::<f32>().max(EPS);
        let rms = total.sqrt();
        let mut dot = 0.;
        for (i, v) in power.iter().enumerate() {
            let m = v.sqrt() / rms;
            dot += prev[i] * m;
            prev[i] = m;
        }
        let lobe = |r| &power[peak.saturating_sub(r).max(1)..=(peak + r).min(256)];
        let main = lobe(2);
        let wide = lobe(12);
        let local = main.iter().sum::<f32>();
        let noise = (wide.iter().sum::<f32>() - local) / (wide.len() - main.len()) as f32;
        let contrast = ((local - noise * main.len() as f32) / total).clamp(0., 1.);
        let mut flat = 0.;
        for edge in [1, 9, 17, 33, 65, 129, 257].windows(2) {
            let bins = &power[edge[0]..edge[1]];
            let log = bins
                .iter()
                .map(|&x| (x / total).max(1e-12).ln())
                .sum::<f32>();
            flat += bins.len() as f32 * (log / bins.len() as f32).exp();
        }
        // Fit a parabola on log power to improve pitch precision between FFT bins.
        let delta = if (1..256).contains(&peak) {
            let [a, b, c] =
                [power[peak - 1], power[peak], power[peak + 1]].map(|v| v.max(EPS).ln());
            (0.5 * (a - c) / (a - 2. * b + c).min(-1e-6)).clamp(-0.5, 0.5)
        } else {
            0.
        };
        let peak_hz = (peak as f32 + delta) * 31.25;
        let brightness = power
            .iter()
            .enumerate()
            .map(|(k, x)| k as f32 * x)
            .sum::<f32>()
            / (total * 256.);
        // Energy in competing adjacent bands is a proxy for texture, not a loudness measure.
        let roughness =
            mel.windows(2).map(|p| p[0].min(p[1])).sum::<f32>() / mel.iter().sum::<f32>().max(EPS);
        for (i, b) in buf.iter_mut().enumerate() {
            *b = Complex32::new(power[i.min(N - i)], 0.);
        }
        self.ifft.process_with_scratch(&mut buf, &mut self.scratch);
        let ac = buf[16..167].iter().map(|x| x.re).fold(0., f32::max) / buf[0].re.max(EPS);
        Frame {
            mel,
            rms,
            peak,
            contrast,
            peak_hz,
            brightness,
            roughness,
            flat,
            ac: ac.clamp(0., 1.),
            flux: (1. - dot).clamp(0., 1.),
        }
    }
    pub(super) fn extract(&mut self, x: &[f32], cancel: &AtomicBool) -> Result<Option<Feature>> {
        let mut prev = [0.; 257];
        let mut frames = vec![];
        for pos in (0..x.len()).step_by(TICK) {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            frames.push(self.frame(&x[pos..(pos + LEN).min(x.len())], &mut prev));
            if pos + LEN >= x.len() {
                break;
            }
        }
        let max = frames.iter().map(|f| f.rms).fold(0., f32::max);
        if max <= 1e-7 {
            return Ok(None);
        }
        let mut lo = 0;
        let mut hi = frames.len();
        let trim = frames.iter().map(|f| f.rms * f.rms).sum::<f32>() * 0.005;
        let mut rem = trim;
        while lo + 1 < hi && frames[lo].rms.powi(2) < rem {
            rem -= frames[lo].rms.powi(2);
            lo += 1;
        }
        rem = trim;
        while hi > lo + 1 && frames[hi - 1].rms.powi(2) < rem {
            rem -= frames[hi - 1].rms.powi(2);
            hi -= 1;
        }
        let frames = &frames[lo.saturating_sub(1)..(hi + 1).min(frames.len())];
        let mut features = [0f32; BASE_DIMS];
        let n = frames.len().max(12);
        let mut bins = [[0u32; 3]; 8];
        let mut pitched = vec![];
        for i in 0..n {
            let j = i * frames.len() / n;
            let f = &frames[j];
            let part = i * 4 / n;
            for (b, &p) in f.mel.iter().enumerate() {
                let v = (p / (max * max)).max(1e-12).powf(0.32);
                features[b] += v;
                features[48 + part * 48 + b] += v;
                features[252 + b] += v * v;
            }
            features[240 + i * 12 / n] += f.rms;
            features[300] += f.ac * f.rms;
            features[301] += f.flux * f.rms;
            features[302] += (1. - f.ac) * f.rms;
            features[303] += (1. - f.flux) * f.rms;
            if f.rms < max * 0.03162 {
                continue;
            }
            let stable = j >= 2
                && j + 2 < frames.len()
                && frames[j - 2..=j + 2].windows(2).all(|w| {
                    w[0].peak.abs_diff(w[1].peak) <= 1
                        && w[0].rms >= max * 0.03162
                        && w[1].rms >= max * 0.03162
                });
            let bin = &mut bins[i * 8 / n];
            bin[0] += 1;
            if stable && f.flat <= 0.28 && ((f.contrast >= 0.26 && f.ac >= 0.42) || f.ac >= 0.7) {
                bin[1] += 1;
                pitched.push(f.peak_hz.round() as u16);
            } else if f.flat >= 0.41 && f.contrast <= 0.26 && f.ac <= 0.32 {
                bin[2] += 1;
            }
        }
        for b in 0..BANDS {
            features[252 + b] = (features[252 + b] / n as f32 - (features[b] / n as f32).powi(2))
                .max(0.)
                .sqrt();
        }
        for (range, w) in [
            (0..48, 0.70),
            (48..240, 0.52),
            (240..252, 0.27),
            (252..300, 0.35),
            (300..304, 0.49),
        ] {
            normalize(&mut features[range], w);
        }
        let peak_hz = if pitched.len() >= 3 {
            let mid = pitched.len() / 2;
            *pitched.select_nth_unstable(mid).1
        } else {
            0
        };
        let scale = 255. / features.iter().copied().fold(EPS, f32::max);
        let mut values = Vec::with_capacity(DIMS);
        values.extend(features.map(|x| (x * scale).round() as u8));
        self.describe(frames, max, &mut values);
        Ok(Some(Feature {
            values,
            duration_ms: (frames.len() * 10) as u32,
            peak_hz,
            tone: bins.map(|[d, t, n]| {
                let fraction = |v: u32| (15 * v + d / 2).checked_div(d).unwrap_or(15) as u8;
                fraction(t) << 4 | fraction(n)
            }),
        }))
    }
}

impl Processor {
    /// Store each new quantity with a fixed scale so an event's peak never changes another unit.
    fn describe(&self, frames: &[Frame], max: f32, out: &mut Vec<u8>) {
        let byte = |x: f32| (255. * x.clamp(0., 1.)).round() as u8;
        let mut sum = [0f32; 20];
        let mut square = [0f32; 20];
        let mut weight = 0.;
        let mut pitch = [[0f32; 2]; 12];
        let mut harmonic = [[0f32; 2]; 8];
        let mut colour = [[0f32; 3]; 4];
        let mut transients = [0f32; 4];
        let mut prev = 0.;
        let n = frames.len().max(12);
        for i in 0..n {
            let f = &frames[i * frames.len() / n];
            let amplitude = f.rms / max;
            let t = i * 4 / n;
            let onset = (amplitude - prev).max(0.);
            prev = amplitude;
            if amplitude < 0.01 {
                continue;
            }
            let w = amplitude.sqrt();
            let logs = f.mel.map(|x| (x / (max * max)).max(1e-9).ln());
            // DCT-II over log Mel power, dropping the gain-dependent zeroth coefficient.
            for ((s, ss), basis) in sum.iter_mut().zip(&mut square).zip(&self.dct) {
                let v = logs.iter().zip(basis).map(|(l, d)| l * d).sum::<f32>();
                *s += w * v;
                *ss += w * v * v;
            }
            weight += w;
            if f.ac > 0.48 || f.contrast > 0.32 {
                let p = &mut pitch[i * 12 / n];
                p[0] += w * f.peak_hz.max(31.25).log2();
                p[1] += w;
            }
            let h = &mut harmonic[i * 8 / n];
            h[0] += w * (0.65 * f.ac + 0.35 * f.contrast);
            h[1] += w;
            colour[t][0] += w * f.brightness.sqrt();
            colour[t][1] += w * f.roughness;
            colour[t][2] += w;
            transients[t] += onset + 0.5 * amplitude * f.flux;
        }
        let means = sum.map(|v| v / weight.max(EPS));
        out.extend(means.map(|v| byte(0.5 + 0.5 * (v / 12.).tanh())));
        out.extend(
            square
                .iter()
                .zip(means)
                .map(|(q, m)| byte((q / weight.max(EPS) - m * m).max(0.).sqrt() / 12.)),
        );
        // Zero marks unvoiced bins. Leave a guard band against 4-bit residual noise.
        out.extend(pitch.map(|[s, w]| {
            if w > 0. {
                (32. + 223. * ((s / w - 31.25f32.log2()) / 8.).clamp(0., 1.)).round() as u8
            } else {
                0
            }
        }));
        out.extend(harmonic.map(|[x, w]| byte(x / w.max(EPS))));
        for edge in [false, true] {
            for k in 0..4 {
                let j = (k * 3).min(frames.len() - 1);
                let idx = if edge { frames.len() - 1 - j } else { j };
                out.push(byte(frames[idx].rms / max));
            }
        }
        for channel in 0..2 {
            out.extend(colour.map(|v| byte(v[channel] / v[2].max(EPS))));
        }
        out.extend(transients.map(|x| byte((x * 8. / n as f32).sqrt())));
        debug_assert_eq!(out.len(), DIMS);
    }
}
