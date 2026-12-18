// crates/audiolib-core/src/timbre.rs
//! Versioned acoustic search contracts shared by local libraries and remote snapshots.
use crate::{AudioFile, Error, Result};
use serde::{Deserialize, Serialize};

/// Change this when feature semantics, quantization, or event boundaries change.
pub const VERSION: u32 = 4;
/// Number of spectral, envelope and periodicity coefficients.
pub const DIMS: usize = 384;
/// Original Mel, envelope, variability and periodicity block, peak-normalized together.
pub const BASE_DIMS: usize = 304;
/// Signed shifts to apply to the candidate at constant tempo, in semitones.
pub const SHIFTS: [i8; 9] = [0, -3, 3, -5, 5, -7, 7, -12, 12];
/// Limit work per query, including audio segments from a multi-event reference.
pub const MAX_REFERENCES: usize = 16;
/// Maximum number of matches/variations exposed in one response.
pub const MAX_HITS: usize = 100;

/// Indexed record identity without annotations or native database handles.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: i64,
    pub path: String,
    pub size: u64,
    pub mtime: Option<i64>,
    pub rate: u32,
    pub channels: u16,
}
impl From<&AudioFile> for Source {
    fn from(f: &AudioFile) -> Self {
        Self {
            id: f.id,
            path: f.file_path.clone(),
            size: f.file_size,
            mtime: f.source_mtime_ns,
            rate: f.sample_rate,
            channels: f.channels,
        }
    }
}

/// Half-open range of original source frames. Zero end is only valid on a query input (EOF).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub start: u64,
    pub end: u64,
}
/// Eight time bins. High/low nibbles are tonal/noise fractions, 255 means insufficient evidence.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub values: Vec<u8>,
    pub tone: [u8; 8],
    pub duration_ms: u32,
    /// Stable spectral peak in Hz, or zero for an uncertain pitch.
    pub peak_hz: u16,
}
impl Feature {
    /// Validate an untrusted client or index entry before using SIMD-friendly fixed ranges.
    pub fn validate(&self) -> Result<()> {
        if self.values.len() != DIMS
            || !self.values[..BASE_DIMS].contains(&255)
            || self.duration_ms == 0
            || self.peak_hz > 8000
            || self
                .tone
                .iter()
                .any(|b| *b != 255 && (b >> 4) + (b & 15) > 16)
        {
            return Err(Error::Validation("Invalid acoustic feature".into()));
        }
        Ok(())
    }
    /// Active-frame fractions. Uncertain bins have neither strong tone nor strong noise.
    pub fn fractions(&self) -> (f32, f32) {
        let (mut t, mut n, mut d) = (0u32, 0u32, 0u32);
        for &b in &self.tone {
            if b != 255 {
                t += u32::from(b >> 4);
                n += u32::from(b & 15);
                d += 15;
            }
        }
        (t as f32 / d.max(1) as f32, n as f32 / d.max(1) as f32)
    }
}
/// A detected event or an analysis window within continuous sound.
#[derive(Debug, Clone)]
pub struct Event {
    pub range: Range,
    pub feature: Feature,
}
/// Relative frequency/shape weighting during candidate selection and reranking.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Overall,
    Timbre,
    Envelope,
    Movement,
    Pitch,
    Custom,
}

