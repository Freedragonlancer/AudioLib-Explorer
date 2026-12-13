// crates/audiolib-audio/src/measure.rs
//! Opt-in PCM-only measurements. State is local to the worker and the requested interval.
//! ITU-R BS.1770-5, Annexes 1 and 2. Never infer these quantities from quantized peaks.
use serde::Serialize;
use std::collections::VecDeque;

/// Results for an isolated interval, with zero padding outside its endpoints.
#[derive(Debug, Serialize)]
pub struct Measurements {
    /// Integrated loudness after the absolute and relative gates, mono/stereo only.
    pub integrated_lufs: Option<f64>,
    /// Maximum across channels, including four FIR phases. None represents silence.
    pub true_peak_dbtp: Option<f64>,
    /// Normalized L/R dot product for a stereo interval with energy in both channels.
    pub stereo_correlation: Option<f64>,
    /// Relative RMS of (L+R)/2 against the two-channel mean power.
    pub mono_fold_db: Option<f64>,
    /// Mean square power in the mono fold, including an exact cancellation.
    pub mono_fold_power: Option<f64>,
    /// Endpoint continuity, ordered by source channel.
    pub loop_edges: Vec<Edge>,
}
/// Descriptive loop-boundary measurements. They do not assert perceptual seamlessness.
#[derive(Debug, Serialize)]
pub struct Edge {
    /// Signed first minus last sample.
    pub jump: f64,
    /// Difference of first and last one-sample slopes.
    pub slope_delta: Option<f64>,
    /// RMS before the loop end and after the loop start, up to 50 ms each.
    pub tail_head_rms: [f64; 2],
}

#[derive(Default, Clone, Copy)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Filter {
    fn new(rate: f64, shelf: bool) -> Self {
        let (freq, q) = if shelf {
            (1681.974450955533, 0.7071752369554196)
        } else {
            (38.13547087602444, 0.5003270373238773)
        };
        let k = (std::f64::consts::PI * freq / rate).tan();
        let kk = k * k;
        let d = 1. + k / q + kk;
        let a = [2. * (kk - 1.) / d, (1. - k / q + kk) / d];
        let b = if shelf {
            let h = 10f64.powf(3.999843853973347 / 20.);
            let m = h.powf(0.4996667741545416);
            [
                (h + m * k / q + kk) / d,
                2. * (kk - h) / d,
                (h - m * k / q + kk) / d,
            ]
        } else {
            [1., -2., 1.]
        };
        Self { b, a, z: [0.; 2] }
    }
    fn push(&mut self, x: f64) -> f64 {
        let y = x * self.b[0] + self.z[0];
        self.z = [
            x * self.b[1] - y * self.a[0] + self.z[1],
            x * self.b[2] - y * self.a[1],
        ];
        y
    }
}

/// A 50 ms clock stores only three seconds of block energies per channel.
pub(crate) struct Powers {
    rate: u64,
    count: u64,
    next: u64,
    blocks: u64,
    channels: Vec<Weighted>,
}
struct Weighted {
    shelf: Filter,
    high_pass: Filter,
    block: f64,
    history: VecDeque<f64>,
}
impl Powers {
    pub(crate) fn new(rate: u32, channels: u16) -> Self {
        Self {
            rate: u64::from(rate),
            count: 0,
            next: u64::from(rate) / 20,
            blocks: 0,
            channels: (0..channels)
                .map(|_| Weighted {
                    shelf: Filter::new(rate.into(), true),
                    high_pass: Filter::new(rate.into(), false),
                    block: 0.,
                    history: VecDeque::with_capacity(60),
                })
                .collect(),
        }
    }
    pub(crate) fn push<T: Copy + Into<f64>>(&mut self, frame: &[T]) -> bool {
        for (ch, &sample) in self.channels.iter_mut().zip(frame) {
            let y = ch.high_pass.push(ch.shelf.push(sample.into()));
            ch.block += y * y;
        }
        self.count += 1;
        if self.count != self.next {
            return false;
        }
        self.finish_block();
        true
    }
    pub(crate) fn finish_block(&mut self) {
        let first = self.blocks * self.rate / 20;
        if first == self.count {
            return;
        }
        for ch in &mut self.channels {
            if ch.history.len() == 60 {
                ch.history.pop_front();
            }
            ch.history.push_back(std::mem::take(&mut ch.block));
        }
        self.blocks += 1;
        self.next = (self.blocks + 1) * self.rate / 20;
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        self.channels.iter().map(|ch| {
            let window = |n: u64| {
                let sum: f64 = ch.history.iter().rev().take(n as usize).sum();
                sum / (n * self.rate / 20) as f64
            };
            [window(8), window(60)]
        })
    }
}

// BS.1770-5 Annex 2 FIR coefficients in exact units of 1/8192. The last two
// phases are the reversals of the second and first phase.
const FIR: [[i32; 12]; 2] = [
    [
        14, 90, -161, 272, -487, 1125, 7964, -838, 390, -218, 122, -68,
    ],
    [
        -239, 240, -424, 730, -1364, 3810, 6388, -1641, 832, -477, 271, -155,
    ],
];
#[derive(Default, Clone)]
struct Channel {
    delay: [f64; 12],
    peak: f64,
    sum: f64,
    head: f64,
    tail: f64,
    first: f64,
    second: f64,
    last: f64,
    prior: f64,
}
impl Channel {
    fn sample(&mut self, x: f64) {
        self.delay.rotate_right(1);
        self.delay[0] = x;
        self.peak = self.peak.max(x.abs());
        for taps in &FIR {
            let (mut a, mut b) = (0., 0.);
            for (i, &t) in taps.iter().enumerate() {
                a += self.delay[i] * f64::from(t);
                b += self.delay[11 - i] * f64::from(t);
            }
            self.peak = self.peak.max(a.abs().max(b.abs()) / 8192.);
        }
    }
}

