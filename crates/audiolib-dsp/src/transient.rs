// crates/audiolib-dsp/src/transient.rs
//! Stereo-linked differential envelope detector. One independent instance
//! per band, including a separate history for the undelayed key.
use super::{Frame, gain};

fn coefficient(fs: f64, ms: f64) -> f64 {
    -(-1000. / (ms * fs)).exp_m1()
}
fn smoothstep(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn follow(value: &mut f64, target: f64, k: f64) -> f64 {
    *value += k * (target - *value);
    if value.abs() < 1e-25 {
        *value = 0.;
    }
    *value
}

#[derive(Default)]
struct History {
    peak: f64,
    // Sliding peak over eight complete subwindows plus the current one.
    // Expiration is independent of the phase or equality of successive peaks.
    peaks: [f64; 8],
    clock: usize,
    slot: usize,
    current: f64,
    held: f64,
    onset_ref: f64,
    tail_ref: f64,
    attack: [f64; 2],
    sustain: [f64; 2],
    wet: f64,
    listen: f64,
    initialized: bool,
}

pub(super) struct Transient {
    fs: f64,
    block: usize,
    decay: f64,
    leading: f64,
    trailing: f64,
    blend: f64,
    times: [f64; 2],
    rise: f64,
    fall: f64,
    state: History,
}

impl Transient {
    pub fn new(fs: f64, lower_hz: f64) -> Self {
        // A rectified sinusoid has two peaks per period. Bridge that interval
        // at the band's lower edge, without imposing a full bass cycle on hats.
        let hold_ms = (510. / lower_hz.max(20.)).clamp(0.65, 25.5);
        Self {
            fs,
            block: (fs * hold_ms / 8000.).ceil() as usize,
            decay: coefficient(fs, 2. + 0.45 * hold_ms),
            leading: coefficient(fs, 0.12),
            trailing: coefficient(fs, 1.2 + 0.25 * hold_ms),
            blend: coefficient(fs, 0.8),
            times: [0.; 2],
            rise: 0.,
            fall: 0.,
            state: History::default(),
        }
    }

    pub fn reset(&mut self) {
        self.state = History::default();
    }

    pub fn tick(&mut self, x: Frame, key: Frame, p: &[f64], bypass: bool, soloed: bool) -> Frame {
        let [
            attack_db,
            sustain_db,
            attack_ms,
            sustain_ms,
            sensitivity,
            mix,
            trim,
            solo,
            ..,
        ] = *p
        else {
            unreachable!()
        };
        if self.times != [attack_ms, sustain_ms] {
            self.times = [attack_ms, sustain_ms];
            self.rise = coefficient(self.fs, attack_ms);
            self.fall = coefficient(self.fs, sustain_ms);
        }
        let s = &mut self.state;
        // Detect on the larger channel before any shaping. The shared gain
        // preserves stereo balance, including opposite-polarity material.
        let level = key[0].abs().max(key[1].abs());
        s.current = s.current.max(level);
        s.clock += 1;
        if s.clock == self.block {
            s.peaks[s.slot] = s.current;
            s.slot = (s.slot + 1) % s.peaks.len();
            s.clock = 0;
            s.current = 0.;
            s.held = s.peaks.iter().copied().fold(0., f64::max);
        }
        let held = s.held.max(s.current);
        if held >= s.peak {
            s.peak = held;
        } else {
            follow(&mut s.peak, held, self.decay);
        }
        // Two independent references: slow on the way up, slow on the way
        // down. Normalize differences to keep the response level-independent.
        s.onset_ref = follow(&mut s.onset_ref, s.peak, self.rise).min(s.peak);
        s.tail_ref = follow(&mut s.tail_ref, s.peak, self.fall).max(s.peak);
        let contrast = |delta: f64| {
            let dead_zone = 0.16 - 0.15 * sensitivity;
            smoothstep((delta - dead_zone) / (0.72 - 0.5 * sensitivity))
        };
        // Fade out below -80 dBFS and at the noise end of long decays.
        // Neither reference gets fed the shaped output.
        let active = smoothstep((s.peak - 1e-5) / 9e-5);
        let rise = contrast(1. - s.onset_ref / s.peak.max(1e-20));
        let ratio = s.peak / s.tail_ref.max(1e-20);
        let tail = contrast(1. - ratio) * smoothstep(ratio / 0.01);
        // Two poles in each branch round the gain trajectory. Suppress the
        // release contribution on a new hit so two boosts cannot stack.
        let mut hit = active * rise;
        let mut body = active * tail;
        for pole in &mut s.attack {
            hit = follow(pole, hit, self.leading);
        }
        for pole in &mut s.sustain {
            body = follow(pole, body, self.trailing);
        }
        let db = hit * attack_db + (1. - hit) * body * sustain_db;
        let wet = if bypass { 0. } else { mix };
        let listen = if soloed && solo < 0.5 { 0. } else { 1. };
        if !s.initialized {
            s.wet = wet;
            s.listen = listen;
            s.initialized = true;
        }
        follow(&mut s.wet, wet, self.blend);
        follow(&mut s.listen, listen, self.blend);
        let multiplier = s.listen * (1. + s.wet * (gain(db + trim) - 1.));
        x.map(|v| v * multiplier)
    }
}
