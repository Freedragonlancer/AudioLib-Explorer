// crates/audiolib-dsp/src/synth/bank.rs
//! Periodic frames, spectral morphing and harmonic mip levels.
use super::*;
use rustfft::{FftPlanner, num_complex::Complex64 as C};

pub(super) const N: usize = 2048;
const HALF: usize = N / 2;
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Morph {
    #[default]
    Linear,
    Spectral,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    #[serde(default)]
    harmonics: Vec<f64>,
    #[serde(default)]
    phases: Vec<f64>,
    #[serde(default)]
    samples: Vec<f64>,
    expr: Option<String>,
    #[serde(default)]
    vars: BTreeMap<String, f64>,
}

impl Key {
    fn spectrum(self, quality: Quality, plan: &mut FftPlanner<f64>) -> Result<Vec<C>> {
        ensure!(
            usize::from(!self.harmonics.is_empty())
                + usize::from(!self.samples.is_empty())
                + usize::from(self.expr.is_some())
                == 1,
            "one of harmonics, samples or expr per frame"
        );
        ensure!(
            self.vars.is_empty() || self.expr.is_some(),
            "vars require expr"
        );
        ensure!(self.phases.len() <= self.harmonics.len(), "too many phases");
        if let Some(expr) = self.expr {
            let f = crate::Formula {
                expr,
                to: None,
                vars: self.vars,
            };
            let size = quality.formula_size();
            let bins = spectrum(&f.cycle(size, 0.)?, plan)?;
            // Cross-check the retained band on a fractional offset grid.
            // An aliased high partial does not rotate like its baseband image.
            let shift = 0.38196601125;
            let probe = spectrum(&f.cycle(size, shift)?, plan)?;
            let error = probe
                .iter()
                .enumerate()
                .map(|(h, &v)| {
                    (v - bins[h] * C::from_polar(1., TAU * h as f64 * shift / size as f64))
                        .norm_sqr()
                })
                .sum::<f64>();
            let signal = bins.iter().map(|b| b.norm_sqr()).sum::<f64>();
            ensure!(
                error <= signal * 1e-4 + 1e-20,
                "formula under-resolved, smooth the waveform or reduce harmonic order"
            );
            Ok(bins)
        } else if !self.samples.is_empty() {
            spectrum(&self.samples, plan)
        } else {
            ensure!(self.harmonics.len() < HALF, "maximum 1023 partials");
            let mut spec = vec![C::default(); HALF];
            for (i, v) in self.harmonics.into_iter().enumerate() {
                let phase = self.phases.get(i).copied().unwrap_or_default();
                ensure!(
                    v.abs() <= 128. && phase.abs() <= 1024.,
                    "invalid partial level or phase"
                );
                spec[i + 1] = C::from_polar(v * 0.5, TAU * (phase - 0.25));
            }
            Ok(spec)
        }
    }
}
fn spectrum(raw: &[f64], plan: &mut FftPlanner<f64>) -> Result<Vec<C>> {
    ensure!(
        (2..=65536).contains(&raw.len()) && raw.iter().all(|x| x.abs() <= 1e6),
        "expected 2..65536 finite, bounded samples per cycle"
    );
    let mut data: Vec<_> = raw
        .iter()
        .map(|x| C::new(x / raw.len() as f64, 0.))
        .collect();
    plan.plan_fft_forward(data.len()).process(&mut data);
    data[0] = C::default();
    data.truncate(data.len().div_ceil(2));
    data.resize(HALF, C::default());
    Ok(data)
}