/// Accumulates PCM measurements for a known nonempty interval.
pub struct Meter {
    frames: u64,
    pos: u64,
    edge: u64,
    channels: Vec<Channel>,
    cross: f64,
    fold: f64,
    powers: Option<Powers>,
    gates: Vec<f64>,
}
impl Meter {
    /// Initialize with the rate, channel count and total number of frames.
    pub fn new(rate: u32, channels: u16, frames: u64) -> Self {
        Self {
            frames,
            pos: 0,
            edge: u64::from((rate / 20).max(1)).min(frames),
            channels: vec![Channel::default(); usize::from(channels)],
            cross: 0.,
            fold: 0.,
            powers: (channels <= 2 && rate >= 8000).then(|| Powers::new(rate, channels)),
            gates: vec![],
        }
    }
    /// Supply one complete interleaved frame in its original precision.
    pub fn push<T: Copy + Into<f64>>(&mut self, frame: &[T]) {
        for (ch, &x) in self.channels.iter_mut().zip(frame) {
            let x = x.into();
            ch.sample(x);
            ch.sum += x * x;
            if self.pos == 0 {
                ch.first = x;
            }
            if self.pos == 1 {
                ch.second = x;
            }
            ch.prior = ch.last;
            ch.last = x;
            if self.pos < self.edge {
                ch.head += x * x;
            }
            if self.pos >= self.frames - self.edge {
                ch.tail += x * x;
            }
        }
        if let &[l, r] = frame {
            let (l, r): (f64, f64) = (l.into(), r.into());
            self.cross += l * r;
            self.fold += ((l + r) / 2.).powi(2);
        }
        if let Some(p) = &mut self.powers
            && p.push(frame)
            && p.blocks >= 8
            && p.blocks.is_multiple_of(2)
        {
            let power: f64 = p.values().map(|v| v[0]).sum();
            if power > 10f64.powf((-70. + 0.691) / 10.) {
                self.gates.push(power);
            }
        }
        self.pos += 1;
    }

    /// Complete true peak padding and gating and return the measurements.
    pub fn finish(mut self) -> Measurements {
        let mut peak = 0f64;
        for channel in &mut self.channels {
            for _ in 0..11 {
                channel.sample(0.);
            }
            peak = peak.max(channel.peak);
        }
        let integrated_lufs = if self.gates.is_empty() {
            None
        } else {
            let threshold = 0.1 * self.gates.iter().sum::<f64>() / self.gates.len() as f64;
            self.gates.retain(|&p| p > threshold);
            Some(-0.691 + 10. * (self.gates.iter().sum::<f64>() / self.gates.len() as f64).log10())
        };
        let mut result = Measurements {
            integrated_lufs,
            true_peak_dbtp: (peak > 0.).then(|| 20. * peak.log10()),
            stereo_correlation: None,
            mono_fold_db: None,
            mono_fold_power: None,
            loop_edges: self
                .channels
                .iter()
                .map(|ch| Edge {
                    jump: ch.first - ch.last,
                    slope_delta: (self.frames >= 2)
                        .then_some((ch.second - ch.first) - (ch.last - ch.prior)),
                    tail_head_rms: [
                        (ch.tail / self.edge as f64).sqrt(),
                        (ch.head / self.edge as f64).sqrt(),
                    ],
                })
                .collect(),
        };
        if let [l, r] = self.channels.as_slice() {
            let norm = (l.sum * r.sum).sqrt();
            result.stereo_correlation = (norm > 0.).then(|| (self.cross / norm).clamp(-1., 1.));
            result.mono_fold_power = Some(self.fold / self.frames as f64);
            result.mono_fold_db =
                (self.fold > 0.).then(|| 10. * (2. * self.fold / (l.sum + r.sum)).log10());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waveform_meter_distinguishes_mono_cancellation_and_absent_levels() {
        let mut meter = Meter::new(48000, 2, 48000);
        for n in 0..48000 {
            let x = 0.1 * (std::f64::consts::TAU * n as f64 / 48.).sin() as f32;
            meter.push(&[x, -x]);
        }
        let m = meter.finish();
        assert!((m.integrated_lufs.unwrap() + 20.).abs() < 0.08);
        assert!((m.true_peak_dbtp.unwrap() + 20.).abs() < 0.1);
        assert_eq!(m.stereo_correlation, Some(-1.));
        assert_eq!(m.mono_fold_power, Some(0.));
        assert_eq!(m.mono_fold_db, None);
        let mut silence = Meter::new(44100, 1, 1);
        silence.push(&[0.]);
        let m = silence.finish();
        assert!(m.integrated_lufs.is_none() && m.true_peak_dbtp.is_none());
        assert_eq!(m.loop_edges[0].slope_delta, None);
        let mut meter = Meter::new(48000, 1, 120);
        for i in 0..120 {
            meter.push(&[if i % 4 < 2 { 0.7 } else { -0.7 }]);
        }
        assert!(meter.finish().true_peak_dbtp.unwrap() > -0.5);
    }
}
