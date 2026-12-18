// crates/audiolib-remote/src/style.rs
//! Local inference only. Paths and native runtime identities are chosen on the client.
mod cuda_pack;
pub mod device;
pub mod install;
mod metrics;
mod pipeline;
use audiolib_core::{Error, Result, style::*};
use device::Mode;
use ort::{ep, session::Session, value::Tensor};
pub(crate) use pipeline::retry_busy;
use std::{path::PathBuf, sync::OnceLock};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Runtime {
    library: PathBuf,
    cuda: Option<PathBuf>,
    cudnn: Option<PathBuf>,
}
fn fail(msg: impl std::fmt::Display) -> Error {
    Error::Validation(format!("Style 128: {msg}"))
}
/// One session per indexing job, reused for every batch. The server never loads this module.
pub struct Encoder {
    session: Session,
    automatic: bool,
    backend: &'static str,
    fallback: Option<String>,
}

// ORT keeps the first native library for the process lifetime, even after a session closes.
static LOADED: OnceLock<std::result::Result<PathBuf, String>> = OnceLock::new();
impl Encoder {
    /// Load only the locally configured runtime. GPU can be required, disabled or selected automatically.
    pub fn open() -> Result<Self> {
        Self::open_for(Mode::current()?)
    }
    /// Check inference with a fixed synthetic mel input, including Auto's actual fallback.
    pub fn verify() -> Result<Self> {
        Self::verify_for(Mode::current()?)
    }
    fn verify_for(mode: Mode) -> Result<Self> {
        let mut encoder = Self::open_for(mode)?;
        encoder.project(vec![-60.; audiolib_audio::timbre::style::FEATURES])?;
        Ok(encoder)
    }
    fn needs_restart(cfg: &Runtime, mode: Mode) -> bool {
        mode != Mode::Cpu
            && LOADED.get().is_some_and(|loaded| {
                loaded.as_ref().is_err() || loaded.as_ref().is_ok_and(|path| path != &cfg.library)
            })
    }
    fn open_for(mode: Mode) -> Result<Self> {
        let root = install::directory()?;
        let cfg = device::runtime(&root, mode)?;
        let path = root.join("style128.onnx");
        if std::fs::metadata(&path)?.len() != MODEL_BYTES as u64 {
            return Err(fail("wrong model size"));
        }
        let data = std::fs::read(path)?;
        if !install::verified(&data, MODEL_BYTES, active_model()) {
            return Err(fail("model integrity check failed"));
        }
        let loaded = LOADED
            .get_or_init(|| {
                ort::init_from(&cfg.library)
                    .map_err(|e| e.to_string())?
                    .with_name("AudioLibStyle")
                    .commit();
                Ok(cfg.library.clone())
            })
            .as_ref()
            .map_err(fail)?;
        if mode != Mode::Cpu && *loaded != cfg.library {
            return Err(fail(
                "Restart to load the selected runtime / 请重启客户端加载所选运行库",
            ));
        }
        let create = |gpu: bool| -> Result<Session> {
            let mut builder = Session::builder()
                .map_err(fail)?
                .with_intra_threads(4)
                .map_err(fail)?;
            if gpu {
                static CUDA: OnceLock<std::result::Result<(), String>> = OnceLock::new();
                CUDA.get_or_init(|| {
                    ep::cuda::preload_dylibs(cfg.cuda.as_deref(), cfg.cudnn.as_deref())
                        .map_err(|e| e.to_string())
                })
                .as_ref()
                .map_err(fail)?;
                builder = builder
                    .with_execution_providers([ep::CUDA::default()
                        .with_conv_algorithm_search(ep::cuda::ConvAlgorithmSearch::Heuristic)
                        .build()
                        .error_on_failure()])
                    .map_err(fail)?;
            }
            builder.commit_from_memory(&data).map_err(fail)
        };
        let mut fallback = None;
        if mode != Mode::Cpu {
            match create(true) {
                Ok(session) => {
                    return Ok(Self {
                        session,
                        automatic: mode == Mode::Auto,
                        backend: "CUDA",
                        fallback: None,
                    });
                }
                Err(err) if mode == Mode::Cuda => return Err(err),
                Err(err) => fallback = Some(err.to_string()),
            }
        }
        Ok(Self {
            session: create(false)?,
            automatic: false,
            backend: "CPU",
            fallback,
        })
    }
    /// Why Auto used CPU. Explicit CPU selection has no fallback.
    pub fn fallback(&self) -> Option<&str> {
        self.fallback.as_deref()
    }
    /// Actual provider, after optional fallback.
    pub fn backend(&self) -> &'static str {
        self.backend
    }
    /// Project the four hidden stages and quantize once, with no text encoder.
    pub fn encode(&mut self, encoded: &str) -> Result<Vector> {
        let values = audiolib_audio::timbre::style::unpack(encoded)?;
        self.project(values)
    }
    fn project(&mut self, values: Vec<f32>) -> Result<Vector> {
        if self.automatic {
            match self.infer(values.clone()) {
                Ok(v) => return Ok(v),
                Err(err) => {
                    *self = Self::open_for(Mode::Cpu)?;
                    self.fallback = Some(err.to_string());
                }
            }
        }
        self.infer(values)
    }
    fn infer(&mut self, values: Vec<f32>) -> Result<Vector> {
        let input =
            Tensor::from_array(([1usize, 1, 1001, 64], values.into_boxed_slice())).map_err(fail)?;
        let outputs = self.session.run(ort::inputs![input]).map_err(fail)?;
        let (_, out) = outputs[0].try_extract_tensor::<f32>().map_err(fail)?;
        let peak = out.iter().map(|v| v.abs()).fold(0f32, f32::max);
        if out.len() != WIDTH || !out.iter().all(|v| v.is_finite()) || peak <= 1e-10 {
            return Err(fail("invalid encoder output"));
        }
        let v = Vector(
            out.iter()
                .map(|v| (127. * v / peak).round() as i8)
                .collect(),
        );
        v.validate()?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an explicit local Style 128 pack and reference file"]
    fn style_pack_inference() {
        let mut e = Encoder::open().unwrap();
        let file =
            std::fs::File::open(std::env::var_os("AUDIOLIB_STYLE_TEST_FILE").unwrap()).unwrap();
        let encoded =
            audiolib_audio::timbre::style::spectrum(file, Default::default(), &false.into())
                .unwrap();
        let vector = e.encode(&encoded).unwrap();
        vector.validate().unwrap();
        println!("{} {} {:?}", e.backend(), encoded.len(), vector.0);
    }
}

