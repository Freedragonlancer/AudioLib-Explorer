// crates/audiolib-dsp/src/synth.rs
//! Deterministic, offline synthesis. No filesystem or host access in the engine.
mod bank;
mod control;
mod edge;
mod extract;
mod quality;
use quality::Quality;
#[cfg(test)]
mod tests;
mod voice;

use super::{Frame, Point, Shape, curve, up::Cascade};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use voice::Node;

type Check<'a> = dyn Fn() -> Result<()> + 'a;
type Loader<'a> = dyn FnMut(&Value) -> Result<Recording> + 'a;

/// An authorized, bounded source selection. Channels are already downmixed.
pub struct Recording {
    /// Downmixed source PCM.
    pub samples: Vec<f64>,
    /// Source clock in Hz.
    pub sample_rate: u32,
}

/// Generated audio and metadata about table extraction and routing.
pub struct Render {
    /// Base-rate output, stereo pairs or dual mono.
    pub samples: Vec<Frame>,
    /// Output sample rate in Hz.
    pub rate: u32,
    /// Channel count for file output.
    pub channels: u16,
    /// Compact generation and extraction diagnostics.
    pub report: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    #[serde(default)]
    quality: Quality,
    oversampling: Option<usize>,
    duration: Option<f64>,
    sample_rate: Option<u32>,
    channels: Option<u16>,
    frequency_hz: Option<f64>,
    #[serde(default)]
    seed: u64,
    generators: Vec<Generator>,
    #[serde(default)]
    modulations: Vec<control::Route>,
    #[serde(default)]
    envelopes: Vec<control::Lane>,
    gain_db: Option<f64>,
    fade_ms: Option<f64>,
    // Explicit raw table output, never inferred from duration or oscillator type.
    table_frames: Option<usize>,
}

