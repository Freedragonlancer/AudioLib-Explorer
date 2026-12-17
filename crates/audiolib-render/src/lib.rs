// crates/audiolib-render/src/lib.rs
//! Non-destructive Agent renderer. Source authorization lives in the CLI adapter.
mod analysis;
mod envelope;
pub use envelope::plan as envelope_plan;
mod io;
mod project;
mod rpp;
mod synthesis;
use anyhow::{Context, Result, bail, ensure};
use audiolib_audio::measure;
use audiolib_core::dsp::*;
use audiolib_dsp::{Frame, Point, Processor, Settings};
use io::{Source, Writer};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
use synthesis::Session;
const MAX: usize = 16_777_216;
type Check<'a> = dyn Fn() -> Result<()> + 'a;

/// Never resolve a server path as a client file. Keep downloaded handles pinned.
pub trait Provider {
    fn resolve(&mut self, input: &Media) -> Result<PathBuf>;
    /// Decode one bounded non-PCM selection to a private temporary WAV.
    fn decode(&mut self, path: &Path, input: &Media) -> Result<PathBuf>;
    fn verify(&self) -> Result<()>;
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Output {
    destination: PathBuf,
    filename: Option<String>,
    format: Option<String>,
    stems: bool,
    attenuation_db: f64,
    tail_ms: f64,
}
impl Output {
    fn tail(&self, rate: u32) -> usize {
        (self.tail_ms * rate as f64 / 1000.).round() as usize
    }
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Quality {
    oversampling: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    input: Option<Media>,
    reference: Option<Media>,
    project: Option<Project>,
    #[serde(default)]
    effects: Vec<Value>,
    #[serde(default)]
    envelopes: Vec<envelope::Lane>,
    #[serde(default)]
    output: Output,
    #[serde(default)]
    quality: Quality,
    #[serde(default)]
    options: Value,
}
fn gain(db: f64) -> f64 {
    10f64.powf(db / 20.)
}
fn offline(v: &Value) -> bool {
    matches!(
        v["type"].as_str(),
        Some("sample_edit" | "spectral_edit" | "varispeed")
    )
}
fn chain(
    a: &mut [Frame],
    key: Option<&[Frame]>,
    effects: &[Value],
    rate: u32,
    os: usize,
    check: &Check,
) -> Result<Option<[f64; 2]>> {
    let mut reduction = None;
    for v in effects {
        check()?;
        let s = Settings::parse(v, rate, os)?;
        ensure!(
            !s.needs_key() || key.is_some(),
            "external sidechain has no source"
        );
        if !s.has_switches() {
            let mut processor = Processor::new(s, rate)?;
            processor.apply(a, key, check)?;
            reduction = processor.reduction_db();
            continue;
        }
        // Render each structural variant from frame zero, with independent
        // history and compensated delay. Only two extra audio buffers coexist.
        let original = a.to_vec();
        let mut next = original.clone();
        let fade = rate as usize / 200;
        for (frame, variant) in s.passes(rate)? {
            if frame >= a.len() as u64 {
                break;
            }
            let start = frame as usize;
            let mut processor = Processor::new(variant, rate)?;
            if start == 0 {
                processor.apply(a, key, check)?;
            } else {
                next.copy_from_slice(&original);
                processor.apply(&mut next, key, check)?;
                for (j, (x, y)) in a[start..].iter_mut().zip(&next[start..]).enumerate() {
                    if j % 8192 == 0 {
                        check()?;
                    }
                    if j >= fade {
                        *x = *y;
                        continue;
                    }
                    let weight = 0.5 - 0.5 * (std::f64::consts::PI * j as f64 / fade as f64).cos();
                    for c in 0..2 {
                        x[c] += weight * (y[c] - x[c]);
                    }
                }
            }
            reduction = processor.reduction_db();
        }
    }
    Ok(reduction)
}
fn apply(
    a: &mut Vec<Frame>,
    v: &Value,
    fs: u32,
    channels: u16,
    os: usize,
    check: &Check,
) -> Result<()> {
    match v["type"].as_str() {
        Some("varispeed") => {
            let (rate, points) = speed(v)?;
            *a = audiolib_dsp::convert(a, (fs, fs), rate, &points, os, MAX, check)?;
        }
        Some("sample_edit" | "spectral_edit") => {
            ensure!(
                channels == 2 || v["channel"] != 1,
                "mono source has no right channel"
            );
            audiolib_dsp::edit::apply(a, fs, os, v, check)?;
            if channels == 1 {
                // The second lane mirrors mono. Folding a single edited lane would halve its delta.
                for x in a {
                    x[1] = x[0];
                }
            }
        }
        _ => bail!("expected an offline edit"),
    }
    Ok(())
}
fn speed(v: &Value) -> Result<(f64, Vec<Point>)> {
    ensure!(
        v.as_object().is_some_and(|obj| obj
            .keys()
            .all(|k| matches!(k.as_str(), "type" | "rate" | "points"))),
        "unknown varispeed field"
    );
    let r = v
        .get("rate")
        .map_or(Ok(1.), |x| x.as_f64().context("invalid rate"))?;
    let p: Vec<Point> = serde_json::from_value(v.get("points").cloned().unwrap_or(json!([])))?;
    ensure!(
        (0.25..=4.).contains(&r)
            && p.windows(2).all(|a| a[0].frame < a[1].frame)
            && p.iter().all(|a| (0.25..=4.).contains(&a.value)),
        "bad varispeed curve"
    );
    Ok((r, p))
}
fn compile(fx: &[Value], fs: u32, os: usize, take: bool) -> Result<bool> {
    let mut switches = false;
    ensure!(fx.len() <= 64, "too many effects");
    let mut live = false;
    let mut budget = 0usize;
    for v in fx {
        if offline(v) {
            ensure!(
                take && !live,
                "sample/spectral edits and varispeed must precede live Take FX"
            );
            if v["type"] == "varispeed" {
                speed(v)?;
            } else {
                ensure!(v["mode"].is_string(), "missing edit mode");
            }
        } else {
            live = true;
            let s = Settings::parse(v, fs, os)?;
            switches |= s.has_switches();
            // Streaming chains retain all processors. Bound simultaneous FFT plans,
            // overlap buffers, stereo detector splits and pitch history.
            if take && !fx.iter().any(offline) {
                let working = fs as usize * os;
                let fft = (working / 6).next_power_of_two().clamp(4096, 262144);
                budget += if s.kind == "bass_drop_shaper" && s.get("mode") == 0. {
                    // IR planning, partition history, coefficients and FFT scratch.
                    working * 144
                } else if s.kind == "pitch_shift" {
                    working * 80
                } else if s.kind == "maximizer" {
                    working * 4
                } else if (s.kind.starts_with("multiband_") || s.kind == "ott")
                    && s.get("phase") == 0.
                {
                    fft * (216 + 48 * s.count())
                } else if matches!(s.kind.as_str(), "eq" | "filter") && s.get("phase") == 1. {
                    fft * 160
                } else {
                    working * 2
                };
                ensure!(budget <= 1 << 30, "effect chain exceeds memory budget");
            }
            ensure!(
                !take || !s.needs_key(),
                "Take FX cannot use an external sidechain"
            );
        }
    }
    Ok(switches)
}
/// Bounded streaming path for arbitrary-length WAV/RF64 effects chains.
fn stream(
    src: &mut Source,
    path: &Path,
    fmt: &str,
    req: &Request,
    os: usize,
    check: &Check,
) -> Result<(Value, Option<[f64; 2]>)> {
    let mut fx = Vec::new();
    for v in &req.effects {
        let s = Settings::parse(v, src.rate, os)?;
        fx.push(Processor::new(s, src.rate)?);
    }
    let delay = fx.iter().map(|p| p.latency).sum::<usize>();
    let frames = src
        .frames
        .checked_add(req.output.tail(src.rate))
        .context("tail overflow")?;
    let mut w = Writer::new(path, src.rate, src.channels, frames, fmt)?;
    let mut b = vec![[0.; 2]; 8192];
    let factor = gain(req.output.attenuation_db);
    let total = frames.checked_add(delay).context("frame overflow")?;
    for i in (0..total).step_by(b.len()) {
        check()?;
        let count = (total - i).min(b.len());
        let real = src.frames.saturating_sub(i).min(count);
        b.fill([0.; 2]);
        if real != 0 {
            src.input.read_at(src.offset + i as u64, &mut b[..real])?;
        }
        for (j, &sample) in b[..count].iter().enumerate() {
            let mut x = sample;
            let mut frame = i + j;
            for p in &mut fx {
                // Each stage starts its automation clock at upstream frame zero
                // and receives silence for its flush, as in the project renderer.
                if frame < frames + p.latency {
                    x = p.tick(if frame < frames { x } else { [0.; 2] }, [0.; 2]);
                }
                if frame < p.latency {
                    break;
                }
                frame -= p.latency;
            }
            if i + j >= delay {
                w.push(x.map(|v| v * factor))?;
            }
        }
    }
    src.input.verify()?;
    Ok((w.finish(path)?, fx.last().and_then(Processor::reduction_db)))
}
fn single(
    src: &mut Source,
    path: &Path,
    req: &Request,
    os: usize,
    buffered: bool,
    check: &Check,
) -> Result<Value> {
    let last = req
        .effects
        .last()
        .filter(|v| !offline(v))
        .map(|v| Settings::parse(v, src.rate, os))
        .transpose()?;
    io::final_output(
        path,
        req.output.format.as_deref().unwrap_or("float32"),
        last.as_ref(),
        check,
        |file, fmt| {
            if !buffered {
                return stream(src, file, fmt, req, os, check);
            }
            let mut a = src.read(check)?;
            let count = req.effects.iter().take_while(|e| offline(e)).count();
            for e in &req.effects[..count] {
                apply(&mut a, e, src.rate, src.channels, os, check)?;
            }
            let frames = a.len() + req.output.tail(src.rate);
            ensure!(frames <= MAX, "tail exceeds edit limit");
            a.resize(frames, [0.; 2]);
            let levels = chain(&mut a, None, &req.effects[count..], src.rate, os, check)?;
            let g = gain(req.output.attenuation_db);
            for x in &mut a {
                *x = x.map(|s| s * g);
            }
            Ok((
                io::write(file, &a, src.rate, src.channels, fmt, check)?,
                levels,
            ))
        },
    )
}
/// Dispatch one request in a fresh staging directory. Only complete results publish.
pub fn execute(mut v: Value, provider: &mut dyn Provider, check: &Check) -> Result<Value> {
    let started = Instant::now();
    let mut session = Session::new(provider);
    session.prepare(&mut v, check).map_err(|e| {
        if e.chain().any(|c| {
            [
                "CANCELLED",
                "SOURCE_CHANGED",
                "STALE_ASSET",
                "LIBRARY_UNAVAILABLE",
                "SNAPSHOT_REQUIRED",
            ]
            .iter()
            .any(|k| c.to_string().starts_with(k))
        }) {
            e
        } else {
            e.context("INVALID_INPUT: synth")
        }
    })?;
    let mut reply = execute_prepared(v, &mut session, check, started)?;
    if !session.reports.is_empty() {
        reply["synthesis"] = Value::Array(session.reports);
    }
    Ok(reply)
}
fn execute_prepared(
    mut v: Value,
    provider: &mut Session<'_>,
    check: &Check,
    started: Instant,
) -> Result<Value> {
    if let Some(p) = v.get_mut("project") {
        envelope::project(p, provider).context("INVALID_INPUT: project envelopes")?;
    }
    let explicit_gain = v["output"].get("attenuation_db").is_some();
    let mut req: Request = serde_json::from_value(v).context("INVALID_INPUT: DSP request")?;
    let os = req
        .quality
        .oversampling
        .or_else(|| req.project.as_ref()?.oversampling)
        .unwrap_or(4);
    if !explicit_gain && let Some(p) = &req.project {
        req.output.attenuation_db = p.attenuation_db;
    }
    if req.output.format.is_none()
        && req
            .effects
            .first()
            .is_some_and(|e| e["type"] == "sample_edit")
        && req.effects.iter().all(|e| e["type"] == "sample_edit")
    {
        req.output.format = Some("float64".into());
    }
    let o = &req.output;
    ensure!(
        matches!(os, 4 | 8) && (-120.0..=0.).contains(&o.attenuation_db),
        "INVALID_INPUT: oversampling 4/8 and attenuation -120..0"
    );
    ensure!(
        (0.0..=10000.).contains(&o.tail_ms)
            && (o.tail_ms == 0.
                || (req.input.is_some() && !matches!(req.action.as_str(), "analyze" | "align"))),
        "INVALID_INPUT: output.tail_ms must be 0..10000 for a single input, use project.frames for a project"
    );
    io::ftype(o.format.as_deref().unwrap_or("float32")).context("INVALID_INPUT: output format")?;
    if let Some(name) = &o.filename {
        io::safe(name).context("INVALID_INPUT: output name")?;
        ensure!(
            req.project.is_some()
                || o.stems
                || req.action == "export-rpp"
                || name.to_ascii_lowercase().ends_with(".wav"),
            "INVALID_INPUT: expected WAV filename"
        );
    }
    ensure!(
        req.input.is_some() != req.project.is_some(),
        "INVALID_INPUT: specify input, synth or project"
    );
    ensure!(
        req.reference.is_none() || req.action == "align",
        "INVALID_INPUT: reference only applies to align"
    );
    ensure!(
        req.options.is_null() || matches!(req.action.as_str(), "align" | "analyze"),
        "INVALID_INPUT: options only apply to analyze and align"
    );
    let mut src = req
        .input
        .as_ref()
        .map(|m| Source::open(m, provider))
        .transpose()?;
    let validate = req.action == "validate";
    let rpp = req.action == "export-rpp";
    let mut buffered = req.effects.iter().any(offline);
    ensure!(
        req.envelopes.is_empty() || req.input.is_some(),
        "INVALID_INPUT: put envelopes inside project, track or take"
    );
    if let Some(s) = &mut src {
        if matches!(req.action.as_str(), "analyze" | "align") {
            ensure!(
                req.effects.is_empty() && req.envelopes.is_empty(),
                "INVALID_INPUT: analyze and align use the original media"
            );
            let result = analysis::run(s, &req, provider, check)?;
            provider.verify()?;
            return Ok(result);
        }
        envelope::compile_lanes(&mut req.effects, &req.envelopes, s.rate)
            .context("INVALID_INPUT: envelopes")?;
        let switches = compile(&req.effects, s.rate, os, true).context("INVALID_INPUT: effects")?;
        buffered |= switches;
        if validate && !o.stems {
            if buffered {
                let mut a = s.read(check)?;
                for e in req.effects.iter().take_while(|e| offline(e)) {
                    apply(&mut a, e, s.rate, s.channels, os, check)
                        .context("INVALID_INPUT: source edit")?;
                }
                ensure!(
                    a.len() + o.tail(s.rate) <= MAX,
                    "INVALID_INPUT: tail exceeds edit limit"
                );
            }
            provider.verify()?;
            s.input.verify()?;
            return Ok(
                json!({"valid":true,"source_frames":s.frames,"tail_frames":o.tail(s.rate),"rate":s.rate,"channels":s.channels,"working_rate":s.rate as usize*os,"streaming":!buffered && provider.generated.is_empty(),"offline_switches":switches,"estimated_input_bytes":s.frames as u64*16}),
            );
        }
    }
    ensure!(
        matches!(req.action.as_str(), "validate" | "render" | "export-rpp"),
        "INVALID_INPUT: unsupported action"
    );
    let mut project = if let Some(p) = req.project.take() {
        ensure!(
            req.effects.is_empty(),
            "INVALID_INPUT: put effects inside the project"
        );
        Some(p)
    } else if rpp || o.stems {
        let s = src.as_ref().unwrap();
        Some(Project {
            version: 1,
            sample_rate: s.rate,
            channels: s.channels,
            frames: None,
            oversampling: Some(os),
            attenuation_db: o.attenuation_db,
            tracks: vec![Track {
                id: "track1".into(),
                items: vec![Item {
                    takes: vec![Take {
                        input: req.input.clone().unwrap(),
                        effects: req.effects.clone(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            master: vec![],
            markers: vec![],
        })
    } else {
        None
    };
    if let Some(p) = &mut project {
        project::assign_guids(p).context("INVALID_INPUT: GUID")?;
        project::anchors(p, provider, check)?;
        if o.tail_ms > 0. {
            // Only an auto-created, single-input project can request this.
            // Extend its non-looping item past the source, including rate edits.
            let info = project::validate(p, provider, os, check)?;
            let len = info["frames"].as_u64().context("missing item length")? as usize;
            p.tracks[0].items[0].length = Some(len + o.tail(p.sample_rate));
        }
    }
    if validate {
        return project::validate(&project.unwrap(), provider, os, check)
            .context("INVALID_INPUT: project");
    }
    ensure!(
        !o.destination.as_os_str().is_empty(),
        "INVALID_INPUT: output.destination required"
    );
    let name = o.filename.as_deref().unwrap_or(if project.is_some() {
        "SoundProject"
    } else {
        "Processed.wav"
    });
    fs::create_dir_all(&o.destination)?;
    let dir = o.destination.canonicalize()?;
    let work = tempfile::Builder::new()
        .prefix(".audiolib-dsp-")
        .tempdir_in(&dir)?;
    let stage = work.path().join(name);
    let mut result = if let Some(p) = project {
        fs::create_dir(&stage)?;
        let mut result = project::render(p, provider, &stage, os, o, rpp, check)?;
        result["elapsed_ms"] = json!(started.elapsed().as_millis());
        fs::write(
            stage.join("Reports/render-manifest.json"),
            serde_json::to_vec_pretty(&result)?,
        )?;
        result
    } else {
        let s = src.as_mut().unwrap();
        let mut result = single(s, &stage, &req, os, buffered, check)?;
        result["effects"] = json!(req.effects);
        result["working_rate"] = json!(s.rate as usize * os);
        result
    };
    check()?;
    provider.verify()?;
    if let Some(s) = src {
        s.input.verify()?;
    }
    let mut path = dir.join(name);
    for i in 0..=10000 {
        if i > 0 {
            path = if stage.is_file() {
                dir.join(format!("{}_{i:03}.wav", &name[..name.len() - 4]))
            } else {
                dir.join(format!("{name}_{i:03}"))
            };
        }
        if path.try_exists()? {
            continue;
        }
        if stage.is_file() {
            let mut temp = tempfile::TempPath::try_from_path(&stage)?;
            if let Err(e) = temp.persist_noclobber(&path) {
                if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                    temp = e.path;
                    temp.keep().map_err(|x| x.error)?;
                    continue;
                }
                return Err(e.error.into());
            }
        } else {
            #[cfg(windows)]
            fs::rename(&stage, &path)?;
            #[cfg(not(windows))]
            {
                // Reserve the directory first. A concurrent request cannot take its name.
                fs::create_dir(&path)?;
                for item in fs::read_dir(&stage)? {
                    let item = item?;
                    fs::rename(item.path(), path.join(item.file_name()))?;
                }
            }
        }
        result["path"] = json!(path);
        result["oversampling"] = json!(os);
        result["elapsed_ms"] = json!(started.elapsed().as_millis());
        return Ok(result);
    }
    bail!("no available name")
}
