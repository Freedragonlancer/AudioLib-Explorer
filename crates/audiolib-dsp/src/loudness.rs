// crates/audiolib-dsp/src/loudness.rs
//! Oversampled premix drive, peak control and reconstruction monitoring.
use super::{Frame, gain};
use std::collections::VecDeque;

/// Odd, monotone C² knee. Its slope goes from one to zero following an
/// inverted smoothstep. The normalized knee is symmetric around unity.
pub(super) struct Curve {
    drive: f64,
    limit: f64,
    width: f64,
}
impl Curve {
    pub fn new(drive_db: f64, ceiling_db: f64, knee_db: f64) -> Self {
        Self {
            drive: gain(drive_db),
            limit: gain(ceiling_db),
            width: 1. - gain(-knee_db),
        }
    }

    fn shape(&self, x: f64) -> f64 {
        let lo = 1. - self.width;
        let a = x.abs();
        if a <= lo {
            return x;
        }
        if a >= 1. + self.width {
            return x.signum();
        }
        let t = (a - lo) / (2. * self.width);
        x.signum() * (a - 2. * self.width * t * t * t * (1. - 0.5 * t))
    }

    // The antiderivative of an odd transfer is even. The constant on the
    // plateau is chosen by evaluating the knee integral at t=1.
    fn integral(&self, x: f64) -> f64 {
        let a = x.abs();
        let lo = 1. - self.width;
        if a <= lo {
            return 0.5 * a * a;
        }
        if a >= 1. + self.width {
            return a - 0.5 - 0.1 * self.width * self.width;
        }
        let w = 2. * self.width;
        let t = (a - lo) / w;
        0.5 * a * a - w * w * t.powi(4) * (0.25 - 0.1 * t)
    }

    fn sample(&self, input: f64, prev: f64) -> f64 {
        let v = input * self.drive;
        let x = v / self.limit;
        // Integrate over the local linear segment centered at this sample.
        // A backward difference estimates its slope without adding a fractional
        // delay to just one split band. Evaluate the dry linear branch exactly.
        let h = (input - prev).abs() * (0.5 * self.drive / self.limit);
        if x.abs() + h <= 1. - self.width {
            return v;
        }
        let out = if h < 1e-6 {
            self.shape(x)
        } else if x.abs() - h >= 1. + self.width {
            x.signum()
        } else {
            (self.integral(x + h) - self.integral(x - h)) / (2. * h)
        };
        self.limit * out.clamp(-1., 1.)
    }
}

#[derive(Default)]
pub(super) struct Clipper {
    prev: Frame,
}
impl Clipper {
    pub fn tick(&mut self, x: Frame, curve: &Curve, mix: f64) -> Frame {
        let prev = std::mem::replace(&mut self.prev, x);
        std::array::from_fn(|c| x[c] * (1. - mix) + mix * curve.sample(x[c], prev[c]))
    }
}

// A pair of causal box filters gives a triangular attack. Store attenuation
// rather than gain so digital silence and unity gain need no cancellation.
struct Average {
    ring: Vec<f64>,
    pos: usize,
    sum: f64,
    error: f64,
}
impl Average {
    fn new(size: usize) -> Self {
        Self {
            ring: vec![0.; size],
            pos: 0,
            sum: 0.,
            error: 0.,
        }
    }
    fn tick(&mut self, x: f64) -> f64 {
        let old = std::mem::replace(&mut self.ring[self.pos], x);
        self.pos = (self.pos + 1) % self.ring.len();
        let delta = (x - old) - self.error;
        let next = self.sum + delta;
        self.error = (next - self.sum) - delta;
        self.sum = next;
        (self.sum / self.ring.len() as f64).clamp(0., 1.)
    }
    fn reset(&mut self) {
        self.ring.fill(0.);
        self.sum = 0.;
        self.error = 0.;
        self.pos = 0;
    }
}

/// The peak must remain in the detector until *every* coefficient of the
/// attack smoother has seen it. No unbounded history or callback allocation.
struct Envelope {
    peaks: VecDeque<(u64, f64)>,
    window: u64,
    clock: u64,
    attack: [Average; 2],
    attenuation: f64,
    max_reduction: f64,
}
impl Envelope {
    fn new(look: usize, hold: usize) -> Self {
        Self {
            peaks: VecDeque::with_capacity(look + hold + 1),
            window: (look + hold) as u64,
            clock: 0,
            attack: [
                Average::new(look / 2 + 1),
                Average::new(look - look / 2 + 1),
            ],
            attenuation: 0.,
            max_reduction: 0.,
        }
    }
    fn tick(&mut self, peak: f64, ceiling: f64, release: f64) -> f64 {
        let reduction = if peak > ceiling {
            1. - ceiling / peak
        } else {
            0.
        };
        if self
            .peaks
            .front()
            .is_some_and(|&(at, _)| self.clock - at > self.window)
        {
            self.peaks.pop_front();
        }
        if reduction > 0. {
            while self.peaks.back().is_some_and(|&(_, v)| v <= reduction) {
                self.peaks.pop_back();
            }
            self.peaks.push_back((self.clock, reduction));
        }
        self.clock += 1;
        let held = self.peaks.front().map_or(0., |&(_, v)| v);
        self.attenuation = held.max(self.attenuation * release);
        if self.attenuation < 1e-15 {
            self.attenuation = 0.;
        }
        let a = self.attack[0].tick(self.attenuation);
        let b = self.attack[1].tick(a);
        self.max_reduction = self.max_reduction.max(b);
        1. - b
    }
    fn reset(&mut self) {
        self.clock = 0;
        self.peaks.clear();
        self.attenuation = 0.;
        self.max_reduction = 0.;
        for f in &mut self.attack {
            f.reset();
        }
    }
}

