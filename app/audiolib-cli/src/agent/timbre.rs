// app/audiolib-cli/src/agent/timbre.rs
//! Audio-only searches and persistent derived index jobs.
use super::*;
use audiolib_core::timbre::{Action, Options, Query, Range, Reference, Source};
use audiolib_db::timbre::{local_file, resolve, stamp};

/// The DAW keeps control of the temporary WAV. Only bounded descriptors cross the local pipe.
pub(super) fn send(input: &Value, cancel: &AtomicBool) -> Result<Value> {
    ensure!(
        input
            .as_object()
            .unwrap()
            .keys()
            .all(|k| matches!(k.as_str(), "action" | "paths")),
        "INVALID_INPUT: send uses the open desktop and one WAV"
    );
    let paths = input["paths"]
        .as_array()
        .context("INVALID_INPUT: expected one WAV")?;
    ensure!(paths.len() == 1, "INVALID_INPUT: send needs one WAV");
    let context = desktop(json!({"command":"agent","action":"context"}))?;
    let key = context["source_key"]
        .as_str()
        .context("DESKTOP_UNAVAILABLE: no source")?;
    let mut query = Query::new(Options::default());
    audiolib_audio::timbre::add_references(
        &mut query,
        &[PathBuf::from(paths[0].as_str().context("Invalid path")?)],
        Range::default(),
        cancel,
    )?;
    query.validate()?;
    desktop(json!({"command":"agent","action":"timbre","source_key":key,"request":query}))
}

pub(super) fn run(lib: &Library, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    use audiolib_remote::style::Target;
    let client = lib.state.as_ref().map(|_| lib.client()).transpose()?;
    let target = match &client {
        Some(c) => Target::Server(c),
        None => Target::Local(&lib.db, &lib.cfg.allowed_scan_roots),
    };
    let open = |s: &Source| local_file(s, &lib.cfg.allowed_scan_roots);
    if input["action"] != "search" {
        ensure!(
            input
                .as_object()
                .unwrap()
                .keys()
                .all(|k| matches!(k.as_str(), "source" | "action")),
            "INVALID_INPUT: unexpected indexing arguments"
        );
        match input["action"].as_str() {
            Some("style-status") => return Ok(json!(target.status()?)),
            Some("style-build") => {
                return Ok(json!(target.build(cancel, &false.into(), |_| {})?));
            }
            _ => {}
        }
        let action: Action = serde_json::from_value(input["action"].clone())?;
        let status = if let Some(c) = &client {
            c.timbre_control(action)?
        } else {
            let index = lib.db.timbre(None)?;
            if action == Action::Build {
                index.build(&lib.db, open, cancel)?
            } else {
                index.control(action)?
            }
        };
        return Ok(json!(status));
    }
    let mut fields = json!({});
    for key in [
        "limit",
        "mode",
        "bias",
        "weights",
        "transpose",
        "dtw",
        "explore",
        "strict_pitch",
        "strict_duration",
        "group_files",
    ] {
        if let Some(v) = input.get(key) {
            fields[key] = v.clone()
        }
    }
    let mut query = Query::new(serde_json::from_value::<Options>(fields)?);
    let range = Range {
        start: input["start_frame"].as_u64().unwrap_or(0),
        end: input["end_frame"].as_u64().unwrap_or(0),
    };
    ensure!(
        input.get("start_frame").is_some() == input.get("end_frame").is_some()
            && (range.end == 0 || range.end > range.start),
        "INVALID_INPUT: expected a complete source range"
    );
    for r in input["refs"].as_array().into_iter().flatten() {
        let record = lib.record(r.as_str().context("Expected reference")?)?;
        query.refs.push(Reference {
            id: record.id,
            stamp: stamp(&Source::from(&record)),
            range,
        });
    }
    let paths: Vec<PathBuf> = input["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(PathBuf::from))
        .collect();
    let style = input["style"] == true;
    let hits = if style {
        ensure!(
            [
                "mode",
                "bias",
                "weights",
                "strict_duration",
                "strict_pitch",
                "transpose",
                "dtw"
            ]
            .iter()
            .all(|k| input.get(k).is_none()),
            "INVALID_INPUT: DSP-only tuning in Style 128"
        );
        target.search(&query, &paths, range, cancel)?
    } else {
        audiolib_audio::timbre::add_references(&mut query, &paths, range, cancel)?;
        query.validate()?;
        if let Some(c) = &client {
            c.timbre_search(&query)?
        } else {
            lib.db.timbre(None)?.search(&lib.db, &query, open, cancel)?
        }
    };
    let map = if input["map"] == true && !hits.is_empty() {
        Some(target.map(&hits, style, cancel)?)
    } else {
        None
    };
    let mut results = vec![];
    for hit in hits {
        let file = resolve(&lib.db, &hit)?;
        results.push(json!({"asset_ref":audiolib_ipc::asset_ref(&lib.key,&file),
            "filename":file.filename,"id":file.id,"sample_rate":hit.rate,"events":hit.events,
            "representatives":hit.representatives,"matches":hit.matches}));
    }
    let mut reply = json!({"source_key":lib.key,"returned_count":results.len(),"results":results});
    if style {
        reply["channel"] = json!("style128");
    }
    if input["map"] == true {
        reply["map"] = map.map_or_else(|| json!({"nodes":[]}), |m| json!(m));
    }
    Ok(reply)
}
