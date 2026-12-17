// app/audiolib-cli/src/agent/timbre.rs
//! Acoustic searches, optional Metadata boosts and explicit derived index jobs.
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
        let joint = input["action"] == "joint-build";
        let build = joint || input["action"] == "build";
        ensure!(
            input
                .as_object()
                .unwrap()
                .keys()
                .all(|k| matches!(k.as_str(), "source" | "action")
                    || (build && matches!(k.as_str(), "folder_id" | "folder_path" | "album_id"))),
            "INVALID_INPUT: unexpected indexing arguments"
        );
        match input["action"].as_str() {
            Some("style-status") => return Ok(json!(target.status()?)),
            Some("style-build") => {
                return Ok(json!(target.build(cancel, &false.into(), |_| {})?));
            }
            _ => {}
        }
        let selection = similarity::scope(lib, input)?;
        let action = if build {
            Action::Build
        } else {
            serde_json::from_value(input["action"].clone())?
        };
        if joint && client.is_none() {
            let (dsp, style) = lib.db.timbre(None)?.build_joint(
                &lib.db,
                lib.cfg.allowed_scan_roots.clone(),
                selection,
                open,
                cancel,
                |job| target.follow(job, cancel, &false.into(), |_| {}),
            )?;
            return Ok(json!({"dsp":dsp,"style":style,"source_key":lib.key}));
        }
        let status = if let Some(c) = &client {
            if build {
                c.timbre_build_selected(selection, None)?
            } else {
                c.timbre_control(action)?
            }
        } else if build {
            lib.db.timbre(None)?.build_scoped(
                &lib.db,
                lib.cfg.allowed_scan_roots.clone(),
                selection,
                open,
                cancel,
            )?
        } else if let Some(index) = lib.db.migrate_timbre(None)? {
            index.control(action)?
        } else {
            ensure!(action == Action::Status, "INVALID_INPUT: no active index");
            Default::default()
        };
        if let Some(c) = client.as_ref().filter(|_| joint) {
            let job = status
                .job
                .as_deref()
                .context("Upgrade server to use joint indexing")?;
            let style = target.follow(job, cancel, &false.into(), |_| {})?;
            let dsp = c.timbre_control(Action::Status)?;
            return Ok(json!({"dsp":dsp,"style":style,"source_key":lib.key}));
        }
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
    if let Some(id) = input["asset_ref"].as_str() {
        query.refs.push(similarity::reference(lib, id, range)?);
    }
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
    let enhanced = [
        "channel",
        "asset_ref",
        "keyword",
        "folder_id",
        "album_id",
        "folder_path",
        "prefer",
        "positive",
        "negative",
        "positive_refs",
        "negative_refs",
    ]
    .iter()
    .any(|k| input.get(k).is_some());
    let style = input["style"] == true || input["channel"] == "style128";
    if style {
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
    }
    if enhanced {
        use audiolib_core::similarity::Channel;
        let hints = similarity::hints(lib, input)?;
        ensure!(
            !query.refs.is_empty() || !paths.is_empty(),
            "INVALID_INPUT: original reference required"
        );
        ensure!(
            query.refs.len() + paths.len() + hints.positive.len() <= 16
                && !query.refs.iter().any(|r| hints.negative.contains(r)),
            "INVALID_INPUT: conflicting or excessive references"
        );
        let channel = hints.channel;
        let response = target.assist(&query, &paths, range, hints, cancel)?;
        let mut rows = vec![];
        let mut hits = vec![];
        for row in response.results {
            let h = row.hit;
            let f = resolve(&lib.db, &h)?;
            let m = &h.matches[0];
            let ev = row.evidence;
            rows.push(json!({"asset_ref":audiolib_ipc::asset_ref(&lib.key,&f),"filename":f.filename,
                "id":f.id,"sample_rate":h.rate,"events":h.events,"representatives":h.representatives,
                "matches":h.matches,"start_frame":m.range.start,"end_frame":m.range.end,"ordinal":m.ordinal,
                "representative":m.representative,"tone":m.tone,"rank_score":ev.rank_score,"summary":ev.summary,
                "evidence":{"dsp384":ev.dsp_rank.map(|rank|json!({"rank":rank,"score":ev.dsp_score,"semitones":m.semitones})),
                "style128":ev.style_rank.map(|rank|json!({"rank":rank,"score":ev.style_score,"semitones":0})),
                "keyword_fraction":ev.keyword_fraction,"in_scope":ev.in_scope,"positive":ev.positive,"negative":ev.negative}}));
            hits.push(h);
        }
        let mut channels = vec![];
        if channel != Channel::Style128 {
            channels.push("dsp384");
        }
        if response.style_count > 0 || matches!(channel, Channel::Style128 | Channel::Both) {
            channels.push("style128");
        }
        let mut data = json!({"source_key":lib.key,"channel":channel,"channels":channels,"fusion":"rrf_k10",
            "dsp_count":response.dsp_count,"style_count":response.style_count,"returned_count":rows.len(),"results":rows});
        if input["map"] == true {
            data["map"] = if hits.is_empty() {
                json!({"nodes":[]})
            } else {
                json!(target.map(&hits, style, cancel)?)
            };
        }
        let mut reply = audiolib_core::success(data);
        reply["warnings"] = json!(response.warnings);
        return Ok(reply);
    }
    let hits = if style {
        target.search(&query, &paths, range, cancel)?
    } else {
        audiolib_audio::timbre::add_references(&mut query, &paths, range, cancel)?;
        query.validate()?;
        if let Some(c) = &client {
            c.timbre_search(&query)?
        } else {
            lib.db
                .existing_timbre(None)?
                .search(&lib.db, &query, open, cancel)?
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