/// Stereo-linked gain driven by the actual oversampled waveform. Adapt the
/// release to the fraction of energy below the low-pass corner rather than
/// filtering bass out of the peak detector.
pub(super) struct Maximizer {
    control: Envelope,
    bass: Frame,
    power: [f64; 2],
    low_pass: f64,
    integrate: f64,
    fs: f64,
    guard: Guard,
}
impl Maximizer {
    pub fn new(look: usize, fs: f64, rate: u32) -> Self {
        Self {
            control: Envelope::new(look, 0),
            bass: [0.; 2],
            power: [0.; 2],
            low_pass: -(-std::f64::consts::TAU * 125. / fs).exp_m1(),
            integrate: -(-80. / fs).exp_m1(),
            fs,
            guard: Guard::new(rate),
        }
    }
    pub fn latency(&self) -> usize {
        self.guard.buffer.len()
    }
    pub fn process(
        &mut self,
        x: Frame,
        delayed: Frame,
        ceiling: f64,
        release_ms: f64,
        protect: f64,
    ) -> Frame {
        for (y, s) in self.bass.iter_mut().zip(x) {
            *y += self.low_pass * (s - *y);
        }
        let power = |s: Frame| s[0] * s[0] + s[1] * s[1];
        self.power[0] += self.integrate * (power(self.bass) - self.power[0]);
        self.power[1] += self.integrate * (power(x) - self.power[1]);
        let share = (self.power[0] / self.power[1].max(1e-24)).min(1.);
        let release = (-1000. / (self.fs * (release_ms + protect * share * 165.))).exp();
        let g = self
            .control
            .tick(x[0].abs().max(x[1].abs()), ceiling, release);
        delayed.map(|v| v * g)
    }
    pub fn finish(&mut self, x: Frame, ceiling: f64, bypass: bool) -> Frame {
        self.guard.tick(x, ceiling, bypass)
    }
    pub fn reduction_db(&self) -> [f64; 2] {
        [self.control.max_reduction, self.guard.control.max_reduction]
            .map(|v| -20. * (1. - v).max(1e-15).log10())
    }
    pub fn reset(&mut self) {
        self.control.reset();
        self.bass = [0.; 2];
        self.power = [0.; 2];
        self.guard.reset();
    }
}

// ITU-R BS.1770-5 Annex 2, units of 1/8192. The reverse phases complete the
// four-phase reconstruction. Keep the standalone CLAP independent of CPAL.
// End-to-end tests measure the rendered file using audiolib_audio::measure.
const PHASES: [[i32; 12]; 2] = [
    [
        14, 90, -161, 272, -487, 1125, 7964, -838, 390, -218, 122, -68,
    ],
    [
        -239, 240, -424, 730, -1364, 3810, 6388, -1641, 832, -477, 271, -155,
    ],
];

/// Check again *after* decimation and dry/wet mixing. The gain window spans
/// all 12 input samples contributing to an intersample peak.
struct Guard {
    tail: [Frame; 12],
    buffer: Vec<Frame>,
    pos: usize,
    control: Envelope,
    release: f64,
}
impl Guard {
    fn new(rate: u32) -> Self {
        let look = (rate as usize).div_ceil(1000);
        Self {
            tail: [[0.; 2]; 12],
            buffer: vec![[0.; 2]; look + 11],
            pos: 0,
            control: Envelope::new(look, 11),
            release: (-1. / (0.055 * rate as f64)).exp(),
        }
    }
    fn tick(&mut self, x: Frame, ceiling: f64, bypass: bool) -> Frame {
        self.tail.rotate_right(1);
        self.tail[0] = x;
        let mut peak = x[0].abs().max(x[1].abs());
        for taps in PHASES {
            let mut l = [0.; 2];
            let mut r = [0.; 2];
            for (j, t) in taps.into_iter().enumerate() {
                let w = t as f64 / 8192.;
                for c in 0..2 {
                    l[c] += self.tail[j][c] * w;
                    r[c] += self.tail[11 - j][c] * w;
                }
            }
            for s in [l[0], l[1], r[0], r[1]] {
                peak = peak.max(s.abs());
            }
        }
        let g = self.control.tick(peak, ceiling * 0.99885, self.release);
        let y = std::mem::replace(&mut self.buffer[self.pos], x);
        self.pos = (self.pos + 1) % self.buffer.len();
        if bypass { y } else { y.map(|s| s * g) }
    }
    fn reset(&mut self) {
        self.tail.fill([0.; 2]);
        self.buffer.fill([0.; 2]);
        self.pos = 0;
        self.control.reset();
    }
}
