// crates/audiolib-dsp/src/synth/voice.rs
//! Per-generator phase accumulators and independent, seeded unison voices.
use super::{control::*, *};

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Color {
    #[default]
    White,
    Pink,
    Brown,
    Blue,
}
#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Lfo {
    #[default]
    Sine,
    Triangle,
    Saw,
    Pulse,
}

enum Engine {
    Periodic(Box<bank::Bank>),
    Ramp { pulse: bool },
    Sine,
    Lfo(Lfo),
    Noise(Color, Vec<[f64; 32]>),
    Random(bool),
}

struct Voice {
    phase: f64,
    side: f64,
    rng: u64,
    memory: [f64; 8],
    previous_pm: f64,
    previous_width: f64,
    last_step: f64,
    edges: [edge::Edge; 2],
    noise_buffer: [f64; 32],
}
impl Voice {
    fn random(&mut self) -> f64 {
        // SplitMix64, with separate streams for each generator and voice.
        self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.
    }
    fn noise(&mut self, color: Color, frame: u64, kernel: &[[f64; 32]]) -> f64 {
        let factor = kernel.len();
        if factor == 1 {
            return self.colored(color);
        }
        let k = frame as usize % factor;
        // Anchor the original PRNG + colour filters at 4x. Only interpolate
        // between ticks when the modulation graph runs at a higher clock.
        if frame == 0 {
            for j in 15..32 {
                self.noise_buffer[j] = self.colored(color);
            }
        } else if k == 0 {
            self.noise_buffer.rotate_left(1);
            self.noise_buffer[31] = self.colored(color);
        }
        self.noise_buffer
            .iter()
            .zip(kernel[k])
            .map(|(a, b)| a * b)
            .sum()
    }
    fn colored(&mut self, color: Color) -> f64 {
        let white = self.random();
        let s = &mut self.memory;
        match color {
            Color::White => white,
            Color::Brown => {
                s[0] = 0.9995 * s[0] + 0.04 * white;
                s[0]
            }
            Color::Pink | Color::Blue => {
                // Sum independent time scales: equal energy per octave.
                let mut total = white * 0.25;
                for (i, v) in s[..7].iter_mut().enumerate() {
                    let a = 0.5 / (1u32 << (2 * i)) as f64;
                    *v += a * (white - *v);
                    total += *v * (0.3 * (1u32 << i) as f64);
                }
                if matches!(color, Color::Blue) {
                    let delta = total - s[7];
                    s[7] = total;
                    delta
                } else {
                    total
                }
            }
        }
    }
}

