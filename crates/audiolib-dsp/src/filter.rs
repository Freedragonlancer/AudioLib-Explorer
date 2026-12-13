// crates/audiolib-dsp/src/filter.rs
//! Topology-preserving state-variable filters and complementary crossovers.
use super::{Frame, gain};
use std::f64::consts::PI;
#[derive(Default, Clone, Copy)]
pub struct Svf {
    state: [[f64; 2]; 2],
}
#[derive(Clone, Copy, Default)]
struct Coeff {
    a: f64,
    b: f64,
    c: f64,
    m: [f64; 3],
    first: bool,
}
impl Coeff {
    fn new(mode: usize, g: f64, q: f64, db: f64, first: bool) -> Self {
        let amp = gain(db / 2.);
        let k = if mode == 5 { 1. / (q * amp) } else { 1. / q };
        let g = match mode {
            6 => g / amp.sqrt(),
            7 => g * amp.sqrt(),
            _ => g,
        };
        let a = 1. / (1. + g * (g + k));
        let b = g * a;
        let m = match mode {
            0 => [0., 0., 1.],
            1 => [1., -k, -1.],
            2 => [0., k, 0.],
            3 | 9 => [1., -k, 0.],
            4 => [1., -2. * k, 0.],
            5 => [1., k * (amp * amp - 1.), 0.],
            6 => [1., k * (amp - 1.), amp * amp - 1.],
            _ => [amp * amp, k * (1. - amp) * amp, 1. - amp * amp],
        };
        if first {
            return Self {
                a: g / (1. + g),
                m: if mode == 0 {
                    [0., 0., 1.]
                } else {
                    [1., 0., -1.]
                },
                first,
                ..Default::default()
            };
        }
        Self {
            a,
            b,
            c: g * b,
            m,
            first,
        }
    }
    fn tick(self, state: &mut Svf, x: Frame) -> Frame {
        std::array::from_fn(|i| {
            let [u, v] = state.state[i];
            let z = x[i] - v;
            let (bp, lp) = if self.first {
                (0., v + self.a * z)
            } else {
                (self.a * u + self.b * z, v + self.b * u + self.c * z)
            };
            state.state[i] = [2. * bp - u, 2. * lp - v];
            self.m[0] * x[i] + self.m[1] * bp + self.m[2] * lp
        })
    }
}
#[derive(Default, Clone)]
pub struct Filter {
    coeff: [Coeff; 8],
    state: [Svf; 8],
    len: usize,
    channel: usize,
    prior: [f64; 6],
}
impl Filter {
    pub fn configure(&mut self, fs: f64, args: [f64; 6]) {
        if args == self.prior {
            return;
        }
        self.prior = args;
        let [mode, hz, q, db, slope, channel] = args;
        self.channel = channel as usize;
        let g = (PI * hz.min(0.49 * fs) / fs).tan();
        let mode = mode as usize;
        let poles = if mode < 2 {
            (slope / 6.).round().clamp(1., 16.) as usize
        } else {
            2
        };
        self.len = poles.div_ceil(2);
        if mode == 8 {
            self.len = 2;
            self.coeff[0] = Coeff::new(6, g, q, -db / 2., false);
            self.coeff[1] = Coeff::new(7, g, q, db / 2., false);
        } else {
            for i in 0..self.len {
                let qi = if poles <= 2 {
                    q
                } else {
                    1. / (2. * (PI * (2 * i + 1) as f64 / (2. * poles as f64)).sin())
                };
                self.coeff[i] = Coeff::new(mode, g, qi, db, 2 * i + 1 == poles);
            }
        }
    }
    pub fn tick(&mut self, x: Frame) -> Frame {
        let mid = (x[0] + x[1]) * 0.5;
        let side = x[0] - mid;
        let mut y = if matches!(self.channel, 1 | 2) {
            [mid, side]
        } else {
            x
        };
        for i in 0..self.len {
            y = self.coeff[i].tick(&mut self.state[i], y);
        }
        match self.channel {
            1 => [y[0] + side, y[0] - side],
            2 => [mid + y[1], mid - y[1]],
            3 => [y[0], x[1]],
            4 => [x[0], y[1]],
            _ => y,
        }
    }
}
/// Repeated second-order all-pass with separate integrator state at every
/// stage. The prewarped TPT coefficients remain fixed until reactivation.
pub(super) struct AllPass {
    coeff: Coeff,
    stages: Vec<Svf>,
}
impl AllPass {
    pub fn new(fs: f64, hz: f64, q: f64, count: usize) -> Self {
        Self {
            coeff: Coeff::new(4, (PI * hz / fs).tan(), q, 0., false),
            stages: vec![Svf::default(); count],
        }
    }
    pub fn tick(&mut self, mut x: Frame) -> Frame {
        for state in &mut self.stages {
            x = self.coeff.tick(state, x);
        }
        x
    }
    pub fn reset(&mut self) {
        self.stages.fill(Svf::default());
    }
}
/// LR4 low pass and all-pass difference. Compensate every earlier band with
/// the same all-pass so that the sum has unit magnitude.
pub struct Lr {
    low: Coeff,
    ap: Coeff,
    state: [Svf; 10],
}
impl Lr {
    pub fn new(fs: f64, hz: f64) -> Self {
        let g = (PI * hz / fs).tan();
        Self {
            low: Coeff::new(0, g, 2f64.sqrt().recip(), 0., false),
            ap: Coeff::new(4, g, 2f64.sqrt().recip(), 0., false),
            state: Default::default(),
        }
    }
    pub fn split(&mut self, x: &mut [Frame; 8], i: usize) {
        for (j, v) in x[..i].iter_mut().enumerate() {
            *v = self.ap.tick(&mut self.state[j + 3], *v);
        }
        let a = self.low.tick(&mut self.state[0], x[i]);
        let b = self.low.tick(&mut self.state[1], a);
        let sum = self.ap.tick(&mut self.state[2], x[i]);
        x[i] = b;
        x[i + 1] = [sum[0] - b[0], sum[1] - b[1]];
    }
}