fn morph(a: C, b: C, t: f64, mode: Morph) -> C {
    if matches!(mode, Morph::Linear) || a.norm_sqr() < 1e-25 || b.norm_sqr() < 1e-25 {
        return a + (b - a) * t;
    }
    let phase = a.arg() + (b * a.conj()).arg() * t;
    C::from_polar(a.norm() * (1. - t) + b.norm() * t, phase)
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Alignment {
    Original,
    Fundamental,
    All,
}

fn alignment(align: Option<bool>, mode: Option<Alignment>, default: bool) -> Result<Alignment> {
    ensure!(
        align.is_none() || mode.is_none(),
        "choose align or alignment"
    );
    Ok(mode.unwrap_or(if align.unwrap_or(default) {
        Alignment::Fundamental
    } else {
        Alignment::Original
    }))
}

struct Cycle<const K: usize = 1> {
    levels: Vec<Vec<[f64; K]>>,
}

impl<const K: usize> Cycle<K> {
    fn new(bins: [&[C]; K], plan: &mut FftPlanner<f64>, quality: Quality) -> Self {
        let multiplier = match quality {
            Quality::Preview => 4,
            Quality::High => 8,
            Quality::Ultra => 16,
        };
        let highest = bins
            .iter()
            .filter_map(|b| b.iter().rposition(|x| x.norm_sqr() > 1e-26))
            .max()
            .unwrap_or(1);
        let levels = (0..=highest.next_power_of_two().ilog2())
            .map(|j| {
                let cap = 1usize << j;
                let size = (cap * multiplier).max(64);
                // Phase interpolation weights and table length are shared
                // across the rotations of one spectral interval.
                let mut data = vec![[0.; K]; size];
                for (k, b) in bins.iter().enumerate() {
                    for (row, s) in data.iter_mut().zip(inverse(b, cap, size, plan)) {
                        row[k] = s;
                    }
                }
                data
            })
            .collect();
        Self { levels }
    }

    fn read(&self, phase: f64, band: Band, quality: Quality, weights: &[f64; K]) -> f64 {
        let index = band.level.min(self.levels.len() - 1);
        let read = |j: usize| match quality {
            Quality::Preview => interpolate::<6, K>(&self.levels[j], phase, weights),
            Quality::High => interpolate::<10, K>(&self.levels[j], phase, weights),
            Quality::Ultra => interpolate::<12, K>(&self.levels[j], phase, weights),
        };
        let high = read(index);
        if index == 0 || index != band.level {
            return high;
        }
        let low = read(index - 1);
        low + (high - low) * band.mix
    }
}

// Periodic centred Lagrange interpolation in product form. No divisions
// near an integer knot, no padding between unrelated cycles.
fn interpolate<const T: usize, const K: usize>(
    row: &[[f64; K]],
    phase: f64,
    weights: &[f64; K],
) -> f64 {
    let x = phase * row.len() as f64;
    let centre = x as usize;
    let t = x - centre as f64 + (T / 2 - 1) as f64;
    let mut prefix = [1.; T];
    for i in 1..T {
        prefix[i] = prefix[i - 1] * (t - (i - 1) as f64);
    }
    let mut suffix = 1.;
    let mut out = [0.; K];
    for i in (0..T).rev() {
        let index = (centre + row.len() + 1 + i - T / 2) & (row.len() - 1);
        let coefficient = prefix[i] * suffix * Weights::<T>::VALUES[i];
        for (s, &v) in out.iter_mut().zip(&row[index]) {
            *s += v * coefficient;
        }
        suffix *= t - i as f64;
    }
    out.iter().zip(weights).map(|(v, w)| v * w).sum()
}

struct Weights<const T: usize>;
impl<const T: usize> Weights<T> {
    const VALUES: [f64; T] = {
        let mut w = [1.; T];
        let mut i = 0;
        while i < T {
            let mut j = 0;
            while j < T {
                if i != j {
                    w[i] /= i as f64 - j as f64;
                }
                j += 1;
            }
            i += 1;
        }
        w
    };
}

fn inverse(bins: &[C], cap: usize, size: usize, plan: &mut FftPlanner<f64>) -> Vec<f64> {
    let mut buf = vec![C::default(); size];
    for k in 1..=cap.min(bins.len() - 1) {
        buf[k] = bins[k];
        buf[size - k] = bins[k].conj();
    }
    plan.plan_fft_inverse(size).process(&mut buf);
    buf.into_iter().map(|v| v.re).collect()
}

#[derive(Clone, Copy)]
struct Band {
    level: usize,
    mix: f64,
}
impl Band {
    fn new(step: f64) -> Self {
        let available = (0.49 / step.abs().max(1e-12)).max(1.);
        let level = available.log2().floor() as usize;
        Self {
            level,
            mix: available / (1usize << level) as f64 - 1.,
        }
    }
}

const KNOTS: usize = 12;
fn knot(i: usize) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * i as f64 / (KNOTS - 1) as f64).cos()
}