use audiolib_core::timbre::{Hit, MAX_REFERENCES, Query, Range, Reference};
use audiolib_db::{SqliteProvider, timbre::local_file};
use std::sync::atomic::{AtomicBool, Ordering};

/// Reference roles shared by desktop and Agent. Positive examples also seed retrieval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Reference,
    Positive,
    Negative,
}

/// Local-only input. Paths are never serialized into the server request.
#[derive(Clone, Debug)]
pub struct FileReference {
    pub path: PathBuf,
    pub range: Range,
    pub role: Role,
}

impl FileReference {
    /// Convert the original shared-range API into independent reference items.
    pub fn ordinary(paths: &[PathBuf], range: Range) -> Vec<Self> {
        paths
            .iter()
            .map(|p| Self {
                path: p.clone(),
                range,
                role: Role::Reference,
            })
            .collect()
    }
}

/// Index location. Only the desktop/CLI worker needs an encoder.
#[derive(Clone, Copy)]
pub enum Target<'a> {
    /// An ordinary local library with its configured read roots.
    Local(&'a SqliteProvider, &'a [PathBuf]),
    /// A remote client bound to a verified snapshot identity.
    Server(&'a crate::RemoteClient),
}
/// Per-invocation work and aggregate coverage. Bytes count transmitted spectra, excluding JSON and headers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Work {
    pub coverage: Coverage,
    pub processed: u64,
    pub skipped: u64,
    pub spectrum_bytes: u64,
    pub backend: &'static str,
    /// Throughput of this client's accepted representatives.
    pub clips_per_second: f64,
    /// Current board usage when CUDA and NVIDIA telemetry are available.
    pub gpu: Option<metrics::Gpu>,
    /// Auto mode fallback reason, if any.
    pub fallback: Option<String>,
}
fn alive(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
impl Target<'_> {
    /// Coverage is available without inference libraries.
    pub fn status(self) -> Result<Coverage> {
        self.coverage(None)
    }
    fn coverage(self, scope: Option<&str>) -> Result<Coverage> {
        match self {
            Self::Local(db, _) => match db.migrate_timbre(None)? {
                Some(index) => index.style_status_in(scope),
                None if scope.is_none() => Ok(Coverage {
                    model: active_model().into(),
                    ..Default::default()
                }),
                None => Err(fail("Unknown audio job")),
            },
            Self::Server(client) => client.style_status_in(scope).map_err(Error::from),
        }
    }
    fn has_matching_index(self) -> Result<bool> {
        match self {
            Self::Local(..) => Ok(self.status()?.indexed != 0),
            Self::Server(client) => client.style_available_for_auto().map_err(Error::from),
        }
    }
    fn submit(self, job: &Submit) -> Result<usize> {
        match self {
            Self::Local(db, roots) => db
                .existing_timbre(None)?
                .style_submit(db, job, |s| local_file(s, roots)),
            Self::Server(client) => pipeline::remote(|| client.style_submit(job)),
        }
    }
    /// Resume missing rows only. A paused worker holds no tickets or SQLite locks.
    pub fn build(
        self,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        progress: impl Fn(&Work),
    ) -> Result<Work> {
        self.encode_missing(None, cancel, paused, progress)
    }

    /// Consume new DSP publications until the selected job has finished. The encoder stays
    /// warm while the slower side catches up. No automatic work is scheduled after cancel.
    pub fn follow(
        self,
        job: &str,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        progress: impl Fn(&Work),
    ) -> Result<Work> {
        self.encode_missing(Some(job), cancel, paused, progress)
    }

    fn job_state(self, job: &str) -> Result<audiolib_core::timbre::Progress> {
        use audiolib_core::timbre::Action;
        let p = match self {
            Self::Local(db, _) => db.existing_timbre(None)?.control(Action::Status)?,
            Self::Server(c) => pipeline::remote(|| c.timbre_control(Action::Status))?,
        };
        if p.job.as_deref() != Some(job) || p.cancelled {
            return Err(Error::Cancelled);
        }
        if let Some(err) = p.error {
            return Err(fail(err));
        }
        Ok(p)
    }

    fn encode_missing(
        self,
        scope: Option<&str>,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        progress: impl Fn(&Work),
    ) -> Result<Work> {
        use std::time::{Duration, Instant};
        alive(cancel)?;
        if let Some(job) = scope {
            loop {
                alive(cancel)?;
                let p = self.job_state(job)?;
                if !p.running || p.total > 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(350));
            }
        }
        let coverage = self.coverage(scope)?;
        if scope.is_none() && coverage.total == 0 && coverage.quiet == 0 {
            return Err(fail("build DSP 384 first / 请先建立 DSP 384 索引"));
        }
        let mut work = Work {
            coverage,
            processed: 0,
            skipped: 0,
            spectrum_bytes: 0,
            backend: "idle",
            clips_per_second: 0.,
            gpu: None,
            fallback: None,
        };
        if scope.is_none() && work.coverage.indexed == work.coverage.total {
            return Ok(work);
        }
        progress(&work);
        pipeline::run(self, scope, cancel, |queue| {
            let mut encoder: Option<Encoder> = None;
            let mut meter = metrics::Meter::new();
            let mut after = 0;
            let mut checked = None;
            let mut last_coverage = Instant::now();
            let mut drained = false;
            let mut waiting = false;
            let mut published = 0;
            loop {
                alive(cancel)?;
                if paused.load(Ordering::Acquire) {
                    queue.discard()?;
                    // Finish the in-flight ticket, then take a fresh denominator exactly once.
                    // The DSP job may have published many more clips since the last poll.
                    work.coverage = self.coverage(scope)?;
                    progress(&work);
                    while paused.load(Ordering::Acquire) {
                        alive(cancel)?;
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    meter.reset(&mut work);
                    checked = None;
                }
                let mut finish_pending = false;
                if let Some(job) = scope
                    && checked.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(2))
                {
                    let p = self.job_state(job)?;
                    if p.paused {
                        queue.discard()?;
                        std::thread::sleep(Duration::from_millis(750));
                        continue;
                    }
                    let refresh_total = p.updated != published
                        && (work.coverage.indexed >= work.coverage.total
                            || work.coverage.total < 10000);
                    if p.updated != published {
                        waiting = false;
                        published = p.updated;
                    }
                    let just_finished = !p.running && !drained;
                    if just_finished {
                        // The prefetched ticket is still valid for this job. Consume it before
                        // restarting at zero so we neither drop its spectra nor race its submit.
                        finish_pending = queue.has_pending();
                        drained = true;
                        after = 0;
                    }
                    checked = Some(Instant::now());
                    if refresh_total
                        || last_coverage.elapsed() >= Duration::from_secs(6)
                        || just_finished
                    {
                        waiting = false;
                        work.coverage = self.coverage(scope)?;
                        last_coverage = Instant::now();
                        progress(&work);
                    }
                }
                if waiting && !drained {
                    // A caught-up worker only needs another claim after publication or a periodic
                    // retry, e.g. for an expired lease. Do not repeatedly scan a cached suffix.
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                let mut ticket = queue.next(after)?;
                alive(cancel)?;
                if paused.load(Ordering::Acquire) {
                    continue;
                }
                let batch = &ticket.batch;
                if batch.done {
                    if finish_pending {
                        // This empty response was based on the old cursor, not the final sweep.
                        continue;
                    }
                    if scope.is_some() && !drained {
                        waiting = true;
                        continue;
                    }
                    break;
                }
                if !finish_pending {
                    after = batch.next;
                }
                work.skipped += u64::from(batch.skipped - batch.quiet);
                if !batch.spectra.is_empty() {
                    if encoder.is_none() {
                        encoder = Some(Encoder::open()?);
                        meter.reset(&mut work);
                    }
                    let encoder = encoder.as_mut().unwrap();
                    // A split file must finish before its continuation can be leased.
                    if batch.prefetch && !finish_pending && !paused.load(Ordering::Acquire) {
                        queue.request(after)?;
                    }
                    let mut job = Submit {
                        model: active_model().into(),
                        token: batch.token.clone(),
                        vectors: Vec::with_capacity(batch.spectra.len()),
                    };
                    for s in &batch.spectra {
                        alive(cancel)?;
                        work.spectrum_bytes += if matches!(self,Self::Server(c) if c.binary_style())
                        {
                            (s.len() / 4 * 3)
                                .saturating_sub(s.len() - s.trim_end_matches('=').len())
                                as u64
                        } else {
                            s.len() as u64
                        };
                        job.vectors.push(encoder.encode(s)?);
                    }
                    alive(cancel)?;
                    let n = self.submit(&job)? as u64;
                    ticket.submitted = true;
                    work.processed += n;
                    work.coverage.indexed += n;
                    work.coverage.total = work.coverage.total.max(work.coverage.indexed);
                    work.backend = encoder.backend();
                    work.fallback = encoder.fallback().map(str::to_owned);
                    meter.update(&mut work);
                }
                progress(&work);
            }
            work.coverage = self.coverage(scope)?;
            Ok(work)
        })
    }
    /// Use stored library references directly. External WAVs and new selections stay on the client for inference.
    pub fn search(
        self,
        q: &Query,
        paths: &[PathBuf],
        range: Range,
        cancel: &AtomicBool,
    ) -> Result<Vec<Hit>> {
        let request = self.prepare_search(q, &FileReference::ordinary(paths, range), cancel)?;
        match self {
            Self::Local(db, roots) => db.existing_timbre(None)?.style_search(
                db,
                &request,
                |s| local_file(s, roots),
                cancel,
            ),
            Self::Server(client) => client.style_search(&request).map_err(Error::from),
        }
    }
    fn prepare_search(
        self,
        q: &Query,
        paths: &[FileReference],
        cancel: &AtomicBool,
    ) -> Result<Search> {
        let n = paths.len() + q.refs.len();
        if !q.features.is_empty() {
            return Err(fail("DSP reference only / 请切换到 DSP 384 或重新导入 WAV"));
        }
        if !(1..=MAX_REFERENCES).contains(&n) {
            return Err(fail("expected 1–16 references"));
        }
        let mut vectors = vec![];
        let mut session = None;
        for i in 0..n {
            alive(cancel)?;
            let budget = (MAX_REFERENCES - vectors.len()) / (n - i);
            let seed = if let Some(item) = paths.get(i) {
                let file =
                    std::fs::File::open(audiolib_core::validate_audio_path(&item.path, &[])?)?;
                Seed::Spectra(audiolib_audio::timbre::style::inputs(
                    file, item.range, budget, cancel,
                )?)
            } else {
                let reference = &q.refs[i - paths.len()];
                match self {
                    Self::Local(db, roots) => db.existing_timbre(None)?.style_seed(
                        db,
                        reference,
                        |s| local_file(s, roots),
                        cancel,
                    )?,
                    Self::Server(client) => client.style_seed(reference).map_err(Error::from)?,
                }
            };
            match seed {
                Seed::Indexed(v) => vectors.extend(v.into_iter().take(budget)),
                Seed::Spectra(s) => {
                    if session.is_none() {
                        session = Some(Encoder::open()?);
                    }
                    for x in s.iter().take(budget) {
                        alive(cancel)?;
                        vectors.push(session.as_mut().unwrap().encode(x)?);
                    }
                }
            }
        }
        alive(cancel)?;
        let request = Search {
            model: active_model().into(),
            vectors,
            exclude: q.refs.clone(),
            limit: q.options.limit,
            explore: q.options.explore,
            group_files: q.options.group_files,
        };
        Ok(request)
    }
    /// Both tracks share one source identity. Inference stays on this client.
    pub fn assist(
        self,
        q: &Query,
        paths: &[PathBuf],
        range: Range,
        hints: audiolib_core::similarity::Hints,
        cancel: &AtomicBool,
    ) -> Result<audiolib_core::similarity::Response> {
        self.assist_files(q, &FileReference::ordinary(paths, range), hints, cancel)
    }

    /// Analyze external audio locally. Only reference and positive examples feed the two
    /// retrieval channels. One representative per feedback file weights the final ranking.
    pub fn assist_files(
        self,
        q: &Query,
        files: &[FileReference],
        mut hints: audiolib_core::similarity::Hints,
        cancel: &AtomicBool,
    ) -> Result<audiolib_core::similarity::Response> {
        use audiolib_core::similarity::{Channel, Request};
        hints.validate()?;
        let npos = files.iter().filter(|x| x.role == Role::Positive).count();
        let nneg = files.iter().filter(|x| x.role == Role::Negative).count();
        if hints.positive.len() + hints.positive_indices.len() + npos > 8
            || hints.negative.len() + hints.negative_features.len() + nneg > 8
            || hints
                .positive_indices
                .iter()
                .any(|&i| i >= q.features.len())
            || q.refs.iter().any(|r| hints.negative.contains(r))
        {
            return Err(fail("Conflicting or excessive audio feedback"));
        }
        let paths: Vec<_> = files
            .iter()
            .filter(|x| x.role != Role::Negative)
            .cloned()
            .collect();
        let mut query = q.clone();
        for r in &hints.positive {
            if !query.refs.contains(r) {
                query.refs.push(r.clone());
            }
        }
        if !(1..=MAX_REFERENCES).contains(&(query.refs.len() + query.features.len() + paths.len()))
        {
            return Err(fail("Expected 1–16 reference or positive sounds"));
        }
        let style = if hints.channel == Channel::Dsp384
            || (hints.channel == Channel::Auto
                && (!query.features.is_empty() || !self.has_matching_index()?))
        {
            None
        } else {
            match self.prepare_search(&query, &paths, cancel) {
                Ok(s) => Some(s),
                Err(Error::Validation(msg))
                    if hints.channel == Channel::Auto
                        && msg.contains("client model pack not configured") =>
                {
                    None
                }
                Err(e) => return Err(e),
            }
        };
        alive(cancel)?;
        let mut remaining = paths.len() + query.refs.len();
        for item in files {
            alive(cancel)?;
            let path = audiolib_core::validate_audio_path(&item.path, &[])?;
            let analysis = audiolib_audio::timbre::analyze(
                std::fs::File::open(path)?,
                item.range,
                500,
                cancel,
            )?;
            let budget = if item.role == Role::Negative {
                1
            } else {
                (MAX_REFERENCES - query.features.len()) / remaining
            };
            let examples = audiolib_audio::timbre::examples(&analysis, budget);
            let first = examples
                .first()
                .ok_or_else(|| fail("No active reference audio / 参考片段没有有效声音"))?;
            if item.role == Role::Negative {
                hints.negative_features.push(first.clone());
                continue;
            }
            if item.role == Role::Positive {
                hints.positive_indices.push(query.features.len());
            }
            query.features.extend(examples);
            remaining -= 1;
        }
        let req = Request {
            query,
            style,
            hints,
        };
        match self {
            Self::Local(db, roots) => {
                db.existing_timbre(None)?
                    .assist(db, &req, |s| local_file(s, roots), cancel)
            }
            Self::Server(c) => c.audio_assist(&req).map_err(Error::from),
        }
    }
    /// Fetch explicit previews or acoustic summaries, without downloading whole remote files.
    pub fn clips(
        self,
        req: &audiolib_core::similarity::Clips,
        cancel: &AtomicBool,
    ) -> Result<Vec<audiolib_core::similarity::Clip>> {
        alive(cancel)?;
        match self {
            Self::Local(db, roots) => {
                audiolib_db::timbre::clips(db, req, |s| local_file(s, roots), cancel)
            }
            Self::Server(c) => c.audio_clips(req).map_err(Error::from),
        }
    }
    /// Compute a result-local 3D map in the selected channel without downloading the index.
    pub fn map(self, hits: &[Hit], style: bool, cancel: &AtomicBool) -> Result<Map> {
        alive(cancel)?;
        let request = MapRequest {
            model: style.then(|| active_model().into()),
            points: hits
                .iter()
                .map(|h| {
                    Ok(Reference {
                        id: h.id,
                        stamp: h.stamp.clone(),
                        range: h.matches.first().ok_or_else(|| fail("empty hit"))?.range,
                    })
                })
                .collect::<Result<_>>()?,
        };
        match self {
            Self::Local(db, roots) => {
                db.existing_timbre(None)?
                    .timbre_map(db, &request, |s| local_file(s, roots), cancel)
            }
            Self::Server(client) => client.timbre_map(&request).map_err(Error::from),
        }
    }
}
