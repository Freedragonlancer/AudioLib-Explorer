// crates/audiolib-dsp/src/synth/quality.rs
//! Offline synthesis precision, independent of the downstream FX clock.
use super::*;

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Quality {
    Preview,
    High,
    #[default]
    Ultra,
}

pub(super) struct Settings {
    pub base: f64,
    pub rate: u32,
    pub seed: u64,
    pub quality: Quality,
    pub os: usize,
}

impl Quality {
    pub fn factor(self, p: &Patch) -> Result<usize> {
        if let Some(os) = p.oversampling {
            ensure!(
                matches!(os, 4 | 8 | 16 | 32 | 64),
                "synth.oversampling must be 4, 8, 16, 32 or 64"
            );
            return Ok(os);
        }
        // Select one clock before rendering. Never change the clock, seed
        // sequence or filter state in the middle of an automation gesture.
        let mut factor = 16;
        for r in &p.modulations {
            if r.depth == 0. {
                continue;
            }
            match r.target.rsplit('.').next() {
                Some("pulse_width" | "phase") => {
                    let strong = r.depth.abs() >= 0.25 || r.target.ends_with(".pulse_width");
                    factor = factor.max(if strong { 64 } else { 32 });
                }
                Some("frequency_hz" | "position" | "pitch") => factor = factor.max(32),
                _ => {}
            }
        }
        Ok(match self {
            Self::Preview => 4,
            Self::High => factor / 2,
            Self::Ultra => factor,
        })
    }
    pub fn formula_size(self) -> usize {
        match self {
            Self::Preview => 16384,
            Self::High => 32768,
            Self::Ultra => 65536,
        }
    }
    pub fn taps(self) -> usize {
        match self {
            Self::Preview => 32,
            Self::High => 64,
            Self::Ultra => 128,
        }
    }
}