// Cache one adjacent pair only. On rapid jumps and for sparse inputs use
// the Fourier sum directly. Dense scans amortize the FFTs over many ticks.
struct Spectral {
    keys: Vec<Vec<C>>,
    active: Vec<usize>,
    pair: usize,
    ticks: usize,
    knots: Option<Cycle<KNOTS>>,
    positions: [f64; KNOTS],
    weights: [f64; KNOTS],
}
impl Spectral {
    fn prepare(&mut self, y: f64, quality: Quality) {
        let pair = (y as usize).min(self.keys.len() - 2);
        if self.pair != pair {
            self.pair = pair;
            self.ticks = 0;
            self.knots = None;
            self.active.clear();
            self.active.extend((1..HALF).filter(|&i| {
                self.keys[pair][i]
                    .norm_sqr()
                    .max(self.keys[pair + 1][i].norm_sqr())
                    > 1e-26
            }));
        }
        self.ticks += 1;
        if self.active.len() > 12 && self.ticks == 256 {
            let mut plan = FftPlanner::new();
            let bins = self
                .positions
                .map(|t| between(&self.keys, pair, t, Morph::Spectral));
            self.knots = Some(Cycle::new(
                bins.each_ref().map(|b| b.as_slice()),
                &mut plan,
                quality,
            ));
        }
        if self.knots.is_none() {
            return;
        }
        // Barycentric Chebyshev interpolation of the complex rotation on
        // this interval only. Each partial rotates by at most pi radians.
        let mut sum = 0.;
        for i in 0..KNOTS {
            let d = (y - pair as f64) - self.positions[i];
            if d.abs() < 1e-14 {
                self.weights.fill(0.);
                self.weights[i] = 1.;
                return;
            }
            let w = if i == 0 || i + 1 == KNOTS { 0.5 } else { 1. };
            self.weights[i] = if i % 2 == 0 { w / d } else { -w / d };
            sum += self.weights[i];
        }
        for w in &mut self.weights {
            *w /= sum;
        }
    }
    fn sample(&self, phase: f64, y: f64, band: Band, quality: Quality) -> f64 {
        if let Some(cycle) = &self.knots {
            return cycle.read(phase, band, quality, &self.weights);
        }
        let cap = 1usize << band.level;
        let mut sum = 0.;
        for &h in &self.active {
            if h > cap {
                break;
            }
            let v = morph(
                self.keys[self.pair][h],
                self.keys[self.pair + 1][h],
                y - self.pair as f64,
                Morph::Spectral,
            );
            let w = if h > 1 && h > cap / 2 { band.mix } else { 1. };
            let (s, c) = (TAU * phase * h as f64).sin_cos();
            sum += 2. * w * (v.re * c - v.im * s);
        }
        sum
    }
}

fn between(keys: &[Vec<C>], lo: usize, t: f64, mode: Morph) -> Vec<C> {
    let hi = (lo + 1).min(keys.len() - 1);
    keys[lo]
        .iter()
        .zip(&keys[hi])
        .map(|(&a, &b)| morph(a, b, t, mode))
        .collect()
}

pub(super) struct Bank {
    linear: Vec<Cycle>,
    spectral: Option<Spectral>,
    packed: Vec<Frame>,
    quality: Quality,
    pub count: usize,
}

impl Bank {
    pub fn packed(self) -> Vec<Frame> {
        self.packed
    }
    pub fn prepare(&mut self, position: f64) {
        if let Some(s) = &mut self.spectral {
            s.prepare(position * (self.count - 1) as f64, self.quality);
        }
    }
    pub fn sample(&self, phase: f64, position: f64, step: f64) -> f64 {
        let phase = phase.rem_euclid(1.);
        let y = position * (self.count - 1) as f64;
        let band = Band::new(step);
        if let Some(s) = &self.spectral {
            return s.sample(phase, y, band, self.quality);
        }
        let row = y as usize;
        let a = self.linear[row].read(phase, band, self.quality, &[1.]);
        if row + 1 == self.count {
            return a;
        }
        let b = self.linear[row + 1].read(phase, band, self.quality, &[1.]);
        a + (b - a) * (y - row as f64)
    }
}

