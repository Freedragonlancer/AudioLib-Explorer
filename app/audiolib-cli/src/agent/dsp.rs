// app/audiolib-cli/src/agent/dsp.rs
//! Agent DSP adapter. Resolve existing sources on demand and never open a writer.
mod catalog;
mod synthesis;
use super::*;
use audiolib_core::dsp::Media;
use audiolib_dsp::{TYPES, params};
use audiolib_remote::OwnedOriginal;
use std::{collections::HashMap, fs, io::Read};

const OTHER: [&str; 9] = [
    "waveshaper",
    "varispeed",
    "sample_edit",
    "spectral_edit",
    "analyze",
    "align",
    "mix",
    "render",
    "export_rpp",
];
pub(super) fn summary() -> Value {
    json!({"version":1,"catalog_revision":3,"tool_count":TYPES.len()+OTHER.len()+synthesis::IDS.len(),"clap_count":TYPES.len(),"discovery":"agent dsp list",
    "synthesis":{"tools":synthesis::IDS,"placement":["synth","project.tracks[].items[].takes[].synth"],"action":"render","guide":"references/dsp.md","quality":["preview","high","ultra"],"default_quality":"ultra","oversampling":[4,8,16,32,64]},
    "describe":"agent dsp describe --tool <id>","invocation":"Use data.call.args with data.call.stdin as JSON. Insert data.effect into effects only for insertable tools.",
    "min_sample_rate":8000,"offline_without_host":true,"oversampling":[4,8],"max_sample_rate":384000,"channels":[1,2],"readme":"doc/dsp/README.md","skill":".agents/skills/audiolib-explorer/SKILL.md","reference":"references/dsp.md","envelope_guide":"references/envelopes.md","process_skill":".agents/skills/audiolib-explorer/audio-process/SKILL.md","plugin":"AudioLibDSP.clap","plugin_platform":"windows-x86_64"})
}
fn describe(k: &str, full: bool) -> Result<Value> {
    if synthesis::IDS.contains(&k) {
        return Ok(synthesis::describe(k, full));
    }
    let live = TYPES.contains(&k);
    ensure!(
        live || OTHER.contains(&k),
        "INVALID_INPUT: unknown DSP tool"
    );
    let mut result = catalog::invocation(k, live);
    if full {
        result["presets"] = audiolib_dsp::presets(k);
        if live {
            let specs = params(k);
            result["accepts_external_key"] = json!(specs.iter().any(|p| p.name == "sidechain"));
            result["band_count"] = specs
                .iter()
                .find(|p| p.name == "bands")
                .map(|p| json!({"min":p.min,"max":p.max,"default":p.default}))
                .unwrap_or_else(|| {
                    if k == "ott" {
                        json!({"min":3,"max":3,"default":3})
                    } else {
                        Value::Null
                    }
                });
        }
        if k == "waveshaper" {
            result["usage"] = json!({"purpose":"Preview a band transfer and sine harmonics without media. Copy function or xy and curve_mix into a multiband_saturator band. Use sc_curve_mix or automation to morph.",
                "syntax":"x in [-1,1]; pi tau a b c d; decimal literals, parentheses, + - * / ^; sin cos atan tanh abs sqrt log exp clip fold softsign spow(x,p) min max cheby(n,x) mix(a,b,t)",
                "limits":"512 ASCII bytes and 128 operations per expression, nesting <=20. Each endpoint is scaled down only if peak>1. 8193 precomputed knots; constant tails. Use smooth curves.",
                "mapping":"With to: 0=expr and 1=to. With one shape: 0=tanh and 1=shape. Default curve_mix=1."});
            result["model_tool"] = json!({"type":"function","name":"propose_waveshaper","strict":true,
                "description":"Design two transfer functions for the requested band using the supplied bounded grammar. Return expressions of x, no code, numeric literals only for constants.",
                "parameters":{"type":"object","additionalProperties":false,"required":["expr","to"],"properties":{"expr":{"type":"string"},"to":{"type":"string"}}}});
        } else if k == "envelope" {
            // Model proposes only controls. The caller owns media, output
            // paths, sample rate and chain selection.
            result["model_tool"] = json!({
                "type":"function","name":"propose_audio_envelopes","strict":true,
                "description":"Propose gain, pan, pitch or effect changes against the supplied audio timeline. Use engineering units and increasing seconds from clip start. Use numeric choice indices and step for discrete settings.",
                "parameters":{"type":"object","additionalProperties":false,"required":["envelopes"],"properties":{
                "envelopes":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["target","points"],"properties":{
                "target":{"type":"string","description":"volume_db, pan, pitch or fx.<index>.<parameter> from the supplied catalog"},
                "points":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["seconds","value","shape"],"properties":{
                "seconds":{"type":"number"},"value":{"type":"number"},"shape":{"type":"string","enum":["linear","smooth","step"]}}}}}}}}}});
            result["usage"] = json!({"action":"agent dsp envelope --input -","purpose":"Compile and probe keyframes without media. Pass effects and envelopes to validate/render/export-rpp; use sample_rate and probe_frames only for this plan.",
            "targets":["volume_db","pan","pitch","fx.<index>.<parameter>"],"order":"Zero-based index into original effects. Pitch then gain/pan are appended after existing effects. Put a final limiter after these using explicit FX targets.",
            "time":"one of frame, ms or seconds; time relative to input selection, project for tracks or local Take",
            "policies":{"continuous":"linear, smooth or step","log":"geometric frequency or speed","step":"choice name, bool or index","offline_step":"up to 16 complete delay-compensated states; 5 ms fade; printed RPP with stems"},
            "audio":"agent dsp analyze with options.audio_preview=true returns a local Responses input_audio item. No uploads."});
        } else if k == "multiband_saturator" {
            result["usage"] = json!({"function":"Alternatively set band.function={expr,to?,vars?}. Use agent dsp waveshaper for the grammar and transfer preview.","xy":"For custom mode use 2..64 [x,y] pairs in [-1,1], increasing x from -1 to 1, minimum spacing 0.0001. PCHIP with flat tails and analytic ADAA. curve_mix blends tanh to custom.",
            "sidechain":"Internal or external track send. key_mode band or wide. Detector maps threshold..threshold+range dB to [0,1]. Signed sc_drive_db, sc_bias, sc_mix, sc_curve_mix, sc_trim_db are additive depths. curve_mix needs custom mode."});
        } else if k == "bass_drop_shaper" {
            result["usage"] = json!({
                "guide":"doc/dsp/Bass_Drop.md",
                "purpose":"Disperse a broadband transient into a descending bass hit. Does not generate missing sub frequencies or pitch-shift a sine.",
                "linear":"low_hz to high_hz, spread_ms end-to-end, down delays bass, up delays treble. Allow at least 100 Hz bandwidth.",
                "cascade":"stages repeats the same second-order all-pass at frequency_hz. q concentrates delay around that frequency.",
                "workflow":"Start fully wet on a separate body layer. Keep the click dry. Check mono cancellation and true peak before final limiting.",
                "tail":"For a single input set output.tail_ms (0-10000). Start at spread_ms + 150 for linear. Extend project.frames for track FX or Item length for Take FX."
            });
        } else if k == "multiband_transient_shaper" {
            result["usage"] = json!({"purpose":"Shape onsets with attack_db and decays with sustain_db per band. Stereo linked. Set solo per band to audition, then clear all solos before delivery.","sidechain":"External key requires a routed track send."});
        }
        result["parameters"] = if live {
            let params = params(k)
                .into_iter()
                .map(|p| {
                    let mut info = json!(p);
                    info["automation"] = json!(p.policy());
                    if p.name.ends_with("frequency_hz")
                        || p.name.starts_with("crossover")
                        || p.name == "high_hz"
                    {
                        info["below_nyquist"] = json!(true);
                    }
                    if p.name.ends_with("slope_db_oct") {
                        info["multiple_of"] = json!(6);
                    }
                    if p.name == "oversampling" {
                        info["allowed_values"] = json!([4, 8]);
                    }
                    if p.name.ends_with(".mode") && k == "multiband_saturator" {
                        info["custom_requires"] = json!(["xy", "function"]);
                    }
                    info
                })
                .collect::<Vec<_>>();
            json!(params)
        } else {
            match k {
                "waveshaper" => {
                    json!({"options":{"xy":"2..64 [x,y] pairs OR function","function":{"expr":"required","to":"optional","vars":"a,b,c,d [-128,128]"},"samples":[3,513],"amplitude":[0,1],"drive_db":[0,48],"bias":[-0.9,0.9],"curve_mix":[0,1]}})
                }
                "varispeed" => json!({"rate":[0.25,4],"points":"[{frame,value,shape}]"}),
                "sample_edit" => {
                    json!({"mode":["write","draw","silence","invert","gain","fade_in","fade_out","repair","copy"],"channel":[0,1,2],"frames":["start_frame","end_frame"],"operands":["values","points","from_frame","gain_db"]})
                }
                "spectral_edit" => {
                    json!({"mode":["erase","gain","repair","copy"],"fft_size":[256,131072],"channel":[0,1,2],"selection":["start_frame","end_frame","low_hz","high_hz","polygon","feather_frames","feather_hz"],"operands":["from_frame","from_hz","gain_db"]})
                }
                "align" => {
                    json!({"input":"media","reference":"media","options":{"search_frames":[0,8192]}})
                }
                "analyze" => {
                    json!({"options":["samples","spectrum","channel","rows","fft_size","start_bin","bins","audio_preview"]})
                }
                _ => {
                    json!({"input":["input","project","project_file"],"output":["destination","filename","format","stems","attenuation_db","tail_ms"]})
                }
            }
        };
        result["example"] = match k {
            "waveshaper" => {
                json!({"action":"waveshaper","options":{"function":{"expr":"tanh(a*x)","to":"mix(fold(2.2*x), cheby(3,x), 0.22)","vars":{"a":2.4}},"curve_mix":0.6,"samples":33}})
            }
            "envelope" => {
                json!({"action":"envelope","sample_rate":48000,"effects":[{"type":"multiband_saturator","preset":"body"}],"envelopes":[
                {"target":"volume_db","points":[{"ms":0,"value":-60},{"ms":20,"value":-2}]},
                {"target":"pitch","points":[{"seconds":0,"value":4,"shape":"smooth"},{"seconds":1.2,"value":-9}]},
                {"target":"fx.0.band2.drive_db","points":[{"frame":0,"value":2},{"frame":24000,"value":10}]}],"probe_frames":[0,480,24000]})
            }
            "multiband_saturator" => {
                json!({"type":k,"bands":[{"drive_db":2},{"mode":"custom","xy":[[-1,-1],[-0.3,-0.6],[0,0],[0.35,0.68],[1,0.93]],"curve_mix":0.8,"sc_drive_db":4,"mix":0.35},{"bypass":true}]})
            }
            "bass_drop_shaper" => json!({"type":k,"preset":"sub_drop"}),
            "multiband_transient_shaper" => {
                json!({"type":k,"preset":"drum_punch","band2.attack_db":3.0})
            }
            "varispeed" => json!({"type":k,"rate":0.8}),
            "sample_edit" => json!({"type":k,"mode":"repair","start_frame":100,"end_frame":108}),
            "spectral_edit" => {
                json!({"type":k,"mode":"gain","start_frame":200,"end_frame":3000,"low_hz":2000,"high_hz":2500,"gain_db":-20})
            }
            "analyze" => {
                json!({"action":k,"input":{"path":"source.wav"},"options":{"spectrum":true,"rows":4}})
            }
            "align" => {
                json!({"action":k,"input":{"path":"source.wav"},"reference":{"path":"target.wav"}})
            }
            "mix" | "render" | "export_rpp" => {
                json!({"action":if k=="export_rpp"{"export-rpp"}else{"render"},"project_file":"project.json","output":{"destination":"Renders"}})
            }
            _ => json!({"type":k}),
        };
        catalog::complete(&mut result, k);
    }
    Ok(result)
}
struct Sources<'a> {
    cfg: AppConfig,
    lib: Option<Library>,
    root: PathBuf,
    cancel: &'a AtomicBool,
    pins: HashMap<String, OwnedOriginal>,
    locals: HashMap<PathBuf, fs::Metadata>,
    stage: tempfile::TempDir,
    decoded: HashMap<(PathBuf, u64, u64), PathBuf>,
}
impl audiolib_render::Provider for Sources<'_> {
    fn resolve(&mut self, m: &Media) -> Result<PathBuf> {
        let path = if let Some(path) = &m.path {
            let p = audiolib_core::validate_audio_path(
                &self.root.join(path),
                &self.cfg.allowed_scan_roots,
            )?;
            ensure!(
                matches!(
                    audiolib_core::source_audio_format(&p),
                    Some(audiolib_core::SourceAudioFormat::Wav)
                ),
                "INVALID_INPUT: explicit input must be WAV/BWF"
            );
            p
        } else {
            let reference = m.asset_ref.as_ref().context("INVALID_INPUT: asset_ref")?;
            if self.lib.is_none() {
                self.lib = Some(Library::open(self.cfg.clone())?);
            }
            let lib = self.lib.as_ref().unwrap();
            let f = lib.record(reference)?;
            ensure!(!f.missing, "STALE_ASSET: missing source");
            if let Some(state) = &lib.state {
                if let Some(o) = self.pins.get(reference) {
                    return Ok(o.path.clone());
                }
                let (cache, item, _wait) = assets::remote(lib, &f)?;
                let version =
                    cache.original_version(&state.library_id, f.id, &item.source, self.cancel)?;
                ensure!(
                    version.length == f.file_size,
                    "STALE_ASSET: sync updated original"
                );
                let path = self
                    .stage
                    .path()
                    .join(format!("{}.wav", uuid::Uuid::new_v4()));
                let o = cache.prepare_owned_original_version(
                    &state.library_id,
                    &item,
                    None,
                    (&path, &version),
                    &mut |_| {},
                    self.cancel,
                )?;
                let p = o.path.clone();
                self.pins.insert(reference.clone(), o);
                return Ok(p);
            } else {
                assets::local(lib, &f)?
            }
        };
        if !self.locals.contains_key(&path) {
            self.locals.insert(path.clone(), fs::metadata(&path)?);
        }
        Ok(path)
    }
    fn decode(&mut self, path: &std::path::Path, input: &Media) -> Result<PathBuf> {
        let meta = audiolib_audio::probe(path)?;
        ensure!(
            (1..=2).contains(&meta.channels) && (8000..=384000).contains(&meta.sample_rate),
            "INVALID_INPUT: expected mono/stereo at 8–384 kHz"
        );
        let range = audiolib_core::AudioFrameRange {
            start_frame: input.start_frame,
            end_frame: input.end_frame.unwrap_or(meta.frames),
            sample_rate: meta.sample_rate,
        };
        let key = (path.to_owned(), range.start_frame, range.end_frame);
        if let Some(wav) = self.decoded.get(&key) {
            return Ok(wav.clone());
        }
        let wav = self
            .stage
            .path()
            .join(format!("{}.wav", uuid::Uuid::new_v4()));
        audiolib_audio::export_audio_slice(path, &wav, range, self.cancel, &mut |_, _| {})?;
        self.decoded.insert(key, wav.clone());
        Ok(wav)
    }
    fn verify(&self) -> Result<()> {
        for (p, m) in &self.locals {
            let after = fs::metadata(p)?;
            ensure!(
                after.len() == m.len()
                    && after.modified()? == m.modified()?
                    && after.created().ok() == m.created().ok(),
                "SOURCE_CHANGED: local input changed"
            );
        }
        Ok(())
    }
}
fn one(mut v: Value, cfg: &AppConfig, cancel: &AtomicBool) -> Result<Value> {
    let o = v.as_object_mut().context("INVALID_INPUT: job")?;
    let source = o.remove("source");
    let mut root = std::env::current_dir()?;
    if let Some(file) = o.remove("project_file") {
        ensure!(
            !o.contains_key("project"),
            "INVALID_INPUT: specify one project"
        );
        let path =
            PathBuf::from(file.as_str().context("INVALID_INPUT: project_file")?).canonicalize()?;
        ensure!(
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json")),
            "INVALID_INPUT: project JSON required"
        );
        let mut bytes = vec![];
        fs::File::open(&path)?
            .take(16_777_217)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= 16_777_216,
            "INVALID_INPUT: project exceeds 16 MiB"
        );
        root = path.parent().unwrap().into();
        o.insert(
            "project".into(),
            serde_json::from_slice(&bytes).context("INVALID_INPUT: malformed project")?,
        );
    }
    let mut s = Sources {
        cfg: cfg.clone(),
        lib: None,
        root,
        cancel,
        pins: HashMap::new(),
        locals: HashMap::new(),
        stage: tempfile::tempdir()?,
        decoded: HashMap::new(),
    };
    let mut result = audiolib_render::execute(v, &mut s, &|| {
        ensure!(!cancel.load(Ordering::Acquire), "CANCELLED");
        Ok(())
    })?;
    synthesis::add_search(&mut result, source);
    Ok(result)
}
pub(super) fn run(v: &Value, db: &Option<PathBuf>, cancel: &AtomicBool) -> Result<Value> {
    match string(v, "action")? {
        "list" => {
            ensure!(
                v.as_object()
                    .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "source" | "action"))),
                "INVALID_INPUT: list accepts no tool or processing fields"
            );
            let mut data = summary();
            data["tools"] = Value::Array(
                TYPES
                    .iter()
                    .chain(&OTHER)
                    .chain(&synthesis::IDS)
                    .map(|k| describe(k, false))
                    .collect::<Result<_>>()?,
            );
            return Ok(data);
        }
        "describe" => {
            ensure!(
                v.as_object().is_some_and(|o| o
                    .keys()
                    .all(|k| matches!(k.as_str(), "source" | "action" | "tool" | "options"))),
                "INVALID_INPUT: describe accepts only tool and options"
            );
            if let Some(options) = v.get("options") {
                ensure!(
                    options.as_object().is_some_and(|o| o
                        .keys()
                        .all(|k| matches!(k.as_str(), "band" | "sample_rate"))),
                    "INVALID_INPUT: describe options are band and sample_rate"
                );
            }
            let mut data = describe(string(v, "tool")?, true)?;
            if let Some(rate) = v["options"].get("sample_rate") {
                let fs = rate
                    .as_u64()
                    .filter(|fs| (8000..=384000).contains(fs))
                    .context("INVALID_INPUT: sample_rate must be 8000..384000")?;
                let list = data["parameters"]
                    .as_array_mut()
                    .context("INVALID_INPUT: only inserts have a parameter catalog")?;
                for p in list {
                    if p["below_nyquist"] == true {
                        p["exclusive_max_hz"] = json!(fs as f64 / 2.);
                    }
                }
                data["sample_rate"] = json!(fs);
            }
            if let Some(b) = v["options"].get("band") {
                let n = b.as_u64().context("INVALID_INPUT: positive band number")?;
                let prefix = format!("band{n}.");
                let list = data["parameters"]
                    .as_array_mut()
                    .context("INVALID_INPUT: no parameter bands")?;
                let name = |p: &Value| p["name"].as_str().is_some_and(|k| k.starts_with(&prefix));
                ensure!(list.iter().any(name), "INVALID_INPUT: unknown band");
                list.retain(|p| name(p) || !p["name"].as_str().is_some_and(|k| k.contains('.')));
                data["band"] = json!(n);
            }
            return Ok(data);
        }
        _ => {}
    }
    ensure!(
        v.get("tool").is_none(),
        "INVALID_INPUT: --tool only applies to describe"
    );
    if v["action"] == "waveshaper" {
        ensure!(
            v.as_object()
                .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "options" | "action"))),
            "INVALID_INPUT: waveshaper accepts options only"
        );
        return audiolib_dsp::preview_wave(&v["options"]).context("INVALID_INPUT: waveshaper");
    }
    if v["action"] == "envelope" {
        return audiolib_render::envelope_plan(v.clone()).context("INVALID_INPUT: envelope");
    }
    let cfg = source::select(v, db)?;
    let Some(batch) = v["jobs"].as_array() else {
        return one(v.clone(), &cfg, cancel);
    };
    ensure!(
        v["action"] == "render"
            && (1..=100).contains(&batch.len())
            && batch.iter().all(|job| job.is_object()
                && job.get("source").is_none()
                && job.get("action").is_none())
            && v.as_object()
                .unwrap()
                .keys()
                .all(|k| matches!(k.as_str(), "action" | "source" | "jobs")),
        "INVALID_INPUT: render requires 1..100 standalone jobs"
    );
    let mut rows = vec![];
    let mut failed = 0;
    for job in batch {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let mut j = job.clone();
        j["action"] = json!("render");
        // The follow-up similarity query needs the same explicit library
        // as the batch. Individual jobs cannot override the batch source.
        if let Some(source) = v.get("source") {
            j["source"] = source.clone();
        }
        match one(j, &cfg, cancel) {
            Ok(item) => rows.push(json!({"success":true,"result":item})),
            Err(e) => {
                failed += 1;
                rows.push(json!({"success":false,"error":format!("{e:#}"),"error_code":code(&e)}));
            }
        }
    }
    let data = json!({"succeeded":rows.len()-failed,"failed":failed,"items":rows});
    if failed == 0 && !cancel.load(Ordering::Acquire) {
        return Ok(data);
    }
    let mut r = audiolib_core::failure("Inspect individual DSP results");
    r["data"] = data;
    r["error_code"] = json!(if cancel.load(Ordering::Acquire) {
        "CANCELLED"
    } else if failed < rows.len() {
        "PARTIAL_FAILURE"
    } else {
        "DSP_FAILED"
    });
    Ok(r)
}
