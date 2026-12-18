// crates/audiolib-core/src/similarity.rs
//! Optional similarity tools. Library identity comes from the bound transport, never a path.
use crate::{
    Error, Result, style,
    timbre::{Feature, Hit, Query, Range, Reference},
};
use serde::{Deserialize, Serialize};

/// Empty means all eligible files. Folder and album are mutually exclusive.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Scope {
    pub folder_id: Option<i64>,
    pub album_id: Option<i64>,
}
impl Scope {
    /// Reject ambiguous or sentinel IDs instead of widening the request.
    pub fn validate(self) -> Result<()> {
        if self.folder_id.is_some() && self.album_id.is_some()
            || self.folder_id.or(self.album_id).is_some_and(|v| v <= 0)
        {
            return Err(Error::Validation("Choose one folder or album".into()));
        }
        Ok(())
    }
    /// Whether membership needs to be resolved.
    pub fn selected(self) -> bool {
        self.folder_id.is_some() || self.album_id.is_some()
    }
}
/// Auto permits an explicit DSP-only result when client inference is unavailable.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Auto,
    Both,
    Dsp384,
    Style128,
}
/// Optional boosts never change the original per-channel scores.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hints {
    pub channel: Channel,
    pub keyword: String,
    pub scope: Scope,
    pub prefer: bool,
    pub positive: Vec<Reference>,
    pub negative: Vec<Reference>,
    /// Positions in Query::features carrying additional positive weight. No client paths.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub positive_indices: Vec<usize>,
    /// Client-supplied negative examples are only used to rerank, never to seed recall.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub negative_features: Vec<Feature>,
}
fn valid(r: &Reference) -> bool {
    r.id > 0
        && r.stamp.len() == 64
        && r.stamp.bytes().all(|b| b.is_ascii_hexdigit())
        && (r.range == Range::default() || r.range.end > r.range.start)
}
impl Hints {
    /// Bound input before opening media or loading an encoder.
    pub fn validate(&self) -> Result<()> {
        self.scope.validate()?;
        if (self.prefer && !self.scope.selected())
            || self.keyword.chars().count() > 500
            || self.keyword.contains('\0')
            || self.positive.len() + self.positive_indices.len() > 8
            || self.negative.len() + self.negative_features.len() > 8
            || self.positive_indices.iter().enumerate().any(|(i, n)| {
                *n >= crate::timbre::MAX_REFERENCES || self.positive_indices[..i].contains(n)
            })
            || self
                .positive
                .iter()
                .chain(&self.negative)
                .any(|r| !valid(r))
            || self.positive.iter().any(|r| self.negative.contains(r))
        {
            return Err(Error::Validation(
                "Invalid audio scope, keyword or feedback".into(),
            ));
        }
        self.negative_features
            .iter()
            .try_for_each(Feature::validate)
    }
}
/// All embeddings are produced on the client. The server resolves library references.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub query: Query,
    pub style: Option<style::Search>,
    pub hints: Hints,
}
impl Request {
    /// Require the same exclusion list for both channels.
    pub fn validate(&self) -> Result<()> {
        self.hints.validate()?;
        self.query.validate()?;
        if let Some(s) = &self.style {
            s.validate()?;
        }
        if self
            .query
            .refs
            .iter()
            .any(|r| !valid(r) || self.hints.negative.contains(r))
            || self
                .hints
                .positive_indices
                .iter()
                .any(|&i| i >= self.query.features.len())
            || self
                .hints
                .positive
                .iter()
                .any(|r| !self.query.refs.contains(r))
            || self
                .style
                .as_ref()
                .is_some_and(|s| s.exclude != self.query.refs)
            || (matches!(self.hints.channel, Channel::Style128 | Channel::Both)
                && self.style.is_none())
            || (self.hints.channel == Channel::Dsp384 && self.style.is_some())
        {
            return Err(Error::Validation(
                "Inconsistent similarity channels or feedback".into(),
            ));
        }
        Ok(())
    }
}
/// Quantized, gain-independent measurements already present in DSP feature version 4.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub duration_ms: u32,
    pub peak_hz: Option<u16>,
    pub tonal: Option<f32>,
    pub noise: Option<f32>,
    pub envelope: [u8; 12],
    pub pitch_hz: [Option<u16>; 12],
    pub brightness: [u8; 4],
    pub roughness: [u8; 4],
    pub transients: [u8; 4],
    pub attack: [u8; 4],
    pub tail: [u8; 4],
}
impl Summary {
    /// A spectral peak is not guaranteed to be the fundamental. Unknown tone is not noise.
    pub fn from_feature(f: &Feature) -> Result<Self> {
        f.validate()?;
        let x = &f.values;
        let (t, n) = f.fractions();
        let known = f.tone.iter().any(|&b| b != 255);
        let four = |i: usize| x[i..i + 4].try_into().unwrap();
        Ok(Self {
            duration_ms: f.duration_ms,
            peak_hz: (f.peak_hz > 0).then_some(f.peak_hz),
            tonal: known.then_some(t),
            noise: known.then_some(n),
            envelope: x[240..252].try_into().unwrap(),
            pitch_hz: std::array::from_fn(|i| {
                let v = x[344 + i];
                (v >= 32).then(|| (31.25 * 2f32.powf((v as f32 - 32.) * 8. / 223.)).round() as u16)
            }),
            brightness: four(372),
            roughness: four(376),
            transients: four(380),
            attack: four(364),
            tail: four(368),
        })
    }
}
/// Independent channel evidence for one exact source interval.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evidence {
    pub dsp_rank: Option<usize>,
    pub style_rank: Option<usize>,
    pub dsp_score: Option<f32>,
    pub style_score: Option<f32>,
    pub keyword_fraction: f32,
    pub in_scope: bool,
    pub positive: f32,
    pub negative: f32,
    pub rank_score: f32,
    pub summary: Summary,
}
/// One verified hit and evidence for its best interval.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ranked {
    pub hit: Hit,
    pub evidence: Evidence,
}
/// Ranked output. Missing Style data is reported to the caller.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub results: Vec<Ranked>,
    pub dsp_count: usize,
    pub style_count: usize,
    pub warnings: Vec<String>,
}
/// Bounded, authenticated analysis or preview request.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clips {
    pub refs: Vec<Reference>,
    pub preview_ms: Option<u32>,
}
impl Clips {
    /// At most 12 clips, 5 seconds each, with no filesystem names.
    pub fn validate(&self) -> Result<()> {
        if !(1..=12).contains(&self.refs.len())
            || self.refs.iter().any(|r| !valid(r))
            || self.preview_ms.is_some_and(|v| !(100..=5000).contains(&v))
        {
            return Err(Error::Validation("Invalid audio preview request".into()));
        }
        Ok(())
    }
}
/// Preview payloads are mono 16 kHz PCM16 WAV. Coordinates always refer to original frames.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub reference: Reference,
    pub sample_rate: u32,
    pub summary: Option<Summary>,
    pub wav_base64: Option<String>,
}
/// Optional P3.3 integration point. No network provider is installed or invoked by P3.2.
pub trait AudioReviewer: Send + Sync {
    /// Return a ranking of input indices after explicit host consent for this exact batch.
    fn review(
        &self,
        reference: &Clip,
        candidates: &[Clip],
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<usize>>;
}