pub(super) fn build(
    wave: Wave,
    export: Option<usize>,
    quality: Quality,
    load: &mut Loader<'_>,
    report: &mut Value,
    check: &Check<'_>,
) -> Result<Bank> {
    let mut plan = FftPlanner::new();
    let mut mode = Morph::Linear;
    let mut align = Alignment::Original;
    let mut spectra = match wave {
        Wave::Harmonic { harmonics, phases } => vec![
            Key {
                harmonics,
                phases,
                samples: vec![],
                expr: None,
                vars: BTreeMap::new(),
            }
            .spectrum(quality, &mut plan)?,
        ],
        Wave::Formula { expr, vars } => vec![
            Key {
                harmonics: vec![],
                phases: vec![],
                samples: vec![],
                expr: Some(expr),
                vars,
            }
            .spectrum(quality, &mut plan)?,
        ],
        Wave::Wavetable {
            frames,
            input,
            morph,
            align: a,
            alignment: selection,
        } => {
            align = alignment(a, selection, false)?;
            mode = morph;
            ensure!(
                frames.is_empty() == input.is_some() && frames.len() <= 256,
                "choose 1..256 frames or a packed WAV"
            );
            if let Some(input) = input {
                let clip = load(&input)?;
                ensure!(
                    !clip.samples.is_empty()
                        && clip.samples.len().is_multiple_of(N)
                        && clip.samples.len() <= N * 256,
                    "packed wavetable requires 1..256 cycles of 2048 samples"
                );
                clip.samples
                    .chunks_exact(N)
                    .map(|s| spectrum(s, &mut plan))
                    .collect::<Result<Vec<_>>>()?
            } else {
                frames
                    .into_iter()
                    .map(|k| {
                        check()?;
                        k.spectrum(quality, &mut plan)
                    })
                    .collect::<Result<Vec<_>>>()?
            }
        }
        Wave::Resynthesis {
            input,
            root_hz,
            frame_count,
            morph,
            follow_level,
            align: a,
            alignment: selection,
        } => {
            align = alignment(a, selection, true)?;
            mode = morph;
            let clip = load(&input)?;
            let cycles = extract::cycles(
                clip,
                root_hz,
                frame_count.unwrap_or(32),
                follow_level.unwrap_or(true),
                quality,
                report,
                check,
            )?;
            cycles
                .iter()
                .map(|s| spectrum(s, &mut plan))
                .collect::<Result<Vec<_>>>()?
        }
        Wave::Saw {} | Wave::Pulse {} | Wave::Sine {} | Wave::Triangle {} => {
            let mut coeff = vec![C::default(); HALF];
            for (i, v) in coeff.iter_mut().enumerate().skip(1) {
                let h = i as f64;
                v.im = match wave {
                    Wave::Sine {} if i == 1 => -0.5,
                    // Playback uses the difference between two shifted saws
                    // for PWM. A standalone table needs the actual square.
                    Wave::Pulse {} if export.is_some() => {
                        if i % 2 == 1 {
                            -2. / (std::f64::consts::PI * h)
                        } else {
                            0.
                        }
                    }
                    Wave::Saw {} | Wave::Pulse {} => 1. / (std::f64::consts::PI * h),
                    Wave::Triangle {} if i % 2 == 1 => {
                        -4. * (TAU * h / 4.).sin() / (std::f64::consts::PI * h).powi(2)
                    }
                    _ => 0.,
                };
            }
            vec![coeff]
        }
        _ => bail!("a periodic waveform is required"),
    };
    for bins in &mut spectra {
        match align {
            Alignment::Original => {}
            Alignment::All => {
                for v in bins {
                    *v = C::new(0., -v.norm());
                }
            }
            Alignment::Fundamental if bins[1].norm() > 1e-9 => {
                let offset = -TAU * 0.25 - bins[1].arg();
                for (k, v) in bins.iter_mut().enumerate() {
                    *v *= C::from_polar(1., k as f64 * offset);
                }
            }
            Alignment::Fundamental => {}
        }
    }
    let count = export.unwrap_or(spectra.len());
    let mut bank = Bank {
        linear: vec![],
        spectral: None,
        packed: vec![],
        quality,
        count,
    };
    // Use the same dense peak grid for every quality and every key. This
    // avoids gain changes when a high harmonic falls between packed samples.
    let mut peak = 0f64;
    for bins in &spectra {
        check()?;
        for x in inverse(bins, HALF - 1, 8 * N, &mut plan) {
            peak = peak.max(x.abs());
        }
    }
    ensure!(
        peak > 1e-10 && peak.is_finite(),
        "waveform has no AC energy"
    );
    let divisor = peak.max(1.);
    for v in spectra.iter_mut().flatten() {
        *v /= divisor;
    }
    report["source_cycles"] = json!(spectra.len());
    report["cycles"] = json!(count);
    report["scale_divisor"] = json!(divisor);
    report["alignment"] = json!(align);
    if export.is_some() {
        for row in 0..count {
            check()?;
            let y = (spectra.len() - 1) as f64 * row as f64 / (count - 1).max(1) as f64;
            let bins = between(&spectra, y as usize, y - y.floor(), mode);
            bank.packed.extend(
                inverse(&bins, HALF - 1, N, &mut plan)
                    .into_iter()
                    .map(|v| [v; 2]),
            );
        }
    } else if matches!(mode, Morph::Spectral) && count > 1 {
        bank.spectral = Some(Spectral {
            keys: spectra,
            active: vec![],
            pair: usize::MAX,
            ticks: 0,
            knots: None,
            positions: std::array::from_fn(knot),
            weights: [0.; KNOTS],
        });
    } else {
        for bins in spectra {
            check()?;
            bank.linear.push(Cycle::new([&bins], &mut plan, quality));
        }
    }
    Ok(bank)
}
