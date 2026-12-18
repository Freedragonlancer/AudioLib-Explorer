// crates/audiolib-core/src/style.rs
//! CPU-only Style 128 transport types. A model hash binds weights and PCA coordinates.
use crate::{
    Error, Result,
    timbre::{MAX_HITS, MAX_REFERENCES, Reference},
};
use serde::{Deserialize, Serialize};

/// Public CC0-fitted encoder, including the PCA basis and centering.
pub const MODEL: &str = "7906cf29227ad18b7a67e834021ae96fb240cba81845fab6d2e4fd36c8961086";
/// Prior, locally supplied encoder. Never download this generation from public releases.
pub const LEGACY_MODEL: &str = "8f19042b7c70d6cb6e3e758108288a1611f859911f2b56cb6b438056a4981c09";

/// Select one coordinate space for the process lifetime, including database and HTTP workers.
/// Legacy mode is an explicit rollback for installations that already have the original pack.
pub fn legacy() -> bool {
    static LEGACY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LEGACY.get_or_init(|| std::env::var_os("AUDIOLIB_STYLE_LEGACY").is_some_and(|v| v == "1"))
}

/// Digest required on both ends of every Style request.
pub fn active_model() -> &'static str {
    if legacy() { LEGACY_MODEL } else { MODEL }
}
/// Byte length of the digest-pinned Style 128 encoder.
pub const MODEL_BYTES: usize = 58_365_325;
/// Fixed INT8 dimension; -128 is reserved.
pub const WIDTH: usize = 128;
/// At most this many spectrograms are leased to a worker per request.
pub const BATCH: usize = 8;
/// Negotiated binary batches, also bounded by the maximum number of spectra per lease.
pub const MAX_WIRE_BATCH: usize = 32;

/// Reject foreign feature spaces before accepting or comparing any coordinates.
pub fn check_model(key: &str) -> Result<()> {
    if key != active_model() {
        return Err(Error::Validation(
            "Incompatible Style 128 model / 请选择与服务器及索引一致的模型版本".into(),
        ));
    }
    Ok(())
}
/// One normalized quantized embedding.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct Vector(pub Vec<i8>);
impl Vector {
    /// Validate dimension and normalization, including all-zero inputs.
    pub fn validate(&self) -> Result<()> {
        if self.0.len() != WIDTH
            || self.0.contains(&i8::MIN)
            || !self.0.iter().any(|x| x.unsigned_abs() == 127)
        {
            return Err(Error::Validation("Invalid Style 128 vector".into()));
        }
        Ok(())
    }
}

/// Server-visible coverage. A lease survives only for a bounded interval.
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Coverage {
    pub model: String,
    pub indexed: u64,
    /// Representatives eligible for inference, excluding confirmed quiet slots.
    pub total: u64,
    pub leased: u64,
    /// Separately tracked quiet representatives. Absent on pre-sparse servers.
    #[serde(default)]
    pub quiet: u64,
}
/// Job request, ordered by original file ID.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub model: String,
    pub after: i64,
    /// DSP selection token. Absent on older clients requesting full coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}
/// Ordered work, containing only short log Mel spectra, never paths or file contents.
#[derive(Debug, Serialize, Deserialize)]
pub struct Batch {
    pub token: String,
    pub next: i64,
    pub spectra: Vec<String>,
    /// The next cursor does not depend on this ticket. Older servers issue serial batches.
    #[serde(default)]
    pub prefetch: bool,
    /// Total skipped in this reply, including quiet intervals for older clients.
    pub skipped: u32,
    /// Subset of skipped known to be quiet rather than a transient file error.
    #[serde(default)]
    pub quiet: u32,
    pub done: bool,
}
/// A single-use ticket. An empty upload releases the lease without committing any data.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submit {
    pub model: String,
    pub token: String,
    pub vectors: Vec<Vector>,
}
/// Request to materialize a reference from a snapshot-bound file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub model: String,
    pub reference: Reference,
}
/// Reuse stored embeddings when possible. Custom selections need fresh client inference.
#[derive(Debug, Serialize, Deserialize)]
pub enum Seed {
    Indexed(Vec<Vector>),
    Spectra(Vec<String>),
}
/// Pure audio similarity, independent of the DSP ranking knobs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub model: String,
    pub vectors: Vec<Vector>,
    pub exclude: Vec<Reference>,
    pub limit: usize,
    pub explore: bool,
    pub group_files: bool,
}
impl Search {
    /// Verify caps and input data on both sides of the connection.
    pub fn validate(&self) -> Result<()> {
        check_model(&self.model)?;
        if !(1..=MAX_HITS).contains(&self.limit)
            || !(1..=MAX_REFERENCES).contains(&self.vectors.len())
            || self.exclude.len() > MAX_REFERENCES
        {
            return Err(Error::Validation("Invalid Style 128 search size".into()));
        }
        self.vectors.iter().try_for_each(Vector::validate)
    }
}
/// An identity-bound set of matches for the 3D view, in display order.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapRequest {
    pub model: Option<String>,
    pub points: Vec<Reference>,
}
/// Neighbors refer to result row indices, independent of UI rotation or zoom.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub xyz: [f32; 3],
    pub neighbors: Vec<usize>,
}
/// A bounded 3D projection. Playback always uses the original hit and its verified range.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Map {
    pub nodes: Vec<Node>,
}
impl Map {
    /// Never publish a corrupted coordinate or a neighbor referring to a missing row.
    pub fn validate(&self, n: usize) -> Result<()> {
        if n == 0
            || n > MAX_HITS
            || self.nodes.len() != n
            || self.nodes.iter().enumerate().any(|(i, p)| {
                p.xyz.iter().any(|x| !x.is_finite() || x.abs() > 1.01)
                    || p.neighbors.len() > 4
                    || p.neighbors.iter().any(|j| *j >= n || *j == i)
            })
        {
            return Err(Error::Validation("Invalid timbre map".into()));
        }
        Ok(())
    }
}
