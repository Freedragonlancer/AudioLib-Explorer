// app/audiolib-cli/src/agent/similarity.rs
//! Tool discovery and strict conversion of opaque asset references. Native CLI and JSON share the implementation.
use super::*;
use audiolib_core::{
    similarity::{Channel, Clips, Hints, Scope, Summary},
    timbre::{Range, Reference, Source},
};
use audiolib_db::timbre::stamp;
use audiolib_remote::style::{FileReference, Role, Target};

pub(super) fn scope_schema(f: &mut Value) {
    f["folder_id"] = json!({"type":"integer","minimum":1,"description":"Exact library folder including descendants"});
    f["folder_path"] = json!({"type":"string","minLength":1,"maxLength":4096,"description":"Existing path as stored by this library. Remote paths are resolved in the bound snapshot."});
    f["album_id"] = json!({"type":"integer","minimum":1,"description":"Exact album identity. Mutually exclusive with folder selection."});
}
fn intervals(n: usize) -> Value {
    json!({"type":"array","minItems":1,"maxItems":n,"items":{"type":"object","additionalProperties":false,"required":["asset_ref"],"properties":{
        "asset_ref":{"type":"string","minLength":1},"start_frame":{"type":"integer","minimum":0},"end_frame":{"type":"integer","minimum":1}
    }}})
}
pub(super) fn search_schema(f: &mut Value) {
    scope_schema(f);
    f["asset_ref"] = json!({"type":"string","minLength":1});
    f["references"] = json!({"type":"array","minItems":1,"maxItems":16,
        "description":"Editable set of independent half-open source frame ranges. Each item needs exactly one asset_ref or authorized client path. Positive examples seed recall and boost matches. Negative examples downrank matches. Do not mix with legacy reference fields.",
        "items":{"type":"object","additionalProperties":false,"oneOf":[{"required":["asset_ref"]},{"required":["path"]}],
        "properties":{"asset_ref":{"type":"string","minLength":1},"path":{"type":"string","minLength":1},
        "role":{"type":"string","enum":["reference","positive","negative"],"default":"reference"},
        "start_frame":{"type":"integer","minimum":0},"end_frame":{"type":"integer","minimum":1}}}});
    for key in ["positive_paths", "negative_paths"] {
        f[key] = json!({"type":"array","minItems":1,"maxItems":8,"items":{"type":"string","minLength":1}});
    }
    f["channel"] = json!({"type":"string","enum":["auto","dsp384","style128","both"]});
    f["keyword"] = json!({"type":"string","maxLength":500,"description":"Optional case-insensitive Metadata boosts, separated by whitespace"});
    f["prefer"] = json!({"type":"boolean","description":"Prefer scoped results and include other libraries in the same source. Default false restricts to the scope."});
    for key in ["positive", "negative"] {
        f[key] = intervals(8)
    }
    for key in ["positive_refs", "negative_refs"] {
        f[key] = json!({"type":"array","minItems":1,"maxItems":8,"items":{"type":"string","minLength":1}})
    }
}
pub(super) fn clip_schema(f: &mut Value, op: &str) {
    f["items"] = intervals(12);
    f["refs"] =
        json!({"type":"array","minItems":1,"maxItems":12,"items":{"type":"string","minLength":1}});
    f["asset_ref"] = json!({"type":"string","minLength":1});
    f["start_frame"] = json!({"type":"integer","minimum":0});
    f["end_frame"] = json!({"type":"integer","minimum":1});
    if op == "audio_preview_batch" {
        f["preview_ms"] = json!({"type":"integer","minimum":100,"maximum":5000,"default":2000});
    }
    f["paths"] = f["refs"].clone();
}
pub(super) fn tools() -> Result<Value> {
    let mut tools = vec![];
    for (name, description) in [
        (
            "audio_find_similar",
            "Rank up to 16 references with per-item roles and ranges, or use asset_ref, refs or local paths. Optional keyword, scope, Style and 3D map. Result reference objects can be reused directly.",
        ),
        (
            "audio_refine",
            "Edit and resubmit references with role positive or negative. Keep at least one reference or positive example. Also accepts positive/negative, *_refs or *_paths.",
        ),
        (
            "audio_analyze",
            "Describe the longest active event within each interval. Frame coordinates are half open.",
        ),
        (
            "audio_compare",
            "Compare 2 to 12 acoustic summaries with the first as the reference.",
        ),
        (
            "audio_preview_batch",
            "Return up to 12 authorized short WAV previews as base64. No external provider is called.",
        ),
        (
            "audio_index_status",
            "Inspect DSP files and Style coverage. Does not build an index.",
        ),
        (
            "audio_index_control",
            "Explicit opt-in only. Indexing may take hours. Scope builds to a folder or album. Remote pause/resume/cancel control the active DSP job. release-memory only unloads remote vectors.",
        ),
        (
            "audio_index_inventory",
            "Read indexed folders and albums, valid file counts and vector cache bytes. Offset and limit apply to each list independently.",
        ),
        (
            "audio_style_status",
            "Check local Style 128 configuration. Optional verify loads the encoder. Never downloads.",
        ),
        (
            "audio_style_install",
            "Only with explicit user approval. Install Style 128 locally. An explicit auto or cuda device can download 1.68 GB of GPU libraries after checking for reuse. Automatic model source: GitHub Releases, then the bound library mirror. Existing packs are preserved.",
        ),
    ] {
        let schema = api::describe(name)?;
        tools.push(
            json!({"name":name,"description":description,"inputSchema":schema["input_schema"],
            "annotations":{"readOnlyHint":!matches!(name,"audio_index_control"|"audio_style_install")}}),
        );
    }
    Ok(json!({"tools":tools,"version":1,"review":{"enabled":false,"provider":null}}))
}
pub(super) fn scope(lib: &Library, input: &Value) -> Result<Scope> {
    let mut s = Scope {
        album_id: input["album_id"].as_i64(),
        folder_id: input["folder_id"].as_i64(),
    };
    if let Some(p) = input["folder_path"].as_str() {
        ensure!(!s.selected(), "INVALID_INPUT: choose only one scope");
        s.folder_id = Some(
            lib.db
                .find_folder_by_path(std::path::Path::new(p))?
                .context("INVALID_INPUT: folder not found")?
                .id,
        );
    }
    s.validate().context("INVALID_INPUT: invalid scope")?;
    Ok(s)
}
fn range(input: &Value) -> Result<Range> {
    match (input["start_frame"].as_u64(), input["end_frame"].as_u64()) {
        (None, None) => Ok(Range::default()),
        (Some(start), Some(end)) if start < end => Ok(Range { start, end }),
        _ => bail!("INVALID_INPUT: supply a complete non-empty interval"),
    }
}
pub(super) fn reference(lib: &Library, id: &str, range: Range) -> Result<Reference> {
    let f = lib.record(id)?;
    Ok(Reference {
        id: f.id,
        stamp: stamp(&Source::from(&f)),
        range,
    })
}
fn selections(
    lib: &Library,
    input: &Value,
    key: &str,
    short: &str,
    r: Range,
) -> Result<Vec<Reference>> {
    let mut out = vec![];
    for v in input[key].as_array().into_iter().flatten() {
        out.push(reference(lib, string(v, "asset_ref")?, range(v)?)?);
    }
    for v in input[short].as_array().into_iter().flatten() {
        out.push(reference(
            lib,
            v.as_str().context("INVALID_INPUT: expected reference")?,
            r,
        )?);
    }
    Ok(out)
}
pub(super) fn hints(lib: &Library, input: &Value) -> Result<Hints> {
    ensure!(
        input.get("style").is_none() || input.get("channel").is_none(),
        "INVALID_INPUT: use one channel selector"
    );
    let channel = if let Some(v) = input.get("channel") {
        serde_json::from_value(v.clone())?
    } else if input["style"] == true {
        Channel::Style128
    } else {
        Channel::Dsp384
    };
    let h = Hints {
        channel,
        scope: scope(lib, input)?,
        prefer: input["prefer"] == true,
        keyword: input["keyword"].as_str().unwrap_or_default().into(),
        positive: selections(lib, input, "positive", "positive_refs", Range::default())?,
        negative: selections(lib, input, "negative", "negative_refs", Range::default())?,
        ..Default::default()
    };
    h.validate()
        .context("INVALID_INPUT: invalid feedback or preference")?;
    Ok(h)
}
/// Normalize the editable set before opening any audio or starting inference.
pub(super) fn inputs(
    lib: &Library,
    input: &Value,
    query: &mut audiolib_core::timbre::Query,
    paths: &[PathBuf],
    shared: Range,
    hints: &mut Hints,
) -> Result<Vec<FileReference>> {
    let mut files = FileReference::ordinary(paths, shared);
    if let Some(entries) = input["references"].as_array() {
        ensure!(
            [
                "asset_ref",
                "paths",
                "refs",
                "positive",
                "negative",
                "positive_refs",
                "negative_refs",
                "positive_paths",
                "negative_paths",
                "start_frame",
                "end_frame"
            ]
            .iter()
            .all(|k| input.get(k).is_none()),
            "INVALID_INPUT: references replaces all legacy seed and feedback fields"
        );
        for entry in entries {
            let role = match entry.get("role") {
                Some(r) => serde_json::from_value(r.clone())?,
                None => Role::Reference,
            };
            let range = range(entry)?;
            match (entry["asset_ref"].as_str(), entry["path"].as_str()) {
                (Some(asset), None) => {
                    let r = reference(lib, asset, range)?;
                    ensure!(
                        !query.refs.contains(&r)
                            && !hints.positive.contains(&r)
                            && !hints.negative.contains(&r),
                        "INVALID_INPUT: duplicate reference interval"
                    );
                    match role {
                        Role::Reference => query.refs.push(r),
                        Role::Positive => hints.positive.push(r),
                        Role::Negative => hints.negative.push(r),
                    }
                }
                (None, Some(path)) => files.push(FileReference {
                    path: path.into(),
                    range,
                    role,
                }),
                _ => bail!(
                    "INVALID_INPUT: specify exactly one asset_ref or client path per reference"
                ),
            }
        }
    } else {
        for (key, role) in [
            ("positive_paths", Role::Positive),
            ("negative_paths", Role::Negative),
        ] {
            for p in input[key].as_array().into_iter().flatten() {
                files.push(FileReference {
                    path: p
                        .as_str()
                        .context("INVALID_INPUT: expected audio path")?
                        .into(),
                    range: Range::default(),
                    role,
                });
            }
        }
    }
    hints
        .validate()
        .context("INVALID_INPUT: invalid feedback")?;
    for (i, file) in files.iter().enumerate() {
        ensure!(
            !files[..i].iter().any(|other| other.path == file.path
                && other.range == file.range
                && (input.get("references").is_some() || other.role != file.role)),
            "INVALID_INPUT: conflicting or duplicate external reference interval"
        );
    }
    let positive = files.iter().filter(|f| f.role == Role::Positive).count() + hints.positive.len();
    let negative = files.iter().filter(|f| f.role == Role::Negative).count() + hints.negative.len();
    let active = query.refs.len()
        + files.iter().filter(|f| f.role != Role::Negative).count()
        + hints
            .positive
            .iter()
            .filter(|r| !query.refs.contains(r))
            .count();
    ensure!(
        (1..=16).contains(&active)
            && positive <= 8
            && negative <= 8
            && !query.refs.iter().any(|r| hints.negative.contains(r)),
        "INVALID_INPUT: need 1–16 active references, up to 8 per feedback role, with no conflicts"
    );
    Ok(files)
}

