// crates/audiolib-dsp/src/synth/extract.rs
//! Pitch-guided cycle extraction. Unpitched material can use an explicit root.
use super::*;
use rustfft::{FftPlanner, num_complex::Complex64 as C};

// Normalised autocorrelation without source decimation. Zero padding
// gives linear correlation without folding the ends of the window together.
fn candidate(x: &[f64], fs: f64) -> Option<(f64, f64)> {
    let n = x.len();
    let dc = x.iter().sum::<f64>() / n as f64;
    let mut sum = vec![0.; n + 1];
    let mut data = vec![C::default(); (2 * n).next_power_of_two()];
    for (i, &v) in x.iter().enumerate() {
        data[i].re = v - dc;
        sum[i + 1] = sum[i] + (v - dc).powi(2);
    }
    if sum[n] < 1e-18 {
        return None;
    }
    let mut plan = FftPlanner::new();
    plan.plan_fft_forward(data.len()).process(&mut data);
    let size = data.len() as f64;
    for v in &mut data {
        *v = C::new(v.norm_sqr() / size, 0.);
    }
    plan.plan_fft_inverse(data.len()).process(&mut data);
    let max_lag = ((fs / 32.).ceil() as usize).min(n / 3);
    let corr = |i: usize| 2. * data[i].re / (sum[n] - sum[i] + sum[n - i]).max(1e-30);
    let mut peaks = vec![];
    let mut best = 0f64;
    for i in ((fs / 1800.).round() as usize).max(2)..=max_lag {
        let (l, m, r) = (corr(i - 1), corr(i), corr(i + 1));
        if m <= l || m < r {
            continue;
        }
        let offset = 0.5 * (l - r) / (l - 2. * m + r);
        let hz = fs / (i as f64 + offset);
        let score = (m + 0.25 * (r - l) * offset).min(1.);
        if (31.98..=1800.5).contains(&hz) && score >= 0.65 {
            peaks.push((hz, score));
            best = best.max(score);
        }
    }
    // Prefer the shortest near-optimal period, not just the first local
    // maximum. A faint fundamental can be masked by a louder second partial.
    let (hz, score) = peaks.into_iter().find(|p| p.1 >= best - 0.003)?;
    // A pure tone above the detector's range repeats at every submultiple.
    // Require evidence at the selected fundamental before calling it a root.
    let mut bin = C::default();
    for (i, &v) in x.iter().enumerate() {
        let window = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        bin += C::from_polar((v - dc) * window, TAU * hz * i as f64 / fs);
    }
    (bin.norm_sqr() > 1e-5 * n as f64 * sum[n]).then_some((hz, score))
}

fn estimate(x: &[f64], rate: u32, kernel: &Kernel, check: &Check<'_>) -> Result<(f64, f64)> {
    ensure!(
        x.len() >= 64,
        "selection too short for pitch detection, provide root_hz"
    );
    let n = ((rate as usize * 12) / 100).min(x.len());
    let energy = |s: &[f64]| s.iter().map(|v| v * v).sum::<f64>();
    let mut windows = (0..=x.len() - n)
        .step_by(n / 4)
        .map(|i| (i, energy(&x[i..i + n])))
        .collect::<Vec<_>>();
    windows.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut starts = Vec::new();
    let mut votes = Vec::new();
    for (i, power) in windows {
        if power == 0. || starts.len() == 3 {
            break;
        }
        if starts.iter().any(|&j| i.abs_diff(j) < n / 2) {
            continue;
        }
        starts.push(i);
        check()?;
        // A 1.75 kHz tone in an 8 kHz recording has fewer than five
        // samples per period. Refine the grid before comparing peaks.
        let factor = 48000usize.div_ceil(rate as usize);
        let vote = if factor > 1 {
            let guard = kernel.half.min(n / 8);
            let fine: Vec<_> = (guard * factor..(n - guard) * factor)
                .map(|j| kernel.read(x, i as f64 + j as f64 / factor as f64, n as f64))
                .collect();
            candidate(&fine, rate as f64 * factor as f64)
        } else {
            candidate(&x[i..i + n], rate as f64)
        };
        if let Some(v) = vote {
            votes.push(v);
        }
    }
    let agreement = |hz: f64| {
        votes
            .iter()
            .filter(|p| (p.0 / hz - 1.).abs() < 0.02)
            .count()
    };
    let &(hz, score) = votes
        .iter()
        .max_by(|a, b| {
            agreement(a.0)
                .cmp(&agreement(b.0))
                .then(a.1.total_cmp(&b.1))
        })
        .context("no stable pitch detected, choose a steady region or supply root_hz")?;
    ensure!(
        agreement(hz) * 2 > votes.len(),
        "inconsistent pitch, choose a steady region or supply root_hz"
    );
    Ok((hz, score))
}