use rustfft::{Fft, FftPlanner, num_complex::Complex64 as C};
use std::sync::Arc;
/// Overlap-save zero-phase response, shifted into a causal, windowed FIR.
/// Stereo channels are packed in real/imaginary lanes.
pub struct Linear {
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: Vec<C>,
    buf: Vec<C>,
    work: Vec<C>,
    coeff: Vec<Vec<C>>,
    out: Vec<Vec<Frame>>,
    at: usize,
    pub delay: usize,
}
impl Linear {
    pub(super) fn fft_len(fs: f64) -> usize {
        ((fs / 6.) as usize).next_power_of_two().clamp(4096, 262144)
    }
    pub fn new(fs: f64, cuts: &[f64], filters: &[(Filter, usize)]) -> Self {
        let n = Self::fft_len(fs);
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(n);
        let inverse = planner.plan_fft_inverse(n);
        let mut coeff = vec![];
        for j in 0..cuts.len().max(1) {
            let mut h = vec![C::default(); n];
            if cuts.is_empty() {
                let mut chain = filters.to_vec();
                for (i, x) in h.iter_mut().enumerate() {
                    let mut v = [f64::from(i == 0); 2];
                    for (f, _) in &mut chain {
                        v = f.tick(v);
                    }
                    x.re = v[0];
                }
                forward.process(&mut h);
                for z in &mut h {
                    *z = C::new(z.norm() / n as f64, 0.)
                }
            } else {
                for (i, x) in h.iter_mut().enumerate() {
                    let f = i.min(n - i) as f64 * fs / n as f64;
                    x.re = 1. / (1. + (f / cuts[j]).powi(8)) / n as f64;
                }
            }
            inverse.process(&mut h);
            h.rotate_right(n / 4);
            for (i, z) in h.iter_mut().enumerate() {
                z.im = 0.;
                z.re *= if i <= n / 2 {
                    (0.5 - 0.5 * (4. * PI * i as f64 / n as f64).cos()) / n as f64
                } else {
                    0.
                };
            }
            forward.process(&mut h);
            coeff.push(h);
        }
        let scratch = vec![
            C::default();
            forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len())
        ];
        Self {
            forward,
            inverse,
            scratch,
            work: vec![C::default(); n],
            buf: vec![C::default(); n],
            out: vec![vec![[0.; 2]; n / 2]; coeff.len()],
            coeff,
            at: 0,
            delay: n * 3 / 4,
        }
    }
    pub fn tick(&mut self, x: Frame, out: &mut [Frame; 8]) {
        let m = self.buf.len() / 2;
        self.buf[m + self.at] = C::new(x[0], x[1]);
        for (i, ch) in self.out.iter().enumerate() {
            out[i] = ch[self.at];
        }
        self.at += 1;
        if self.at == m {
            self.at = 0;
            self.work.copy_from_slice(&self.buf);
            self.forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for (h, y) in self.coeff.iter().zip(&mut self.out) {
                for ((z, w), c) in self.buf.iter_mut().zip(&self.work).zip(h) {
                    *z = w * c;
                }
                self.inverse
                    .process_with_scratch(&mut self.buf, &mut self.scratch);
                for (v, s) in y.iter_mut().zip(&self.buf[m..]) {
                    *v = [s.re, s.im];
                }
            }
            self.inverse
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for (z, w) in self.buf[..m].iter_mut().zip(&self.work[m..]) {
                *z = w / (2 * m) as f64;
            }
        }
    }
}
impl Filter {
    pub fn reset(&mut self) {
        self.state = Default::default();
    }
}
impl Lr {
    pub fn reset(&mut self) {
        self.state = Default::default();
    }
}
impl Linear {
    pub fn reset(&mut self) {
        self.buf.fill(C::default());
        self.at = 0;
        for b in &mut self.out {
            b.fill([0.; 2]);
        }
    }
}
