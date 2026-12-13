// crates/audiolib-core/src/dsp.rs
//! Version-one Agent DSP document. Timeline frames and source offsets are distinct.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// One explicit input file or a versioned reference scoped to the request's library.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Media {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_ref: Option<String>,
    pub start_frame: u64,
    pub end_frame: Option<u64>,
}
impl Media {
    pub fn validate(&self) -> Result<()> {
        if self.path.is_some() == self.asset_ref.is_some()
            || self.end_frame.is_some_and(|e| e <= self.start_frame)
        {
            return Err(Error::Validation(
                "Need path or asset_ref and a non-empty source interval".into(),
            ));
        }
        Ok(())
    }
}
/// Alternate media occupying one shared item extent.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Take {
    pub name: String,
    pub guid: String,
    pub input: Media,
    pub effects: Vec<Value>,
    pub gain_db: f64,
    pub pan: f64,
    pub offset_frames: usize,
}
/// Align a frame of the original recording to a project sync point.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub source_frame: u64,
    pub project_frame: usize,
}
/// All positions and lengths are project frames. Only active_take plays.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Item {
    pub guid: String,
    pub position: usize,
    pub length: Option<usize>,
    pub fade_in: usize,
    pub fade_out: usize,
    pub snap_offset: usize,
    pub anchor: Option<Anchor>,
    pub gain_db: f64,
    pub mute: bool,
    pub active_take: usize,
    pub takes: Vec<Take>,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tap {
    PreFx,
    PreFader,
    #[default]
    PostFader,
}
/// A send can feed channels 1/2 or the separate sidechain input 3/4.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SendRoute {
    pub to: String,
    pub tap: Tap,
    pub gain_db: f64,
    pub sidechain: bool,
}
/// Ordinary tracks, returns and groups share one signal path.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub guid: String,
    pub color: Option<u32>,
    pub parent: Option<String>,
    pub mute: bool,
    pub solo: bool,
    pub gain_db: f64,
    pub pan: f64,
    /// Piecewise-linear [project frame, dB] and [project frame, pan].
    pub volume_envelope: Vec<[f64; 2]>,
    pub pan_envelope: Vec<[f64; 2]>,
    pub sends: Vec<SendRoute>,
    pub effects: Vec<Value>,
    pub items: Vec<Item>,
}
/// Portable project v1, independent of desktop state.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default = "rate")]
    pub sample_rate: u32,
    #[serde(default = "channels")]
    pub channels: u16,
    #[serde(default)]
    pub frames: Option<usize>,
    #[serde(default)]
    pub oversampling: Option<usize>,
    #[serde(default)]
    pub attenuation_db: f64,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub master: Vec<Value>,
    #[serde(default)]
    pub markers: Vec<Marker>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub name: String,
    pub frame: usize,
    pub end_frame: Option<usize>,
}
fn rate() -> u32 {
    48000
}
fn channels() -> u16 {
    2
}
fn version() -> u32 {
    1
}
