// crates/audiolib-dsp/src/lib.rs
//! Stereo DSP shared by the file renderer and CLAP processor.
mod automation;
mod dispersion;
mod dynamics;
pub mod edit;
mod filter;
mod formula;
pub mod glide;
mod loudness;
mod processor;
pub mod synth;
mod transient;
mod up;
mod waveshaper;
use anyhow::{Result, ensure};
pub use formula::Formula;
pub use processor::Processor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use up::{convert, oversampled};
pub use waveshaper::{Definition as WaveDefinition, preview as preview_wave};

/// A mono stream is represented by two identical channels until export.
pub type Frame = [f64; 2];
/// Stable order used for the CLAP factory. Only append new effects.
pub const TYPES: [&str; 15] = [
    "filter",
    "eq",
    "compressor",
    "multiband_compressor",
    "expander",
    "multiband_expander",
    "saturator",
    "multiband_saturator",
    "ott",
    "pitch_shift",
    "soft_clipper",
    "maximizer",
    "multiband_transient_shaper",
    "bass_drop_shaper",
    "envelope",
];
pub const MODES: [&str; 10] = [
    "lowpass",
    "highpass",
    "bandpass",
    "notch",
    "allpass",
    "bell",
    "low_shelf",
    "high_shelf",
    "tilt",
    "bandstop",
];
pub const SHAPES: [&str; 5] = ["soft_clip", "asymmetric", "tape", "tube", "symmetric"];
/// Parameter values use engineering units, identical in recipes and CLAP.
#[derive(Debug, Clone, Serialize)]
pub struct Param {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: &'static str,
    pub choices: &'static [&'static str],
    pub structural: bool,
}
/// Build the host parameter table including all inactive band slots.
pub fn params(kind: &str) -> Vec<Param> {
    let mut v = vec![];
    let mut add = |group: usize,
                   key: &str,
                   min: f64,
                   max: f64,
                   default: f64,
                   unit,
                   choices: &'static [&'static str],
                   structural| {
        let name = if group == 0 {
            key.to_string()
        } else {
            format!("band{group}.{key}")
        };
        let id = name
            .bytes()
            .fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619))
            & 0x7fffffff;
        v.push(Param {
            id,
            name,
            min,
            max,
            default,
            unit,
            choices,
            structural,
        });
    };
    add(0, "bypass", 0., 1., 0., "", &["off", "on"], false);
    add(0, "input_db", -60., 36., 0., "dB", &[], false);
    add(0, "output_db", -60., 36., 0., "dB", &[], false);
    add(0, "mix", 0., 1., 1., "", &[], false);
    add(0, "oversampling", 4., 8., 4., "x", &[], true);
    if kind == "envelope" {
        add(0, "volume_db", -160., 24., 0., "dB", &[], false);
        add(0, "pan", -1., 1., 0., "", &[], false);
        return v;
    }
    if kind == "bass_drop_shaper" {
        add(0, "mode", 0., 1., 0., "", &["linear", "cascade"], true);
        add(0, "low_hz", 20., 18000., 40., "Hz", &[], true);
        add(0, "high_hz", 120., 24000., 840., "Hz", &[], true);
        add(0, "spread_ms", 0., 600., 160., "ms", &[], true);
        add(0, "direction", 0., 1., 0., "", &["down", "up"], true);
        add(0, "frequency_hz", 35., 18000., 180., "Hz", &[], true);
        add(0, "q", 0.35, 4., 0.6, "", &[], true);
        add(0, "stages", 1., 128., 32., "", &[], true);
        return v;
    }
    if kind == "soft_clipper" {
        add(0, "drive_db", 0., 36., 3., "dB", &[], false);
        add(0, "ceiling_db", -36., 0., -1., "dBFS", &[], false);
        add(0, "knee_db", 0., 24., 4., "dB", &[], false);
        add(0, "mode", 0., 1., 0., "", &["soft", "hard"], false);
        return v;
    }
    if kind == "maximizer" {
        add(0, "drive_db", 0., 30., 3., "dB", &[], false);
        add(0, "ceiling_db", -24., 0., -1., "dBTP", &[], false);
        add(0, "lookahead_ms", 0.5, 20., 4., "ms", &[], true);
        add(0, "release_ms", 5., 1000., 80., "ms", &[], false);
        add(0, "bass_protect", 0., 1., 0.7, "", &[], false);
        return v;
    }
    let multi = kind.starts_with("multiband") || kind == "ott";
    let eq = kind == "eq";
    let transient = kind == "multiband_transient_shaper";
    let dyns = kind.ends_with("compressor") || kind.ends_with("expander") || kind == "ott";
    if multi || eq {
        if kind != "ott" {
            add(
                0,
                "bands",
                if eq { 1. } else { 2. },
                if eq { 24. } else { 8. },
                if eq { 1. } else { 3. },
                "",
                &[],
                true,
            );
        }
        if multi {
            add(0, "phase", 0., 1., 0., "", &["linear", "minimum"], true);
            for (k, hz) in [120., 2500., 4000., 6000., 9000., 12000., 16000.]
                .into_iter()
                .enumerate()
                .take(if kind == "ott" { 2 } else { 7 })
            {
                add(
                    0,
                    &format!("crossover{}", k + 1),
                    20.,
                    180000.,
                    hz,
                    "Hz",
                    &[],
                    true,
                );
            }
        }
    }
    if kind == "ott" {
        add(0, "depth", 0., 1., 0.5, "", &[], false);
        add(0, "time", 0.1, 10., 1., "x", &[], false);
    }
    if dyns || transient {
        let (max, default) = if transient { (10., 1.) } else { (30., 0.) };
        add(0, "lookahead_ms", 0., max, default, "ms", &[], true);
        add(
            0,
            "sidechain",
            0.,
            1.,
            0.,
            "",
            &["internal", "external"],
            false,
        );
    }
    if kind == "filter" || eq {
        add(0, "phase", 0., 1., 0., "", &["minimum", "linear"], true);
    }
    if kind == "pitch_shift" {
        add(0, "semitones", -24., 24., 0., "st", &[], false);
        add(
            0,
            "preserve_formants",
            0.,
            1.,
            0.,
            "",
            &["off", "on"],
            false,
        );
        add(0, "transient_protect", 0., 1., 1., "", &[], false);
    }
    for g in if eq {
        1..=24
    } else if multi {
        1..=if kind == "ott" { 3 } else { 8 }
    } else {
        0..=0
    } {
        if g != 0 {
            add(g, "bypass", 0., 1., 0., "", &["off", "on"], false);
        }
        if eq || kind == "filter" {
            add(
                g,
                "mode",
                0.,
                9.,
                if eq { 5. } else { 0. },
                "",
                &MODES,
                false,
            );
            add(g, "frequency_hz", 5., 180000., 1000., "Hz", &[], false);
            add(
                g,
                "q",
                0.05,
                80.,
                std::f64::consts::FRAC_1_SQRT_2,
                "",
                &[],
                false,
            );
            add(g, "gain_db", -36., 36., 0., "dB", &[], false);
            add(g, "slope_db_oct", 6., 96., 12., "dB/oct", &[], true);
            add(
                g,
                "channel",
                0.,
                4.,
                0.,
                "",
                &["stereo", "mid", "side", "left", "right"],
                false,
            );
        } else if transient {
            add(g, "attack_db", -18., 18., 0., "dB", &[], false);
            add(g, "sustain_db", -18., 18., 0., "dB", &[], false);
            add(g, "attack_ms", 1., 150., 15., "ms", &[], false);
            add(g, "sustain_ms", 20., 2000., 180., "ms", &[], false);
            add(g, "sensitivity", 0., 1., 0.5, "", &[], false);
            add(g, "mix", 0., 1., 1., "", &[], false);
            add(g, "gain_db", -24., 12., 0., "dB", &[], false);
            add(g, "solo", 0., 1., 0., "", &["off", "on"], false);
        } else if dyns {
            add(
                g,
                "threshold_db",
                -120.,
                12.,
                if kind == "ott" { -12. } else { -18. },
                "dB",
                &[],
                false,
            );
            add(g, "ratio", 1., 100., 4., "", &[], false);
            add(g, "knee_db", 0., 48., 6., "dB", &[], false);
            add(g, "attack_ms", 0.01, 2000., 10., "ms", &[], false);
            add(g, "release_ms", 0.1, 10000., 100., "ms", &[], false);
            add(g, "hold_ms", 0., 2000., 0., "ms", &[], false);
            add(g, "link", 0., 1., 1., "", &[], false);
            add(
                g,
                "range_db",
                0.,
                120.,
                if kind == "ott" { 24. } else { 80. },
                "dB",
                &[],
                false,
            );
            add(g, "makeup_db", -36., 36., 0., "dB", &[], false);
            add(g, "detector", 0., 1., 0., "", &["peak", "rms"], false);
            if kind.ends_with("expander") {
                add(
                    g,
                    "mode",
                    0.,
                    2.,
                    0.,
                    "",
                    &["downward", "upward", "gate"],
                    false,
                );
                add(g, "hysteresis_db", 0., 36., 3., "dB", &[], false);
            }
            if kind == "ott" {
                add(g, "lower_db", -120., 0., -36., "dB", &[], false);
                add(g, "up_ratio", 1., 100., 3., "", &[], false);
            }
        } else if kind.ends_with("saturator") {
            add(g, "drive_db", 0., 48., 6., "dB", &[], false);
            if multi {
                add(
                    g,
                    "mode",
                    0.,
                    5.,
                    0.,
                    "",
                    &[
                        "soft_clip",
                        "asymmetric",
                        "tape",
                        "tube",
                        "symmetric",
                        "custom",
                    ],
                    false,
                );
            } else {
                add(g, "mode", 0., 4., 0., "", &SHAPES, false);
            }
            add(g, "bias", -0.9, 0.9, 0., "", &[], false);
            add(g, "match", 0., 1., 1., "", &[], false);
            if multi {
                add(g, "mix", 0., 1., 1., "", &[], false);
            }
        }
    }
    // Append controls after the old bank. Existing CLAP automation uses both
    // the parameter ID and the positional index in REAPER projects.
    if kind == "multiband_saturator" {
        add(
            0,
            "sidechain",
            0.,
            1.,
            0.,
            "",
            &["internal", "external"],
            false,
        );
        add(0, "key_mode", 0., 1., 0., "", &["band", "wide"], false);
        for g in 1..=8 {
            add(g, "trim_db", -48., 24., 0., "dB", &[], false);
            add(g, "tone_db", -18., 18., 0., "dB", &[], false);
            add(g, "curve_mix", 0., 1., 1., "", &[], false);
            add(g, "sc_threshold_db", -120., 0., -42., "dB", &[], false);
            add(g, "sc_range_db", 1., 96., 30., "dB", &[], false);
            add(g, "sc_attack_ms", 0.05, 2000., 8., "ms", &[], false);
            add(g, "sc_release_ms", 0.1, 10000., 95., "ms", &[], false);
            add(g, "sc_drive_db", -48., 48., 0., "dB", &[], false);
            add(g, "sc_bias", -1.8, 1.8, 0., "", &[], false);
            add(g, "sc_mix", -1., 1., 0., "", &[], false);
            add(g, "sc_curve_mix", -1., 1., 0., "", &[], false);
            add(g, "sc_trim_db", -48., 24., 0., "dB", &[], false);
        }
    }
    if kind == "multiband_compressor" {
        for g in 1..=8 {
            add(
                g,
                "mode",
                0.,
                2.,
                0.,
                "",
                &["compress", "soft_clip", "compress_clip"],
                false,
            );
            add(g, "clip_drive_db", 0., 36., 3., "dB", &[], false);
            add(g, "clip_ceiling_db", -48., 0., -6., "dBFS", &[], false);
            add(g, "clip_knee_db", 0., 24., 5., "dB", &[], false);
            add(g, "clip_mix", 0., 1., 1., "", &[], false);
        }
    }
    v
}
/// A frame-relative parameter change in engineering units.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub frame: u64,
    pub value: f64,
    #[serde(default)]
    pub shape: Shape,
}
#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Linear,
    Step,
    Smooth,
}
/// Interpolate sorted points. Frequency and rate are exponential.
pub fn curve(points: &[Point], frame: u64, initial: f64, log: bool) -> f64 {
    let i = points.partition_point(|p| p.frame <= frame);
    if i == 0 {
        return initial;
    }
    let a = &points[i - 1];
    let Some(b) = points.get(i) else {
        return a.value;
    };
    let t = (frame - a.frame) as f64 / (b.frame - a.frame) as f64;
    let t = match a.shape {
        Shape::Step => 0.,
        Shape::Smooth => t * t * (3. - 2. * t),
        Shape::Linear => t,
    };
    if log {
        a.value * (b.value / a.value).powf(t)
    } else {
        a.value + (b.value - a.value) * t
    }
}
/// Factory starting points; explicit recipe fields override saved values.
pub fn presets(kind: &str) -> Value {
    match kind {
        "filter" => {
            serde_json::json!({"rumble":{"mode":"highpass","frequency_hz":35,"slope_db_oct":24}})
        }
        "eq" => {
            serde_json::json!({"presence":{"bands":[{"frequency_hz":320,"gain_db":-2.,"q":0.8},{"frequency_hz":3000,"gain_db":1.5,"q":1.}]}})
        }
        "compressor" => {
            serde_json::json!({"dialogue":{"threshold_db":-21,"ratio":2.5,"attack_ms":12,"release_ms":120,"knee_db":8},"impact":{"attack_ms":30,"release_ms":70,"threshold_db":-16,"ratio":4}})
        }
        "bass_drop_shaper" => serde_json::json!({
            "sub_drop":{"mode":"linear","low_hz":40,"high_hz":840,"spread_ms":200},
            "tight_kick":{"mode":"linear","low_hz":45,"high_hz":455,"spread_ms":48},
            "reverse_rise":{"mode":"linear","direction":"up","low_hz":60,"high_hz":2060,"spread_ms":250},
            "phase_thump":{"mode":"cascade","frequency_hz":155,"q":0.5,"stages":32},
            "laser":{"mode":"cascade","frequency_hz":1450,"q":1.8,"stages":80}
        }),
        "multiband_transient_shaper" => serde_json::json!({
            "drum_punch":{"crossovers_hz":[125,2400],"bands":[
                {"attack_db":3.5,"sustain_db":-2,"attack_ms":24,"sustain_ms":150},
                {"attack_db":5,"sustain_db":-4,"attack_ms":12,"sustain_ms":115},
                {"attack_db":2,"sustain_db":-2.5,"attack_ms":5,"sustain_ms":80}]},
            "tight_low_end":{"crossovers_hz":[110,350],"bands":[
                {"attack_db":2.5,"sustain_db":-5,"attack_ms":32,"sustain_ms":180},
                {"attack_db":1.5,"sustain_db":-3,"attack_ms":16,"sustain_ms":130},
                {"bypass":true}]},
            "soften_clicks":{"crossovers_hz":[1500,3500],"bands":[
                {"bypass":true},{"attack_db":-3,"attack_ms":6},
                {"attack_db":-7,"attack_ms":4,"sensitivity":0.7}]},
            "room_tail":{"crossovers_hz":[220,3200],"bands":[
                {"bypass":true},{"attack_db":-2,"sustain_db":4,"sustain_ms":360},
                {"attack_db":-1.5,"sustain_db":2,"sustain_ms":250}]}
        }),
        "multiband_compressor" => {
            serde_json::json!({
                "low_control":{"crossovers_hz":[120,2400],"bands":[{"ratio":3,"threshold_db":-22},{"ratio":1.3},{"ratio":1}]},
                "premix_bass":{"crossovers_hz":[105,340],"bands":[
                    {"mode":"compress_clip","threshold_db":-14,"ratio":1.6,"attack_ms":32,"release_ms":150,"clip_drive_db":3,"clip_ceiling_db":-5,"clip_knee_db":5,"clip_mix":0.65},
                    {"mode":"soft_clip","clip_drive_db":5,"clip_ceiling_db":-9,"clip_knee_db":7,"clip_mix":0.55},
                    {"bypass":true}]},
                "impact":{"crossovers_hz":[135,2500],"bands":[
                    {"mode":"soft_clip","clip_drive_db":4,"clip_ceiling_db":-4,"clip_knee_db":4},
                    {"mode":"compress_clip","ratio":1.8,"threshold_db":-16,"attack_ms":20,"release_ms":85,"clip_drive_db":4,"clip_mix":0.6},
                    {"ratio":1.4,"attack_ms":15,"release_ms":60,"threshold_db":-12}]}
            })
        }
        "expander" => {
            serde_json::json!({"gentle":{"threshold_db":-48,"ratio":1.6,"range_db":15,"hold_ms":25}})
        }
        "multiband_expander" => {
            serde_json::json!({"quiet_highs":{"bands":[{"ratio":1},{"ratio":1},{"threshold_db":-48,"range_db":12,"ratio":2}]}})
        }
        "saturator" => serde_json::json!({"warm":{"mode":"tape","drive_db":5,"mix":0.25}}),
        "multiband_saturator" => {
            serde_json::json!({
                "body":{"bands":[{"drive_db":4,"mix":0.1},{"mode":"tube","drive_db":6,"mix":0.3},{"bypass":true}]},
                "prism_fold":{"crossovers_hz":[120,2150],"key_mode":"wide","bands":[
                    {"drive_db":2,"mix":0.14},
                    {"function":{"expr":"tanh(a*x)","to":"0.74*fold(b*x+0.27*x^2)+0.26*cheby(3,x)","vars":{"a":1.6,"b":2.65}},
                     "drive_db":4,"mix":0.5,"curve_mix":0.24,"sc_curve_mix":0.44,"sc_drive_db":4,"sc_trim_db":-1.1},
                    {"mode":"tape","mix":0.13,"sc_drive_db":-1.8}]},
                "valve_xy":{"crossovers_hz":[95,3200],"bands":[
                    {"bypass":true},{"xy":[[-1,-0.9],[-0.45,-0.78],[-0.13,-0.33],[0,0],[0.25,0.55],[0.49,0.74],[1,0.87]],"drive_db":5,"mix":0.28,"curve_mix":0.75,"sc_bias":0.05},{"mix":0.08}]}
            })
        }
        "soft_clipper" => serde_json::json!({
            "round":{"drive_db":4,"ceiling_db":-2,"knee_db":6},
            "drum_bus":{"drive_db":5,"ceiling_db":-1.5,"knee_db":2.5,"mix":0.8},
            "hard":{"mode":"hard","drive_db":2,"ceiling_db":-1}
        }),
        "maximizer" => serde_json::json!({
            "premix":{"drive_db":3,"ceiling_db":-3,"lookahead_ms":5,"release_ms":100,"bass_protect":0.8},
            "impact":{"drive_db":5,"ceiling_db":-1,"lookahead_ms":1.5,"release_ms":52,"bass_protect":0.6},
            "sub_safe":{"drive_db":3,"ceiling_db":-2,"lookahead_ms":7,"release_ms":145,"bass_protect":1}
        }),
        "ott" => serde_json::json!({"subtle":{"depth":0.2,"time":1.5}}),
        "pitch_shift" => {
            serde_json::json!({"vocal":{"preserve_formants":true,"transient_protect":0.8}})
        }
        _ => serde_json::json!({}),
    }
}
/// Optional XY transfer points per multiband saturator slot.
pub type WaveBank = [Option<WaveDefinition>; 8];
/// Unpacked parameters indexed in the same order on both backends.
#[derive(Clone, Debug)]
pub struct Settings {
    pub kind: String,
    pub specs: Vec<Param>,
    pub values: Vec<f64>,
    pub automation: Vec<(usize, Vec<Point>)>,
    /// Immutable control knots. Runtime coefficients are built at activation.
    pub xy: WaveBank,
}
impl Settings {
    pub fn index(&self, k: &str) -> Option<usize> {
        self.specs.iter().position(|p| p.name == k)
    }
    pub fn get(&self, k: &str) -> f64 {
        self.index(k).map_or(0., |i| self.values[i])
    }
    /// Parse a typed effect, rejecting misspellings, invalid units and unordered automation.
    pub fn parse(v: &Value, fs: u32, os: usize) -> Result<Self> {
        let kind = v["type"].as_str().unwrap_or("");
        ensure!(TYPES.contains(&kind), "unknown effect {kind}");
        if let Some(name) = v.get("preset") {
            let mut resolved = presets(kind)[name
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("invalid preset name"))?]
            .clone();
            let map = resolved
                .as_object_mut()
                .ok_or_else(|| anyhow::anyhow!("unknown {kind} preset"))?;
            for (key, x) in v.as_object().unwrap() {
                if key != "preset" {
                    map.insert(key.clone(), x.clone());
                }
            }
            return Self::parse(&resolved, fs, os);
        }
        let specs = params(kind);
        let values = specs.iter().map(|p| p.default).collect();
        let mut s = Self {
            kind: kind.to_string(),
            specs,
            values,
            automation: vec![],
            xy: Default::default(),
        };
        s.values[4] = os as f64;
        // Apply dotted overrides last, independently of JSON map ordering.
        let fields = v.as_object().unwrap();
        for (name, x) in fields
            .iter()
            .filter(|(k, _)| !k.contains('.'))
            .chain(fields.iter().filter(|(k, _)| k.contains('.')))
        {
            match name.as_str() {
                "type" => {}
                "automation" => {
                    for (key, a) in x
                        .as_object()
                        .ok_or_else(|| anyhow::anyhow!("automation must be an object"))?
                    {
                        let i = s
                            .index(key)
                            .ok_or_else(|| anyhow::anyhow!("unknown automation {key}"))?;
                        let spec = &s.specs[i];
                        let points = spec
                            .points(a, fs)
                            .map_err(|e| anyhow::anyhow!("invalid automation {key}: {e}"))?;
                        s.automation.push((i, points));
                    }
                }
                "bands" if x.is_array() => {
                    let bands = x.as_array().unwrap();
                    if kind == "ott" {
                        ensure!(bands.len() == 3, "OTT needs three bands")
                    } else {
                        s.set("bands", &Value::from(bands.len()), fs)?;
                    }
                    for (j, band) in bands.iter().enumerate() {
                        for (k, val) in band
                            .as_object()
                            .ok_or_else(|| anyhow::anyhow!("band must be an object"))?
                        {
                            s.set(&format!("band{}.{k}", j + 1), val, fs)?;
                        }
                    }
                }
                "crossovers_hz" => {
                    for (j, val) in x
                        .as_array()
                        .ok_or_else(|| anyhow::anyhow!("expected crossover array"))?
                        .iter()
                        .enumerate()
                    {
                        s.set(&format!("crossover{}", j + 1), val, fs)?;
                    }
                }
                _ => s.set(name, x, fs)?,
            }
        }
        // CLAP exposes every slot so a host can retain inactive settings.
        // Reject inaudible recipe edits rather than reporting false success.
        let count = s
            .automation
            .iter()
            .filter(|(i, _)| s.specs[*i].name == "bands")
            .flat_map(|(_, lane)| lane.iter().map(|pt| pt.value as usize))
            .fold(s.count(), usize::max);
        if kind == "multiband_saturator" {
            for n in 1..=count {
                let key = format!("band{n}.mode");
                let idx = s.index(&key).unwrap();
                let band = &v["bands"][n - 1];
                if s.xy[n - 1].is_some() && !fields.contains_key(&key) && band.get("mode").is_none()
                {
                    s.values[idx] = 5.;
                }
                let custom = s.values[idx] == 5.
                    || s.automation
                        .iter()
                        .any(|(i, l)| *i == idx && l.iter().any(|pt| pt.value == 5.));
                if !custom {
                    ensure!(
                        s.xy[n - 1].is_none()
                            && ["curve_mix", "sc_curve_mix"].iter().all(|k| {
                                let name = format!("band{n}.{k}");
                                !fields.contains_key(&name)
                                    && band.get(*k).is_none()
                                    && v["automation"].get(&name).is_none()
                            }),
                        "band{n} curve controls require custom mode with xy or function"
                    );
                }
            }
        }
        for key in fields.keys().chain(
            fields
                .get("automation")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|a| a.keys()),
        ) {
            if let Some((band, _)) = key.strip_prefix("band").and_then(|k| k.split_once('.')) {
                ensure!(band.parse::<usize>()? <= count, "inactive band in {key}");
            }
            if let Some(index) = key
                .strip_prefix("crossover")
                .filter(|k| !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()))
            {
                ensure!(
                    index.parse::<usize>()? < count,
                    "inactive crossover in {key}"
                );
            }
        }
        ensure!(s.values[4] == os as f64, "set oversampling once in quality");
        if kind == "bass_drop_shaper" {
            let inactive: &[&str] = if s.get("mode") == 0. {
                &["frequency_hz", "q", "stages"]
            } else {
                &["low_hz", "high_hz", "spread_ms", "direction"]
            };
            ensure!(
                inactive
                    .iter()
                    .all(|key| v.get(*key).is_none() && v["automation"].get(*key).is_none())
                    || s.automation
                        .iter()
                        .any(|(i, points)| s.specs[*i].name == "mode"
                            && points.iter().any(|p| p.value != s.values[*i])),
                "parameters do not apply to selected bass drop mode"
            );
        }
        s.validate(fs)?;
        if s.has_switches() {
            s.passes(fs)?;
        }
        if let Some(arr) = v["crossovers_hz"].as_array() {
            ensure!(
                arr.len() + 1 == s.count(),
                "need one fewer crossover than bands"
            );
        }
        Ok(s)
    }
    fn set(&mut self, key: &str, x: &Value, fs: u32) -> Result<()> {
        if self.kind == "multiband_saturator"
            && let Some((n, "xy" | "function")) =
                key.strip_prefix("band").and_then(|k| k.split_once('.'))
        {
            let slot = n.parse::<usize>()?;
            ensure!((1..=8).contains(&slot), "invalid xy band");
            ensure!(
                self.xy[slot - 1].is_none(),
                "provide only one xy or function per band"
            );
            self.xy[slot - 1] = Some(if key.ends_with(".xy") {
                WaveDefinition::Xy(serde_json::from_value(x.clone())?)
            } else {
                WaveDefinition::Function(serde_json::from_value(x.clone())?)
            });
            return Ok(());
        }
        let i = self
            .index(key)
            .ok_or_else(|| anyhow::anyhow!("unknown {} parameter {key}", self.kind))?;
        let p = &self.specs[i];
        let val = if let Some(name) = x.as_str() {
            p.choices.iter().position(|&s| s == name).map(|n| n as f64)
        } else {
            x.as_f64().or_else(|| {
                x.as_bool()
                    .filter(|_| p.choices.len() == 2)
                    .map(|b| u8::from(b) as f64)
            })
        };
        self.values[i] = val
            .filter(|n| p.valid(*n, fs))
            .ok_or_else(|| anyhow::anyhow!("invalid {key} for {}", self.kind))?;
        Ok(())
    }
    /// A final, enabled maximizer with a fixed ceiling also requests a file
    /// check including both zero-padded boundaries and output quantization.
    pub fn file_ceiling(&self) -> Option<f64> {
        (self.kind == "maximizer"
            && self.get("bypass") == 0.
            && !self
                .automation
                .iter()
                .any(|(i, _)| matches!(self.specs[*i].name.as_str(), "ceiling_db" | "bypass")))
        .then(|| self.get("ceiling_db"))
    }
    pub fn count(&self) -> usize {
        if self.kind == "ott" {
            3
        } else {
            (self.get("bands") as usize).max(1)
        }
    }
    pub fn validate(&self, fs: u32) -> Result<()> {
        ensure!(
            self.specs.len() == self.values.len()
                && self.values.len() >= 5
                && self
                    .specs
                    .iter()
                    .zip(&self.values)
                    .all(|(p, x)| p.valid(*x, fs)),
            "invalid parameter value for sample rate"
        );
        ensure!(
            (8000..=384000).contains(&fs) && matches!(self.values[4], 4.0 | 8.0),
            "unsupported sample rate or oversampling"
        );
        // A magnitude-only FIR has no all-pass rotation. Validate each
        // active band here, including offline structural passes and host states.
        if matches!(self.kind.as_str(), "eq" | "filter") && self.get("phase") == 1. {
            for band in 1..=self.count() {
                let prefix = if self.kind == "eq" {
                    format!("band{band}.")
                } else {
                    String::new()
                };
                ensure!(
                    self.get(&format!("{prefix}channel")) == 0.,
                    "linear phase requires static stereo bands"
                );
                ensure!(
                    self.get(&format!("{prefix}mode")) != 4.,
                    "allpass requires minimum phase"
                );
            }
        }
        if self.kind == "bass_drop_shaper" && self.get("mode") == 0. {
            ensure!(
                self.get("high_hz") - self.get("low_hz") >= 100.
                    && self.get("high_hz") < fs as f64 * 0.5,
                "bass drop requires a band at least 100 Hz wide below Nyquist"
            );
        }
        if self.kind == "multiband_saturator" {
            for (b, xy) in self.xy.iter().enumerate() {
                if let Some(knots) = xy {
                    knots.prepare()?;
                }
                let i = self.index(&format!("band{}.mode", b + 1)).unwrap();
                if self.values[i] == 5.
                    || self
                        .automation
                        .iter()
                        .any(|(k, p)| *k == i && p.iter().any(|x| x.value == 5.))
                {
                    ensure!(
                        xy.is_some(),
                        "custom mode requires band{}.xy or function",
                        b + 1
                    );
                }
            }
        }
        if self.index("crossover1").is_some() {
            let mut prev = 0.;
            for j in 1..self.count() {
                let f = self.get(&format!("crossover{j}"));
                ensure!(
                    f > prev && f < fs as f64 / 2.,
                    "invalid crossover order or Nyquist"
                );
                prev = f;
            }
        }
        Ok(())
    }
}
impl Param {
    pub fn valid(&self, x: f64, fs: u32) -> bool {
        (self.min..=self.max).contains(&x)
            && (self.choices.is_empty() || x.fract() == 0.)
            && (self.name != "oversampling" || matches!(x, 4. | 8.))
            && (!self.name.ends_with("frequency_hz") || x < fs as f64 / 2.)
            && (!matches!(self.name.as_str(), "bands" | "stages") || x.fract() == 0.)
            && (!self.name.ends_with("slope_db_oct") || x % 6. == 0.)
    }
}
pub(crate) fn gain(db: f64) -> f64 {
    (db * std::f64::consts::LN_10 / 20.).exp()
}