pub(super) struct Node {
    pub id: String,
    pub output: bool,
    pub params: Controls,
    engine: Engine,
    voices: Vec<Voice>,
}
impl Node {
    pub fn new(
        g: Generator,
        settings: &quality::Settings,
        load: &mut Loader<'_>,
        info: &mut Value,
        check: &Check<'_>,
    ) -> Result<Self> {
        let quality::Settings {
            base,
            rate,
            seed,
            os,
            quality,
        } = *settings;
        ensure!(
            !g.id.is_empty()
                && g.id.len() <= 64
                && !g.id.contains('.')
                && !g.id.chars().any(char::is_control),
            "use 1..64 bytes for id, no dots or control characters"
        );
        ensure!(
            g.frequency_hz.is_none() || g.ratio.is_none(),
            "choose frequency_hz or ratio"
        );
        let is_control = matches!(g.wave, Wave::Random { .. } | Wave::Lfo { .. });
        let frequency = g.frequency_hz.unwrap_or_else(|| {
            g.ratio
                .map_or(if is_control { 1. } else { base }, |r| r * base)
        });
        ensure!(
            frequency < rate as f64 / 2.,
            "generator frequency above Nyquist"
        );
        let u = g.unison.unwrap_or_default();
        let count = u.voices.unwrap_or(1);
        let random = u.phase_random.unwrap_or(0.);
        ensure!((0.0..=1.).contains(&random), "phase_random outside 0..1");
        let params = Controls::new([
            frequency,
            g.pitch.unwrap_or(0.),
            g.phase.unwrap_or(0.),
            g.level.unwrap_or(1.),
            g.gain_db.unwrap_or(0.),
            g.pan.unwrap_or(0.),
            g.position.unwrap_or(0.),
            g.pulse_width.unwrap_or(0.5),
            u.detune_cents.unwrap_or(0.),
            u.spread.unwrap_or(0.),
        ])?;
        let engine = match g.wave {
            Wave::Noise { color } => {
                ensure!(
                    g.frequency_hz.is_none()
                        && g.ratio.is_none()
                        && g.phase.is_none()
                        && g.pitch.is_none()
                        && u.detune_cents.is_none()
                        && u.phase_random.is_none(),
                    "noise has no tuning or phase"
                );
                let factor = os / 4;
                let kernel = (0..factor)
                    .map(|i| {
                        let mut row = std::array::from_fn(|j| {
                            let x = j as f64 - 15. - i as f64 / factor as f64;
                            crate::up::sinc(x) * crate::up::window(x / 16.)
                        });
                        let sum = row.iter().sum::<f64>();
                        for v in &mut row {
                            *v /= sum;
                        }
                        row
                    })
                    .collect();
                Engine::Noise(color, kernel)
            }
            Wave::Sine {} => Engine::Sine,
            Wave::Saw {} | Wave::Pulse {} => Engine::Ramp {
                pulse: matches!(g.wave, Wave::Pulse {}),
            },
            Wave::Lfo { shape } => Engine::Lfo(shape),
            Wave::Random { smooth } => Engine::Random(smooth),
            wave => Engine::Periodic(Box::new(bank::build(
                wave, None, quality, load, info, check,
            )?)),
        };
        let key = g.id.bytes().fold(seed ^ 0xcbf29ce484222325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
        let voices = (0..count)
            .map(|i| {
                let side = if count == 1 {
                    0.
                } else {
                    2. * i as f64 / (count - 1) as f64 - 1.
                };
                let mut v = Voice {
                    phase: 0.,
                    side,
                    rng: key.wrapping_add((i as u64).wrapping_mul(0xd1342543de82ef95)),
                    memory: [0.; 8],
                    previous_pm: g.phase.unwrap_or_default(),
                    previous_width: g.pulse_width.unwrap_or(0.5),
                    last_step: 0.,
                    edges: Default::default(),
                    noise_buffer: [0.; 32],
                };
                v.phase = (random * v.random() * 0.5).rem_euclid(1.);
                v.memory[0] = v.random();
                v.memory[1] = v.random();
                if matches!(engine, Engine::Noise(..)) {
                    v.memory.fill(0.);
                }
                v
            })
            .collect();
        let node = Self {
            id: g.id,
            params,
            engine,
            voices,
            output: g.output.unwrap_or(!is_control),
        };
        if g.pulse_width.is_some() {
            node.accept(PW)?;
        }
        if g.position.is_some() {
            node.accept(POS)?;
        }
        Ok(node)
    }
    pub fn cycles(&self) -> usize {
        match &self.engine {
            Engine::Periodic(bank) => bank.count,
            _ => 0,
        }
    }
    pub fn accept(&self, p: usize) -> Result<()> {
        match p {
            POS => ensure!(self.cycles() > 1, "position needs multiple table frames"),
            PW => ensure!(
                matches!(
                    self.engine,
                    Engine::Ramp { pulse: true } | Engine::Lfo(Lfo::Pulse)
                ),
                "pulse_width needs pulse"
            ),
            HZ | PITCH | DETUNE => ensure!(
                !matches!(self.engine, Engine::Noise(..)),
                "noise has no tuning"
            ),
            PHASE => ensure!(
                !matches!(self.engine, Engine::Noise(..) | Engine::Random(_)),
                "no phase input"
            ),
            _ => {}
        }
        Ok(())
    }
    pub fn tick(&mut self, frame: u64, clock: f64, signals: &[f64]) -> (f64, Frame) {
        let v = self.params.at(frame, signals);
        let freq = v[HZ] * 2f64.powf(v[PITCH] / 12.);
        let gain = v[LEVEL] * 10f64.powf(v[DB] / 20.) / self.voices.len() as f64;
        let mut mono = 0.;
        let mut stereo = [0.; 2];
        if let Engine::Periodic(bank) = &mut self.engine {
            bank.prepare(v[POS]);
        }
        for voice in &mut self.voices {
            let step =
                (freq * 2f64.powf(voice.side * v[DETUNE] / 1200.) / clock).clamp(-0.49, 0.49);
            // Integrate FM over the previous interval, including sign changes.
            let advance = if frame == 0 {
                0.
            } else {
                (step + voice.last_step) * 0.5
            };
            voice.phase = (voice.phase + advance).rem_euclid(1.);
            voice.last_step = step;
            let phase = voice.phase + v[PHASE];
            let delta = if frame == 0 {
                0.
            } else {
                advance + v[PHASE] - voice.previous_pm
            };
            voice.previous_pm = v[PHASE];
            let x = match &self.engine {
                Engine::Sine => (phase * TAU).sin(),
                Engine::Periodic(bank) => {
                    bank.sample(phase, v[POS], if frame == 0 { step } else { delta })
                }
                Engine::Ramp { pulse } => {
                    let a = voice.edges[0].saw(phase, delta);
                    // Both moving edges have independent crossing times.
                    // Preserve the previous band-limited saw's nominal gain.
                    const SCALE: f64 = 1. / 1.178;
                    if *pulse {
                        let d = if frame == 0 {
                            0.
                        } else {
                            delta - (v[PW] - voice.previous_width)
                        };
                        voice.previous_width = v[PW];
                        (voice.edges[1].saw(phase - v[PW], d) - a) * SCALE
                    } else {
                        a * SCALE
                    }
                }
                Engine::Lfo(shape) => {
                    let p = phase.rem_euclid(1.);
                    match shape {
                        Lfo::Sine => (p * TAU).sin(),
                        Lfo::Saw => 2. * p - 1.,
                        Lfo::Triangle => 1. - 4. * (p - 0.5).abs(),
                        Lfo::Pulse => {
                            if p < v[PW] {
                                1.
                            } else {
                                -1.
                            }
                        }
                    }
                }
                Engine::Noise(color, kernel) => voice.noise(*color, frame, kernel),
                Engine::Random(smooth) => {
                    if !(0.0..1.).contains(&(voice.phase - advance)) {
                        voice.memory[0] = voice.memory[1];
                        voice.memory[1] = voice.random();
                    }
                    let t = if *smooth {
                        voice.phase.powi(2) * (3. - 2. * voice.phase)
                    } else {
                        0.
                    };
                    voice.memory[0] * (1. - t) + voice.memory[1] * t
                }
            } * gain;
            let pan = (v[PAN] + voice.side * v[SPREAD]).clamp(-1., 1.);
            mono += x;
            stereo[0] += x * (1. - pan.max(0.));
            stereo[1] += x * (1. + pan.min(0.));
        }
        (mono, stereo)
    }
}