// DC-normalised polyphase windowed sinc. Interpolate adjacent coefficient
// rows instead of quantising the fractional position to the nearest phase.
struct Kernel {
    rows: Vec<Vec<f64>>,
    half: usize,
}
impl Kernel {
    const PHASES: usize = 2048;
    fn new(taps: usize) -> Self {
        let half = taps / 2;
        let rows = (0..=Self::PHASES)
            .map(|i| {
                let fraction = i as f64 / Self::PHASES as f64;
                let mut row = (0..taps)
                    .map(|j| {
                        let d = j as f64 + 1. - half as f64 - fraction;
                        crate::up::sinc(d) * crate::up::window(d / half as f64)
                    })
                    .collect::<Vec<_>>();
                let sum = row.iter().sum::<f64>();
                for v in &mut row {
                    *v /= sum;
                }
                row
            })
            .collect();
        Self { rows, half }
    }
    fn read(&self, x: &[f64], t: f64, period: f64) -> f64 {
        let pos = t.fract() * Self::PHASES as f64;
        let row = (pos as usize).min(Self::PHASES - 1);
        let alpha = pos - row as f64;
        let start = t as isize + 1 - self.half as isize;
        let wrap = period.round() as isize;
        self.rows[row]
            .iter()
            .zip(&self.rows[row + 1])
            .enumerate()
            .map(|(i, (&a, &b))| {
                let index = start + i as isize;
                // Only minimal selections need periodic extension. Never read
                // outside the clip authorised by the caller.
                let j = if index < 0 {
                    index.rem_euclid(wrap)
                } else if index >= x.len() as isize {
                    let end = x.len() as isize;
                    end - wrap + (index - end).rem_euclid(wrap)
                } else {
                    index
                };
                x[j as usize] * (a + (b - a) * alpha)
            })
            .sum()
    }
}

pub(super) fn cycles(
    clip: Recording,
    root: Option<f64>,
    count: usize,
    follow: bool,
    quality: Quality,
    report: &mut Value,
    check: &Check<'_>,
) -> Result<Vec<Vec<f64>>> {
    ensure!((1..=256).contains(&count), "frame_count must be 1..256");
    let x = clip.samples;
    let rate = clip.sample_rate;
    ensure!(
        (8000..=384000).contains(&rate)
            && x.len() >= 5
            && x.len() <= 8_388_608
            && x.iter().all(|v| v.abs() <= 1e6),
        "invalid source selection"
    );
    let kernel = Kernel::new(quality.taps());
    let hz = if let Some(hz) = root {
        hz
    } else {
        let (hz, score) = estimate(&x, rate, &kernel, check)?;
        report["period_correlation"] = json!(score);
        hz
    };
    let period = rate as f64 / hz;
    ensure!(
        (4.0..=65536.).contains(&period) && period <= (x.len() - 1) as f64,
        "need a complete cycle plus one sample at root_hz"
    );
    report["root_hz"] = json!(hz);
    report["source_frames"] = json!(x.len());
    report["source_rate"] = json!(rate);
    let space = (x.len() - 1) as f64 - period;
    let margin = (kernel.half as f64).min(space / 8.);
    // Long periods are analysed above 2048, then Fourier truncated in
    // bank::spectrum. Never decimate a source without a low-pass stage.
    let size = bank::N.max((period.ceil() as usize).next_power_of_two());
    report["sinc_taps"] = json!(quality.taps());
    let mut result = Vec::with_capacity(count);
    for k in 0..count {
        check()?;
        let fraction = if count == 1 {
            0.5
        } else {
            k as f64 / (count - 1) as f64
        };
        let start = margin + (space - 2. * margin) * fraction;
        let mut frame: Vec<_> = (0..size)
            .map(|i| kernel.read(&x, start + period * i as f64 / size as f64, period))
            .collect();
        let dc = frame.iter().sum::<f64>() / frame.len() as f64;
        let mut peak = 0f64;
        for v in &mut frame {
            *v -= dc;
            peak = peak.max(v.abs());
        }
        if !follow && peak > 1e-8 {
            for v in &mut frame {
                *v /= peak
            }
        }
        result.push(frame);
    }
    Ok(result)
}