pub(super) fn model_status(verify: bool) -> Result<Value> {
    use audiolib_remote::style::{Encoder, install};
    let configured = install::configured();
    let encoder = if verify && configured {
        Some(Encoder::verify()?)
    } else {
        None
    };
    Ok(
        json!({"configured":configured,"verified":encoder.is_some(),"backend":encoder.as_ref().map(Encoder::backend),"fallback":encoder.as_ref().and_then(Encoder::fallback),"device":audiolib_remote::style::device::Mode::current()?,"gpu_runtime":audiolib_remote::style::device::reusable(),"model":audiolib_core::style::active_model(),"dimensions":128,"location":"client"}),
    )
}

fn inventory(lib: &Library, input: &Value) -> Result<Value> {
    let remote = lib.state.is_some();
    let inv = if remote {
        lib.client()?.timbre_inventory()?
    } else {
        lib.db.timbre_inventory(None, &lib.cfg.allowed_scan_roots)?
    };
    let offset = input["offset"].as_u64().unwrap_or(0) as usize;
    let limit = input["limit"].as_u64().unwrap_or(100) as usize;
    let rows = |items: &[(i64, u64)], folders: bool| {
        items
            .iter()
            .skip(offset)
            .take(limit)
            .map(|&(id, count)| {
                let location = if folders {
                    lib.db.get_folder(id).ok().map(|x| (x.name, Some(x.path)))
                } else {
                    lib.db.get_album(id).ok().map(|x| (x.name, x.folder_path))
                };
                let (name, path) = location.unzip();
                json!({"id":id,"files":count,"name":name,"path":path})
            })
            .collect::<Vec<_>>()
    };
    Ok(
        json!({"source_key":lib.key,"remote":remote,"coverage":inv.coverage,"storage":inv.storage,"offset":offset,"limit":limit,
      "folder_count":inv.folders.len(),"album_count":inv.albums.len(),"folders":rows(&inv.folders,true),"albums":rows(&inv.albums,false)}),
    )
}