#[derive(Deserialize)]
struct Generator {
    id: String,
    #[serde(flatten)]
    wave: Wave,
    frequency_hz: Option<f64>,
    ratio: Option<f64>,
    pitch: Option<f64>,
    gain_db: Option<f64>,
    level: Option<f64>,
    phase: Option<f64>,
    position: Option<f64>,
    pulse_width: Option<f64>,
    pan: Option<f64>,
    unison: Option<Unison>,
    output: Option<bool>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Wave {
    Sine {},
    Triangle {},
    #[serde(alias = "sawtooth")]
    Saw {},
    Pulse {},
    Harmonic {
        harmonics: Vec<f64>,
        #[serde(default)]
        phases: Vec<f64>,
    },
    Formula {
        expr: String,
        #[serde(default)]
        vars: BTreeMap<String, f64>,
    },
    Wavetable {
        #[serde(default)]
        frames: Vec<bank::Key>,
        input: Option<Value>,
        #[serde(default)]
        morph: bank::Morph,
        align: Option<bool>,
        alignment: Option<bank::Alignment>,
    },
    Resynthesis {
        input: Value,
        root_hz: Option<f64>,
        frame_count: Option<usize>,
        #[serde(default)]
        morph: bank::Morph,
        follow_level: Option<bool>,
        align: Option<bool>,
        alignment: Option<bank::Alignment>,
    },
    Noise {
        #[serde(default)]
        color: voice::Color,
    },
    Lfo {
        #[serde(default)]
        shape: voice::Lfo,
    },
    Random {
        #[serde(default)]
        smooth: bool,
    },
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Unison {
    voices: Option<usize>,
    detune_cents: Option<f64>,
    spread: Option<f64>,
    phase_random: Option<f64>,
}

/// Render a patch or a packed mono table. The caller supplies authorized audio
/// only when the patch explicitly references a recording.
pub fn render(
    document: Value,
    os: usize,
    load: &mut Loader<'_>,
    check: &Check<'_>,
) -> Result<Render> {
    let mut p: Patch = serde_json::from_value(document)?;
    let rate = p.sample_rate.unwrap_or(48000);
    let channels = p
        .channels
        .unwrap_or(if p.table_frames.is_some() { 1 } else { 2 });
    let base = p
        .frequency_hz
        .or_else(|| p.generators.first()?.frequency_hz)
        .unwrap_or(220.);
    ensure!(
        matches!(os, 4 | 8) && (8000..=384000).contains(&rate) && (1..=2).contains(&channels),
        "invalid rate, channels or oversampling"
    );
    ensure!(
        (1..=32).contains(&p.generators.len())
            && p.modulations.len() <= 128
            && p.envelopes.len() <= 128,
        "synth requires 1..32 generators and at most 128 routes/lanes"
    );
    ensure!(
        base > 0. && base < rate as f64 / 2.,
        "base frequency outside (0, Nyquist)"
    );
    if let Some(n) = p.table_frames {
        let g = &p.generators[0];
        ensure!(
            (1..=256).contains(&n)
                && p.generators.len() == 1
                && channels == 1
                && p.modulations.is_empty()
                && p.envelopes.is_empty()
                && p.duration.is_none()
                && p.gain_db.is_none()
                && p.fade_ms.is_none()
                && p.frequency_hz.is_none()
                && p.oversampling.is_none()
                && g.frequency_hz.is_none()
                && g.ratio.is_none()
                && g.pitch.is_none()
                && g.gain_db.is_none()
                && g.level.is_none()
                && g.phase.is_none()
                && g.position.is_none()
                && g.pulse_width.is_none()
                && g.pan.is_none()
                && g.unison.is_none()
                && g.output.is_none(),
            "table_frames needs 1..256 cycles and one unmodulated mono waveform definition"
        );
        let mut report = json!({"table_frames":n,"cycle_size":bank::N,"quality":p.quality});
        let frames = bank::build(
            p.generators.remove(0).wave,
            Some(n),
            p.quality,
            load,
            &mut report,
            check,
        )?;
        return Ok(Render {
            samples: frames.packed(),
            rate,
            channels,
            report,
        });
    }
    let duration = p.duration.context("specify synth.duration in seconds")?;
    let frames = (duration * rate as f64).round() as usize;
    let gain = p.gain_db.unwrap_or(-12.);
    let fade = p.fade_ms.unwrap_or(1.);
    ensure!(
        (1..=8_388_608).contains(&frames)
            && (-160.0..=24.).contains(&gain)
            && (0.0..=1000.).contains(&fade),
        "invalid synth duration, gain_db or fade_ms"
    );
    let quality = p.quality;
    let os = quality.factor(&p)?;
    let clock = rate as usize * os;
    let settings = quality::Settings {
        base,
        rate,
        seed: p.seed,
        quality,
        os,
    };
    let mut work = 0usize;
    for g in &p.generators {
        let count = g.unison.as_ref().and_then(|u| u.voices).unwrap_or(1);
        ensure!((1..=16).contains(&count), "unison.voices must be 1..16");
        work += count;
        // Respect explicit position control and charge implicit scans to
        // the same work budget as user-authored automation.
        if matches!(g.wave,Wave::Resynthesis{frame_count,..} if frame_count!=Some(1))
            && g.position.is_none()
        {
            let target = format!("{}.position", g.id);
            if !p.envelopes.iter().any(|lane| lane.target == target)
                && !p.modulations.iter().any(|route| route.target == target)
            {
                p.envelopes.push(control::sweep(target, duration));
            }
        }
    }
    ensure!(
        work <= 128
            && frames * os <= 400_000_000 / (work + p.modulations.len() + p.envelopes.len()),
        "synthesis work budget exceeded"
    );
    let mut nodes = Vec::new();
    let mut report = Vec::new();
    let mut cycles = 0;
    for g in p.generators {
        check()?;
        let mut info = json!({"id":g.id});
        let node = Node::new(g, &settings, load, &mut info, check)?;
        cycles += node.cycles();
        ensure!(cycles <= 512, "combined wavetable budget exceeded");
        nodes.push(node);
        report.push(info);
    }
    ensure!(nodes.iter().any(|n| n.output), "no audible output enabled");
    let order = control::wire(
        &mut nodes,
        p.modulations,
        p.envelopes,
        clock,
        frames * os,
        os,
    )?;
    let mut outputs = vec![0.; nodes.len()];
    let mut samples = Vec::with_capacity(frames);
    let mut filter = Cascade::new(os);
    let amplitude = 10f64.powf(gain / 20.);
    let fade = (fade * rate as f64 / 1000.).min(frames as f64 / 2.);
    for i in 0..frames + filter.delay {
        if i % 512 == 0 {
            check()?;
        }
        let mut block = [[0.; 2]; 64];
        if i < frames {
            for (k, y) in block[..os].iter_mut().enumerate() {
                for &j in &order {
                    let n = &mut nodes[j];
                    let (mono, stereo) = n.tick((i * os + k) as u64, clock as f64, &outputs);
                    outputs[j] = mono;
                    if n.output {
                        y[0] += stereo[0];
                        y[1] += stereo[1];
                    }
                }
            }
        }
        let mut y = filter.down(&mut block);
        if i >= filter.delay {
            let pos = i - filter.delay;
            let edge = pos.min(frames - 1 - pos) as f64;
            let level = if fade > 0. {
                amplitude * (edge / fade).min(1.)
            } else {
                amplitude
            };
            y = y.map(|v| v * level);
            ensure!(y.iter().all(|v| v.is_finite()), "nonfinite synth output");
            if channels == 1 {
                y = [(y[0] + y[1]) * 0.5; 2]
            }
            samples.push(y);
        }
    }
    Ok(Render {
        samples,
        rate,
        channels,
        report: json!({"seed":p.seed,"generators":report,"voice_count":work,"sample_rate":rate,"frames":frames,"oversampling":os,"quality":quality,"working_rate":clock}),
    })
}