/// Relative contribution of each acoustic aspect for custom scoring.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Weights {
    pub overall: u8,
    pub timbre: u8,
    pub movement: u8,
    pub envelope: u8,
    pub pitch: u8,
}
impl Default for Weights {
    fn default() -> Self {
        Self {
            overall: 35,
            timbre: 30,
            movement: 15,
            envelope: 15,
            pitch: 5,
        }
    }
}
impl Weights {
    /// Stable order for the scorer, command line and desktop controls.
    pub fn values(&self) -> [u8; 5] {
        [
            self.overall,
            self.timbre,
            self.movement,
            self.envelope,
            self.pitch,
        ]
    }
}
/// Optional tonal preference. Mixed evidence remains neutral by default.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Bias {
    #[default]
    Auto,
    Tonal,
    Noise,
}
/// Search preferences are independent of keyword search state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub mode: Mode,
    pub bias: Bias,
    pub weights: Weights,
    pub transpose: bool,
    pub explore: bool,
    pub dtw: bool,
    pub strict_duration: bool,
    pub strict_pitch: bool,
    pub group_files: bool,
    pub limit: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::Overall,
            bias: Bias::Auto,
            weights: Weights::default(),
            transpose: false,
            explore: false,
            dtw: true,
            strict_duration: false,
            strict_pitch: false,
            group_files: true,
            limit: 30,
        }
    }
}
/// Guards a server-side reference against stale snapshot IDs. Never send filesystem paths.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub id: i64,
    pub stamp: String,
    #[serde(default)]
    pub range: Range,
}
/// Network queries contain only acoustic descriptors or guarded library references.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub version: u32,
    #[serde(default)]
    pub features: Vec<Feature>,
    #[serde(default)]
    pub refs: Vec<Reference>,
    #[serde(default)]
    pub options: Options,
}
impl Query {
    /// Empty request builder using the current feature format.
    pub fn new(options: Options) -> Self {
        Self {
            version: VERSION,
            features: vec![],
            refs: vec![],
            options,
        }
    }
    /// Bound CPU and response sizes before audio access.
    pub fn validate(&self) -> Result<()> {
        let weights = self.options.weights.values();
        if self.version != VERSION
            || weights.iter().any(|v| *v > 100)
            || (self.options.mode == Mode::Custom && weights == [0; 5])
            || !(1..=MAX_HITS).contains(&self.options.limit)
            || !(1..=MAX_REFERENCES).contains(&(self.features.len() + self.refs.len()))
            || self.refs.iter().any(|r| {
                r.stamp.len() != 64
                    || !r.stamp.bytes().all(|x| x.is_ascii_hexdigit())
                    || (r.range.end != 0 && r.range.start >= r.range.end)
            })
        {
            return Err(Error::Validation(
                "Invalid audio query, limit, or feature version".into(),
            ));
        }
        self.features.iter().try_for_each(Feature::validate)
    }
}
/// One matched range. Ordinals are 1-based in the source, even after ranking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    pub ordinal: u32,
    pub representative: u32,
    pub range: Range,
    pub score: f32,
    /// Suggested pitch adjustment for audition, never a change to the source frames.
    pub semitones: i8,
    pub tone: [u8; 8],
}
/// File group in descending order of best matching event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hit {
    pub id: i64,
    pub stamp: String,
    pub rate: u32,
    pub events: u32,
    pub representatives: u32,
    pub matches: Vec<Match>,
}
/// Distinct library members covered by current DSP entries, independent of any job or UI scope.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexCoverage {
    /// Top-level folders in the library tree with at least one covered file.
    pub root_folders: u64,
    /// Album entities with at least one covered file. Untagged files do not create an album.
    pub albums: u64,
    /// Non-missing files with matching source stamps and at least one DSP representative.
    pub files: u64,
}

/// Current sidecar sizes and cached vector allocations, in bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStorage {
    pub dsp_disk: u64,
    pub style_disk: u64,
    pub dsp_memory: u64,
    pub style_memory: u64,
}

/// The caller resolves these catalog IDs against its own bound library snapshot.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexInventory {
    pub coverage: IndexCoverage,
    pub folders: Vec<(i64, u64)>,
    pub albums: Vec<(i64, u64)>,
    pub storage: IndexStorage,
}

/// Cancellable indexing job status and persistent coverage.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// Unique job used to bind a client's Style worker to exactly this DSP selection.
    pub job: Option<String>,
    /// Optional library folder including descendants.
    pub folder_id: Option<i64>,
    /// Library album when indexing only an album.
    pub album_id: Option<i64>,
    /// Number of explicit scopes in a combined build. Older servers report zero.
    pub scope_count: usize,
    /// Eligible source count. Unknown on older servers and during planning.
    pub total: u64,
    /// Bounded analysis concurrency.
    pub workers: u32,
    /// Size of successfully analyzed inputs, excluding cache hits.
    pub input_bytes: u64,
    /// Time spent running, excluding explicit pauses.
    pub elapsed_ms: u64,
    pub indexed: u64,
    pub events: u64,
    pub representatives: u64,
    pub checked: u64,
    pub updated: u64,
    pub failed: u64,
    pub running: bool,
    pub paused: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}
/// Index operations. Only status and retrieval are read operations.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Status,
    Build,
    Pause,
    Resume,
    Cancel,
}