fn delta(a: &Summary, b: &Summary) -> Value {
    let distance = |x: &[u8], y: &[u8]| {
        x.iter()
            .zip(y)
            .map(|(a, b)| a.abs_diff(*b) as f32)
            .sum::<f32>()
            / (255. * x.len() as f32)
    };
    json!({"duration_ms":b.duration_ms as i64-a.duration_ms as i64,
        "peak_semitones":a.peak_hz.zip(b.peak_hz).map(|(x,y)|12.*(y as f32/x as f32).log2()),
        "tonal":a.tonal.zip(b.tonal).map(|(x,y)|y-x),"noise":a.noise.zip(b.noise).map(|(x,y)|y-x),
        "brightness_distance":distance(&a.brightness,&b.brightness),"envelope_distance":distance(&a.envelope,&b.envelope),
        "roughness_distance":distance(&a.roughness,&b.roughness),"transient_distance":distance(&a.transients,&b.transients)})
}
pub(super) fn run(lib: &Library, op: &str, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    if op == "audio_index_inventory" {
        return inventory(lib, input);
    }
    if op == "audio_index_control" && input["action"] == "release-memory" {
        ensure!(
            lib.state.is_some() && !scope(lib, input)?.selected(),
            "INVALID_INPUT: release-memory requires a remote source without a scope"
        );
        return Ok(json!({"source_key":lib.key,"storage":lib.client()?.release_timbre_memory()?}));
    }
    if matches!(
        op,
        "audio_find_similar" | "audio_refine" | "audio_index_control" | "audio_index_status"
    ) {
        let mut v = input.clone();
        if op == "audio_index_status" {
            v["action"] = json!("status");
            let dsp = timbre::run(lib, &v, cancel)?;
            v["action"] = json!("style-status");
            let style = timbre::run(lib, &v, cancel)?;
            return Ok(json!({"dsp":dsp,"style":style,"source_key":lib.key}));
        }
        if op != "audio_index_control" {
            if op == "audio_refine" {
                ensure!(
                    [
                        "positive",
                        "positive_refs",
                        "positive_paths",
                        "negative",
                        "negative_refs",
                        "negative_paths"
                    ]
                    .iter()
                    .any(|k| input.get(k).is_some())
                        || input["references"].as_array().is_some_and(|items| items
                            .iter()
                            .any(|x| matches!(x["role"].as_str(), Some("positive" | "negative")))),
                    "INVALID_INPUT: feedback required"
                )
            }
            v["action"] = json!("search");
            if v.get("style").is_none() && v.get("channel").is_none() {
                v["channel"] = json!("auto");
            }
            if v.get("limit").is_none() {
                v["limit"] = json!(3);
            }
        }
        return timbre::run(lib, &v, cancel);
    }
    let client = lib.state.as_ref().map(|_| lib.client()).transpose()?;
    let target = match &client {
        Some(c) => Target::Server(c),
        None => Target::Local(&lib.db, &lib.cfg.allowed_scan_roots),
    };
    let r = range(input)?;
    ensure!(
        r == Range::default() || input.get("items").is_none(),
        "INVALID_INPUT: set intervals on each item"
    );
    let mut refs = selections(lib, input, "items", "refs", r)?;
    if let Some(s) = input["asset_ref"].as_str() {
        refs.insert(0, reference(lib, s, r)?);
    }
    let paths = input["paths"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let n = refs.len() + paths.len();
    ensure!(
        (1..=12).contains(&n) && (op != "audio_compare" || n >= 2),
        "INVALID_INPUT: expected 1–12 clips or at least two to compare"
    );
    let mut items = vec![];
    let mut summaries = vec![];
    if !refs.is_empty() {
        let preview_ms = (op == "audio_preview_batch")
            .then(|| input["preview_ms"].as_u64().unwrap_or(2000) as u32);
        for clip in target.clips(&Clips { refs, preview_ms }, cancel)? {
            let a = clip.reference;
            let file = lib.db.get_audio(a.id)?;
            ensure!(
                a.stamp == stamp(&Source::from(&file))
                    && clip.sample_rate == file.sample_rate
                    && !file.missing
                    && a.range.end <= (file.duration * file.sample_rate as f64).ceil() as u64 + 1,
                "STALE_ASSET"
            );
            let mut item = json!({"asset_ref":audiolib_ipc::asset_ref(&lib.key,&file),"sample_rate":clip.sample_rate,"start_frame":a.range.start,"end_frame":a.range.end});
            if let Some(wav) = clip.wav_base64 {
                item["wav_base64"] = json!(wav);
                item["preview_rate"] = json!(16000);
            }
            if let Some(s) = clip.summary {
                summaries.push(s)
            }
            items.push(item);
        }
    }
    for (i, p) in paths.iter().enumerate() {
        let file = std::fs::File::open(audiolib_core::validate_audio_path(
            std::path::Path::new(p.as_str().unwrap()),
            &[],
        )?)?;
        if op == "audio_preview_batch" {
            let ms = input["preview_ms"].as_u64().unwrap_or(2000) as u32;
            let (range, rate, wav) = audiolib_audio::timbre::preview::render(file, r, ms, cancel)?;
            items.push(json!({"path_index":i,"sample_rate":rate,"start_frame":range.start,"end_frame":range.end,"preview_rate":16000,"wav_base64":wav}));
            continue;
        }
        let a = audiolib_audio::timbre::analyze(file, r, 500, cancel)?;
        let event = a
            .events
            .iter()
            .max_by_key(|e| e.feature.duration_ms)
            .context("INVALID_INPUT: no active audio")?;
        summaries.push(Summary::from_feature(&event.feature)?);
        items.push(json!({"path_index":i,"sample_rate":a.rate,"start_frame":event.range.start,"end_frame":event.range.end}));
    }
    for (i, s) in summaries.iter().enumerate() {
        items[i]["summary"] = json!(s);
        if op == "audio_compare" && i > 0 {
            items[i]["versus_first"] = delta(&summaries[0], s);
        }
    }
    Ok(json!({"source_key":lib.key,"items":items,"returned_count":items.len()}))
}
