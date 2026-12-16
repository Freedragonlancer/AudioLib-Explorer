// crates/audiolib-remote/src/style.rs
//! Local inference only. Neither HTTP nor a database can supply model paths or executable code.
use audiolib_core::{Error, Result, style::*};
use ort::{ep, session::Session, value::Tensor};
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
}
impl Encoder {
    /// Load only the locally configured runtime. GPU can be required, disabled or selected automatically.
    pub fn open() -> Result<Self> {
        Self::open_for(&std::env::var("AUDIOLIB_STYLE_DEVICE").unwrap_or_else(|_| "auto".into()))
    }
    fn open_for(device: &str) -> Result<Self> {
        let root = match std::env::var_os("AUDIOLIB_STYLE_DIR") {
            Some(path) => PathBuf::from(path),
            None => audiolib_core::config::AppConfig::default_root()?.join("style128"),
        };
        let config = std::fs::read(root.join("runtime.json"))
            .map_err(|_| fail("client model pack not configured / 请配置本机模型包"))?;
        let cfg: Runtime = serde_json::from_slice(&config).map_err(fail)?;
        if !root.is_absolute()
            || !cfg.library.is_absolute()
            || !cfg.library.is_file()
            || [&cfg.cuda, &cfg.cudnn]
                .into_iter()
                .flatten()
                .any(|v| !v.is_absolute())
        {
            return Err(fail("use absolute local runtime paths"));
        }
        let path = root.join("style128.onnx");
        if std::fs::metadata(&path)?.len() != 58_365_325 {
            return Err(fail("wrong model size"));
        }
        let data = std::fs::read(path)?;
        let digest = ring::digest::digest(&ring::digest::SHA256, &data);
        if digest
            .as_ref()
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>()
            != MODEL
        {
            return Err(fail("model integrity check failed"));
        }
        if !matches!(device, "auto" | "cuda" | "cpu") {
            return Err(fail("choose auto, cuda or cpu"));
        }
        static RUNTIME: OnceLock<std::result::Result<(), String>> = OnceLock::new();
        RUNTIME
            .get_or_init(|| {
                ort::init_from(&cfg.library)
                    .map_err(|e| e.to_string())?
                    .with_name("AudioLibStyle")
                    .commit();
                Ok(())
            })
            .as_ref()
            .map_err(fail)?;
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
        if device != "cpu" {
            match create(true) {
                Ok(session) => {
                    return Ok(Self {
                        session,
                        automatic: device == "auto",
                        backend: "CUDA",
                    });
                }
                Err(err) if device == "cuda" => return Err(err),
                Err(_) => {}
            }
        }
        Ok(Self {
            session: create(false)?,
            automatic: false,
            backend: "CPU",
        })
    }
    /// Actual provider, after optional fallback.
    pub fn backend(&self) -> &'static str {
        self.backend
    }
    /// Project the four hidden stages and quantize once, with no text encoder.
    pub fn encode(&mut self, encoded: &str) -> Result<Vector> {
        let values = audiolib_audio::timbre::style::unpack(encoded)?;
        if self.automatic {
            match self.infer(values.clone()) {
                Ok(v) => return Ok(v),
                Err(_) => *self = Self::open_for("cpu")?,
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

/// Index location. Only the desktop/CLI worker needs an encoder.
#[derive(Clone, Copy)]
pub enum Target<'a> {
    /// An ordinary local library with its configured read roots.
    Local(&'a SqliteProvider, &'a [PathBuf]),
    /// A remote client bound to a verified snapshot identity.
    Server(&'a crate::RemoteClient),
}
/// Per-invocation work and aggregate coverage. Bytes count base64 spectra, excluding JSON and headers.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Work {
    pub coverage: Coverage,
    pub processed: u64,
    pub skipped: u64,
    pub spectrum_bytes: u64,
    pub backend: &'static str,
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
        match self {
            Self::Local(db, _) => db.timbre(None)?.style_status(),
            Self::Server(client) => client.style_status().map_err(fail),
        }
    }
    fn submit(self, job: &Submit) -> Result<usize> {
        match self {
            Self::Local(db, roots) => db
                .timbre(None)?
                .style_submit(db, job, |s| local_file(s, roots)),
            Self::Server(client) => client.style_submit(job).map_err(fail),
        }
    }
    /// Resume missing rows only. A paused worker holds no tickets or SQLite locks.
    pub fn build(
        self,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        progress: impl Fn(&Work),
    ) -> Result<Work> {
        alive(cancel)?;
        let coverage = self.status()?;
        if coverage.total == 0 {
            return Err(fail("build DSP 384 first / 请先建立 DSP 384 索引"));
        }
        let mut work = Work {
            coverage,
            processed: 0,
            skipped: 0,
            spectrum_bytes: 0,
            backend: "idle",
        };
        if work.coverage.indexed == work.coverage.total {
            return Ok(work);
        }
        progress(&work);
        let mut encoder = Encoder::open()?;
        let mut after = 0;
        loop {
            alive(cancel)?;
            while paused.load(Ordering::Acquire) {
                alive(cancel)?;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let batch = match self {
                Self::Local(db, roots) => {
                    db.timbre(None)?
                        .style_claim(db, after, |s| local_file(s, roots), cancel)?
                }
                Self::Server(client) => client.style_claim(after).map_err(fail)?,
            };
            if batch.done {
                break;
            }
            after = batch.next;
            work.skipped += u64::from(batch.skipped);
            if !batch.spectra.is_empty() {
                let mut job = Submit {
                    model: MODEL.into(),
                    token: batch.token,
                    vectors: vec![],
                };
                let result = (|| {
                    for s in batch.spectra {
                        alive(cancel)?;
                        work.spectrum_bytes += s.len() as u64;
                        job.vectors.push(encoder.encode(&s)?);
                    }
                    alive(cancel)?;
                    self.submit(&job)
                })();
                let n = result.inspect_err(|_| {
                    job.vectors.clear();
                    let _ = self.submit(&job);
                })? as u64;
                work.processed += n;
                work.coverage.indexed += n;
                work.backend = encoder.backend();
            }
            progress(&work);
        }
        work.coverage = self.status()?;
        Ok(work)
    }
    /// Use stored library references directly. External WAVs and new selections stay on the client for inference.
    pub fn search(
        self,
        q: &Query,
        paths: &[PathBuf],
        range: Range,
        cancel: &AtomicBool,
    ) -> Result<Vec<Hit>> {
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
            let seed = if let Some(path) = paths.get(i) {
                let file = std::fs::File::open(audiolib_core::validate_audio_path(path, &[])?)?;
                Seed::Spectra(audiolib_audio::timbre::style::inputs(
                    file, range, budget, cancel,
                )?)
            } else {
                let reference = &q.refs[i - paths.len()];
                match self {
                    Self::Local(db, roots) => db.timbre(None)?.style_seed(
                        db,
                        reference,
                        |s| local_file(s, roots),
                        cancel,
                    )?,
                    Self::Server(client) => client.style_seed(reference).map_err(fail)?,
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
            model: MODEL.into(),
            vectors,
            exclude: q.refs.clone(),
            limit: q.options.limit,
            explore: q.options.explore,
            group_files: q.options.group_files,
        };
        match self {
            Self::Local(db, roots) => {
                db.timbre(None)?
                    .style_search(db, &request, |s| local_file(s, roots), cancel)
            }
            Self::Server(client) => client.style_search(&request).map_err(fail),
        }
    }
    /// Compute a result-local 3D map in the selected channel without downloading the index.
    pub fn map(self, hits: &[Hit], style: bool, cancel: &AtomicBool) -> Result<Map> {
        alive(cancel)?;
        let request = MapRequest {
            model: style.then(|| MODEL.into()),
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
                db.timbre(None)?
                    .timbre_map(db, &request, |s| local_file(s, roots), cancel)
            }
            Self::Server(client) => client.timbre_map(&request).map_err(fail),
        }
    }
}
