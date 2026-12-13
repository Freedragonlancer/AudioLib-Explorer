// crates/audiolib-dsp/src/dispersion.rs
//! Frequency-dependent arrival time. See doc/dsp/Bass_Drop.md for the
//! integration convention, endpoint smoothing and verification procedure.
use super::{Frame, Settings, filter::AllPass};
use rustfft::{Fft, FftPlanner, num_complex::Complex64 as C};
use std::{f64::consts::TAU, sync::Arc};

pub(super) enum Dispersion {
    Cascade(AllPass),
    Linear(Box<Convolver>),
}

impl Dispersion {
    pub fn new(s: &Settings, rate: usize, os: usize) -> Self {
        if s.get("mode") == 1. {
            Self::Cascade(AllPass::new(
                (rate * os) as f64,
                s.get("frequency_hz"),
                s.get("q"),
                s.get("stages") as usize,
            ))
        } else {
            Self::Linear(Box::new(Convolver::new(s, rate, os)))
        }
    }
    pub fn latency(&self) -> usize {
        match self {
            Self::Linear(c) => c.delay,
            Self::Cascade(_) => 0,
        }
    }
    pub fn host_delay(rate: usize) -> usize {
        guard(rate) + block_len(rate)
    }
    pub fn tick(&mut self, x: Frame) -> Frame {
        match self {
            Self::Linear(c) => c.tick(x),
            Self::Cascade(c) => c.tick(x),
        }
    }
    pub fn reset(&mut self) {
        match self {
            Self::Linear(c) => c.reset(),
            Self::Cascade(c) => c.reset(),
        }
    }
}

// Keep the block length and pre-roll in whole host samples. Both modes
// report the same host delay so cold project recall can change modes.
fn block_len(rate: usize) -> usize {
    (rate / 100).next_power_of_two()
}
fn guard(rate: usize) -> usize {
    (rate * 128).div_ceil(1000)
}

// Integral of a positive ramp rounded over [-w, w]. Its second derivative
// goes continuously from 0 to 1. The difference of two such ramps gives
// a precisely affine group delay away from the two joins.
fn ramp_area(x: f64, w: f64) -> f64 {
    if x <= -w {
        0.
    } else if x >= w {
        0.5 * x * x + w * w / 6.
    } else {
        (x + w).powi(3) / (12. * w)
    }
}

struct Sweep {
    lo: f64,
    hi: f64,
    span: f64,
    up: bool,
}
impl Sweep {
    fn phase(&self, f: f64) -> f64 {
        let width = self.hi - self.lo;
        let w = (0.9 * self.lo).min(width * 0.12).min(16.);
        let area = if f >= self.hi + w {
            f - (self.hi + self.lo) * 0.5
        } else {
            (ramp_area(f - self.lo, w) - ramp_area(f - self.hi, w)) / width
        };
        -TAU * self.span * if self.up { area } else { f - area }
    }
    fn impulse(&self, fs: usize, guard: usize, planner: &mut FftPlanner<f64>) -> Vec<C> {
        let length = (self.span * fs as f64).ceil() as usize + 2 * guard;
        let n = length.next_power_of_two();
        let mut ir = vec![C::default(); n];
        // Bring the residual phase to a real Nyquist value with a tiny
        // delay correction above fs/4 (outside the original signal band).
        let end = self.phase(fs as f64 * 0.5);
        let remainder = end - TAU * (end / TAU).round();
        for k in 0..=n / 2 {
            let t = (4. * k as f64 / n as f64 - 1.).max(0.);
            let phase =
                self.phase(k as f64 * fs as f64 / n as f64) - remainder * t * t * (3. - 2. * t);
            let z = C::from_polar(1. / n as f64, phase);
            ir[k] = z;
            if k > 0 && k < n / 2 {
                ir[n - k] = z.conj();
            }
        }
        ir[n / 2].im = 0.;
        planner.plan_fft_inverse(n).process(&mut ir);
        ir.rotate_right(guard);
        ir.truncate(length);
        // Taper only the guard intervals. Do not window the intended sweep.
        for (i, z) in ir.iter_mut().enumerate() {
            let edge = i.min(length - 1 - i) as f64 / guard as f64;
            z.im = 0.;
            if edge < 0.5 {
                z.re *= 0.5 - 0.5 * (TAU * edge).cos();
            }
        }
        ir
    }
}

// Uniform partitioned overlap-add. Channel L is the real lane, R the
// imaginary lane. Only the input spectra rotate. No plans, allocations,
// locks or I/O on the audio thread.
pub(super) struct Convolver {
    delay: usize,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: Vec<C>,
    coeff: Vec<Vec<C>>,
    history: Vec<Vec<C>>,
    acc: Vec<C>,
    pending: Vec<C>,
    overlap: Vec<C>,
    at: usize,
    head: usize,
}
impl Convolver {
    fn new(s: &Settings, rate: usize, os: usize) -> Self {
        let sweep = Sweep {
            lo: s.get("low_hz"),
            hi: s.get("high_hz"),
            span: s.get("spread_ms") * 0.001,
            up: s.get("direction") == 1.,
        };
        let m = block_len(rate) * os;
        let mut planner = FftPlanner::new();
        let ir = sweep.impulse(rate * os, guard(rate) * os, &mut planner);
        let forward = planner.plan_fft_forward(2 * m);
        let inverse = planner.plan_fft_inverse(2 * m);
        let mut scratch = vec![
            C::default();
            forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len())
        ];
        let mut coeff = Vec::new();
        for part in ir.chunks(m) {
            let mut v = vec![C::default(); 2 * m];
            for (x, y) in v.iter_mut().zip(part) {
                *x = *y / (2 * m) as f64;
            }
            forward.process_with_scratch(&mut v, &mut scratch);
            coeff.push(v);
        }
        let history = vec![vec![C::default(); 2 * m]; coeff.len()];
        Self {
            delay: m + guard(rate) * os,
            forward,
            inverse,
            scratch,
            coeff,
            history,
            acc: vec![C::default(); 2 * m],
            pending: vec![C::default(); m],
            overlap: vec![C::default(); m],
            at: 0,
            head: 0,
        }
    }
    fn tick(&mut self, x: Frame) -> Frame {
        let m = self.pending.len();
        let y = self.pending[self.at];
        self.history[self.head][self.at] = C::new(x[0], x[1]);
        self.at += 1;
        if self.at == m {
            self.at = 0;
            let current = &mut self.history[self.head];
            current[m..].fill(C::default());
            self.forward
                .process_with_scratch(current, &mut self.scratch);
            self.acc.fill(C::default());
            for (k, h) in self.coeff.iter().enumerate() {
                let prev = &self.history[(self.head + self.history.len() - k) % self.history.len()];
                for ((z, a), b) in self.acc.iter_mut().zip(h).zip(prev) {
                    *z += a * b;
                }
            }
            self.inverse
                .process_with_scratch(&mut self.acc, &mut self.scratch);
            for i in 0..m {
                self.pending[i] = self.acc[i] + self.overlap[i];
                self.overlap[i] = self.acc[i + m];
            }
            self.head = (self.head + 1) % self.history.len();
        }
        [y.re, y.im]
    }
    fn reset(&mut self) {
        self.at = 0;
        self.head = 0;
        for x in &mut self.history {
            x.fill(C::default());
        }
        self.pending.fill(C::default());
        self.overlap.fill(C::default());
    }
}