impl Settings {
    /// Portable plugin chunk keyed by stable parameter IDs.
    pub fn state(&self) -> Vec<u8> {
        let mut bytes = b"ALD1".to_vec();
        bytes.push(TYPES.iter().position(|k| *k == self.kind).unwrap() as u8);
        for (p, x) in self.specs.iter().zip(&self.values) {
            bytes.extend(p.id.to_le_bytes());
            bytes.extend(x.to_le_bytes());
        }
        if self.xy.iter().any(Option::is_some) {
            let mut state = b"ALW2".to_vec();
            state.extend((bytes.len() as u32).to_le_bytes());
            state.extend(bytes);
            // Bounded finite XY pairs and restricted ASCII expressions.
            state.extend(serde_json::to_vec(&self.xy).expect("serializable wave bank"));
            return state;
        }
        bytes
    }
    pub fn load_state(&mut self, b: &[u8]) -> Result<()> {
        self.xy = Default::default();
        let b = if b.starts_with(b"ALW2") {
            ensure!(
                self.kind == "multiband_saturator" && (16..=65536).contains(&b.len()),
                "bad XY state"
            );
            let size = u32::from_le_bytes(b[4..8].try_into()?) as usize;
            ensure!(size <= b.len() - 16, "short XY state");
            let (bank, tail) = b[8..].split_at(size);
            self.xy = serde_json::from_slice(tail)?;
            bank
        } else {
            b
        };
        ensure!(
            b.starts_with(b"ALD1")
                && b.len() >= 5
                && TYPES.get(b[4] as usize) == Some(&self.kind.as_str())
                && (b.len() - 5).is_multiple_of(12),
            "bad state"
        );
        // Missing parameters in older ALD1 chunks must recall their original
        // defaults even when the previous project used the new band modes.
        for (spec, value) in self.specs.iter().zip(&mut self.values) {
            *value = spec.default;
        }
        for rec in b[5..].chunks_exact(12) {
            let id = u32::from_le_bytes(rec[..4].try_into()?);
            let x = f64::from_le_bytes(rec[4..].try_into()?);
            if let Some(i) = self.specs.iter().position(|p| p.id == id) {
                ensure!(self.specs[i].valid(x, 384000), "invalid parameter state");
                self.values[i] = x;
            }
        }
        self.validate(384000)
    }
}
#[cfg(test)]
mod tests;
