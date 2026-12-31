// app/audiolib-cli/src/agent/api.rs
//! One vocabulary for JSON input, command-line flags and capability discovery.
use super::*;
use std::io::Read;
mod contract;

pub(super) const OPS: &[&str] = &[
    "dsp",
    "capabilities",
    "timbre",
    "audio_tools",
    "audio_analyze",
    "audio_compare",
    "audio_find_similar",
    "audio_refine",
    "audio_preview_batch",
    "audio_index_status",
    "audio_index_control",
    "audio_index_inventory",
    "audio_style_status",
    "audio_style_install",
    "describe",
    "libraries",
    "stats",
    "index",
    "rate",
    "search",
    "ai-search",
    "suggest",
    "albums",
    "folders",
    "info",
    "probe",
    "waveform",
    "reapeaks",
    "build-peaks",
    "resolve",
    "export",
    "desktop",
    "playback",
    "edit",
    "theme",
    "scan",
    "history",
    "sync",
    "skill",
];

fn object(fields: Value) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":fields})
}
fn page(fields: &mut Value) {
    fields["limit"] = json!({"type":"integer","minimum":1,"maximum":500});
    fields["offset"] = json!({"type":"integer","minimum":0});
}

pub(super) fn describe(op: &str) -> Result<Value> {
    let mut description = contract_for(op)?;
    if op == "search" {
        // Only return the optional guide on discovery. It never enters search
        // input, local recommendations, or configured provider requests.
        description["keyword_prompt"] = json!(
            include_str!(
                "../../../../.agents/skills/audiolib-explorer/references/keyword-prompt.md"
            )
            .trim()
        );
    }
    Ok(description)
}

fn contract_for(op: &str) -> Result<Value> {
    ensure!(
        OPS.contains(&op),
        "Unknown operation. Use agent capabilities"
    );
    let s = json!({"type":"string","minLength":1});
    let b = json!({"type":"boolean"});
    let n = json!({"type":"number"});
    let i = json!({"type":"integer"});
    let refs = json!({"type":"array","items":s,"minItems":1,"maxItems":100});
    let typ = json!({"type":"string","enum":["wav","all"]});
    let mut f = json!({});
    if !matches!(
        op,
        "capabilities"
            | "describe"
            | "libraries"
            | "skill"
            | "suggest"
            | "reapeaks"
            | "audio_tools"
            | "audio_style_status"
    ) {
        f["source"] = s.clone();
    }
    let mut required = Vec::new();
    let mut example = json!({});
    let mut out = json!({"type":"object"});
    let keyword = json!({"type":"string","minLength":1,"maxLength":500});
    let score = json!({"type":["number","null"],"minimum":0,"maximum":10,"multipleOf":0.1,
        "description":"Optional hint for this folder or album. For selection, treat 0.0 and null as unrated by default. Ratings do not change search order."});
    match op {
        "timbre" | "audio_find_similar" | "audio_refine" => {
            if op == "timbre" {
                f["action"] = json!({"type":"string","enum":["status","build","pause","resume","cancel","search","send","style-status","style-build","joint-build"]});
                required.push("action");
            }
            super::similarity::search_schema(&mut f);
            f["paths"] = json!({"type":"array","items":s,"minItems":1,"maxItems":16});
            f["refs"] = json!({"type":"array","items":s,"minItems":1,"maxItems":16});
            f["start_frame"] = json!({"type":"integer","minimum":0});
            f["end_frame"] = json!({"type":"integer","minimum":1});
            f["limit"] = json!({"type":"integer","minimum":1,"maximum":100});
            f["mode"] = json!({"type":"string","enum":["overall","timbre","envelope","movement","pitch","custom"]});
            f["bias"] = json!({"type":"string","enum":["auto","tonal","noise"]});
            let weight = json!({"type":"integer","minimum":0,"maximum":100});
            f["weights"] = json!({"type":"object","additionalProperties":false,"description":"Requires mode custom. Omitted weights default to 35, 30, 15, 15, 5 in overall, timbre, movement, envelope, pitch order.","properties":{"overall":weight,"timbre":weight,"movement":weight,"envelope":weight,"pitch":weight}});
            for key in [
                "style",
                "map",
                "strict_pitch",
                "strict_duration",
                "group_files",
                "transpose",
                "dtw",
                "explore",
            ] {
                f[key] = b.clone();
            }
            example = if op == "timbre" {
                json!({"action":"search","paths":["example.wav"],"limit":10})
            } else if op == "audio_refine" {
                json!({"asset_ref":"<reference>","positive_refs":["<example>"],"limit":3})
            } else {
                json!({"asset_ref":"<reference>","channel":"auto","limit":3})
            };
            out["properties"] = json!({"results":{"type":"array","items":{"type":"object"}},"returned_count":{"type":"integer"},"source_key":{"type":"string"}});
        }
        "audio_index_control" => {
            super::similarity::scope_schema(&mut f);
            f["action"] = json!({"type":"string","enum":["build","joint-build","style-build","pause","resume","cancel","release-memory"]});
            required.push("action");
            example = json!({"action":"build","album_id":1});
        }
        "audio_index_inventory" => {
            f["offset"] = json!({"type":"integer","minimum":0});
            f["limit"] = json!({"type":"integer","minimum":1,"maximum":500,"default":100});
            example = json!({"limit":20});
        }
        "audio_style_status" => {
            f["verify"] = json!({"type":"boolean","description":"Open the configured local encoder and report its backend."});
        }
        "audio_style_install" => {
            f["confirm"] = json!({"type":"boolean","enum":[true],"description":"Explicit user consent to download and install on this client."});
            f["model_file"] = json!({"type":"string","minLength":1,"description":"Optional absolute local path to the canonical style128.onnx."});
            f["device"] = json!({"type":"string","enum":["auto","cuda","cpu"],"description":"Apply a device preference. Auto and CUDA may install 1.68 GB of verified Windows GPU components if absent."});
            required.push("confirm");
            example = json!({"confirm":true});
        }
        "audio_analyze" | "audio_compare" | "audio_preview_batch" => {
            super::similarity::clip_schema(&mut f, op);
            example = if op == "audio_compare" {
                json!({"refs":["<A0>","<A1>"]})
            } else {
                json!({"asset_ref":"<reference>"})
            };
            out["properties"] = json!({"items":{"type":"array","items":{"type":"object"}},"source_key":{"type":"string"}});
        }
        "audio_tools" => {
            out["properties"] = json!({"tools":{"type":"array"}});
        }
        "index" | "search" | "ai-search" | "suggest" => {
            if op != "suggest" {
                page(&mut f);
                f["scope"] = json!({"type":"string","enum":["main","filename","all","path"],
                    "default":audiolib_core::SearchScope::CLIENT_DEFAULT});
                f["folder"] = i.clone();
                f["album_id"] = json!({"type":"integer","minimum":1});
                f["direct_only"] = b.clone();
                f["type"] = typ.clone();
                if op != "index" {
                    f["sort"] = json!({"type":"string","enum":["relevance","filename","duration","sample_rate","channels","tags","modified"]});
                    f["descending"] = b.clone();
                }
                f["filters"] = object(
                    json!({"type":typ,"duration_min":n,"duration_max":n,"sample_rate":i,"bit_depth":i,"channels":i,
                "album":s,"album_id":i,"include_tags":refs,"exclude_tags":refs,"tag_contains":s,"color":s,"favorites_only":b,"tagged_only":b,
                "visibility":{"type":"string","enum":["present","all","missing"]}}),
                );
                f["filters"]["properties"]["design_theme_id"] = json!({"type":"string","pattern":"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$","description":"Favorite label ID from theme list on this source. Applied before counting and pagination."});
                f["filters"]["description"] = json!(
                    "favorites_only selects starred files across favorite labels. include_tags and exclude_tags match file tags. Use design_theme_id for one favorite label."
                );
                out = json!({"type":"object","required":["source_key","results","groups","returned_count"],"properties":{
                    "results":{"type":"array","items":{"type":"object","required":["asset_ref","filename","matched_queries"],
                    "properties":{"folder_rating":score,"album_rating":score}}},
                    "groups":{"type":"array","items":{"type":"object","required":["query","asset_refs","total_count","total_count_exact"]}}}});
            }
            if op != "index" {
                f["intent"] = keyword.clone();
            }
            if op == "index" {
                f["filters"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("album");
                f["query"] = keyword.clone();
                f["query"]["description"] = json!(
                    "Optional keyword string intersected with directory, album and file filters. Browse without it or reuse a group's search object to retrieve files."
                );
                f["path"] = keyword.clone();
                f["path"]["description"] = json!(
                    "Literal fragment of the displayed directory path. Both slash styles work."
                );
                f["album_name"] = keyword.clone();
                f["album_kind"] = json!({"type":"string","enum":["metadata","folder"],
                    "description":"metadata includes only albums shown in the library sidebar. folder is a fallback group for files without embedded album metadata."});
                f["album_name"]["description"] =
                    json!("Literal substring of the shared sound library (album) name.");
                f["depth"] = json!({"type":"integer","minimum":1,"maximum":64,
                    "description":"Roll up subtrees at this depth below folder (or the library). Omit for direct folders."});
                example = json!({"query":"door","path":"Foley","album_name":"Effects","limit":10});
                out = json!({"type":"object","required":["source_key","groups","total_groups","total_matches","returned_count"],
                    "properties":{"groups":{"type":"array","items":{"type":"object",
                    "required":["folder_id","path","depth","album_id","album_name","matching_count","search","folder_rating","album_rating"],
                    "properties":{"folder_rating":score,"album_rating":score,
                    "search":{"type":"object","description":"Pass to agent search --input - on the same source. Add a query array when browsing without keywords."}}}}}});
            } else if op == "search" {
                f["query"] = json!({"type":"array","items":keyword,"minItems":1,"maxItems":12});
                f["query"]["description"] = json!(
                    "Independent keyword groups chosen by the agent. No offline dictionary or suggestion step is needed."
                );
                f["cursor"] = s.clone();
                let mut group = object(
                    json!({"text":keyword,"kind":{"type":"string","enum":["main","layer"]},"layer":{"type":"string","maxLength":40}}),
                );
                group["required"] = json!(["text"]);
                group["if"] = json!({"required":["kind"],"properties":{"kind":{"const":"layer"}}});
                group["then"] =
                    json!({"required":["layer"],"properties":{"layer":{"pattern":r"\S"}}});
                f["queries"] = json!({"type":"array","items":group,"maxItems":12,"minItems":1});
                example = json!({"queries":[{"text":"ice crack"},{"text":"crystal shimmer","kind":"layer","layer":"tail"}],"limit":10});
            } else {
                required.push("intent");
                f["layers"] = b.clone();
                f["engine"] = json!({"type":"string","enum":["offline","configured"],"description":"Optional explicit planning only. Agents should normally compose their own query groups and call search directly. Configured may send text and incur charges."});
                example = json!({"intent":"科幻爆炸","engine":"offline","layers":true});
            }
        }
        "dsp" => {
            f["action"] = json!({"type":"string","enum":["list","describe","analyze","align","validate","render","export-rpp","envelope","waveshaper"]});
            f["synth"] = json!({"type":"object","description":"Generated source in place of input, also available on each project Take. See agent dsp describe --tool synth. Local synthesis needs no library."});
            required.push("action");
            for name in [
                "input",
                "reference",
                "quality",
                "project",
                "output",
                "options",
            ] {
                f[name] = json!({"type":"object"});
            }
            for name in ["effects", "jobs"] {
                f[name] = json!({"type":"array","items":{"type":"object"}});
            }
            f["tool"] = s.clone();
            f["tool"]["description"] = json!(
                "For describe, use an ID from dsp list. call.stdin is the full request including action. Only insertable tools supply an effect for a chain."
            );
            f["project_file"] = s.clone();
            f["sample_rate"] = json!({"type":"integer","minimum":8000,"maximum":384000});
            f["probe_frames"] =
                json!({"type":"array","maxItems":256,"items":{"type":"integer","minimum":0}});
            f["envelopes"] = json!({"type":"array","maxItems":256,"items":{"type":"object","required":["target","points"],"additionalProperties":false,
                "properties":{"target":{"type":"string","description":"volume_db | pan | pitch (semitones) | fx.0.band1.drive_db (zero-based effect index)"},
                "points":{"type":"array","minItems":1,"maxItems":4096,"items":{"type":"object","additionalProperties":false,"required":["value"],"oneOf":[{"required":["frame"]},{"required":["ms"]},{"required":["seconds"]}],
                "properties":{"frame":{"type":"integer","minimum":0},"ms":{"type":"number","minimum":0},"seconds":{"type":"number","minimum":0},"value":{"type":["number","boolean","string"]},"shape":{"type":"string","enum":["smooth","linear","step"]}}}}}}});
            example = json!({"action":"render","input":{"path":"input.wav"},"effects":[{"type":"filter","mode":"highpass","frequency_hz":35}],"quality":{"oversampling":4},"output":{"destination":"Renders","filename":"Processed.wav"}});
        }
        "describe" => {
            f["operation"] = json!({"type":"string","enum":OPS});
            example = json!({"operation":"search"});
            required.push("operation");
        }
        "waveform" | "reapeaks" => {
            let key = if op == "waveform" { "ref" } else { "path" };
            f[key] = s.clone();
            required.push(key);
            f["buckets"] = json!({"type":"integer","minimum":64,"maximum":2048,"default":128});
            f["colors"] = json!({"type":"boolean","default":true});
            if op == "waveform" {
                f["metrics"] = json!({"type":"boolean","default":false,"description":"Measure original PCM. Requires exact. May download a remote original."});
                f["quality"] =
                    json!({"type":"string","enum":["auto","cached","exact"],"default":"exact"});
            }
            if op == "reapeaks" {
                f["analysis_level"] = json!({"type":"integer","minimum":1,"maximum":15,"description":"0-based coarse level for optional 12-bit spectrogram and M/S power"});
            }
            f["summary_only"] = json!({"type":"boolean","default":false});
            for field in ["start_frame", "end_frame"] {
                f[field] = json!({"type":"integer","minimum":0});
            }
            for field in ["start_seconds", "end_seconds"] {
                f[field] = n.clone();
            }
            example = if op == "waveform" {
                json!({"ref":"<asset_ref>","buckets":128})
            } else {
                json!({"path":"clip.wav.reapeaks","buckets":128})
            };
            out = json!({"type":"object","required":["origin","channels","sample_rate","start_frame","end_frame","bucket_frames","bucket_count","summary","columns","peaks"],
              "properties":{"summary":{"type":"array"},"peaks":{"type":["array","null"],"description":"peaks[channel][bucket][column], null in summary_only mode"},
              "columns":{"const":["min","max","rms","dominant_hz","tonality","rgb"]}}});
        }
        "build-peaks" => {
            f["ref"] = s.clone();
            f["mode"] = json!({"type":"string","enum":["private","shared","adjacent"]});
            f["loudness"] = json!({"type":"boolean","default":false});
            f["peaks_per_second"] =
                json!({"type":"integer","minimum":1,"maximum":4000,"default":300});
            required.extend(["ref", "mode"]);
            example = json!({"ref":"<asset_ref>","mode":"private"});
            out["required"] = json!([
                "asset_ref",
                "mode",
                "path",
                "format",
                "native_bucket_frames"
            ]);
        }
        "info" | "probe" | "resolve" => {
            f["ref"] = s.clone();
            required.push("ref");
            example = json!({"ref":"<asset_ref>"});
        }
        "export" => {
            let mut item = object(
                json!({"asset_ref":s,"filename":s,"mode":{"type":"string","enum":["slice","copy"]},
                "start_seconds":n,"end_seconds":n,"start_frame":i,"end_frame":i}),
            );
            item["required"] = json!(["asset_ref", "mode"]);
            f["items"] = json!({"type":"array","items":item,"minItems":1,"maxItems":100});
            f["destination"] = s.clone();
            f["selection"] = b.clone();
            f["manifest"] = b.clone();
            required.push("destination");
            example = json!({"destination":"Audio","items":[{"asset_ref":"<asset_ref>","mode":"slice","start_seconds":0.2,"end_seconds":1.4}]});
        }
        "rate" => {
            f["folder"] = json!({"type":"integer","minimum":1});
            f["album_id"] = json!({"type":"integer","minimum":1});
            f["identity"] = json!({"type":"string","minLength":1,"description":"Expected exact folder path or album name returned by index."});
            f["source_key"] = s.clone();
            f["score"] = json!({"type":"number","minimum":0,"maximum":10,"multipleOf":0.1});
            f["clear"] = b.clone();
            example = json!({"folder":42});
            out = json!({"type":"object","required":["kind","id","identity","rating","source_key"],
                "properties":{"rating":score}});
        }
        "theme" => {
            f["action"] = json!({"type":"string","enum":["list","show","create","rename","delete","add","remove"]});
            f["id"] = s.clone();
            f["name"] = s.clone();
            f["confirm"] = b.clone();
            f["refs"] = refs;
            page(&mut f);
            required.push("action");
            example = json!({"action":"show","source":"local:<library-id>","id":"<theme-uuid>","limit":100});
        }
        "edit" => {
            f["refs"] = refs;
            required.push("refs");
            for key in ["tags", "color", "notes"] {
                f[key] = json!({"type":"string"});
            }
            f["favorite"] = b.clone();
            f["color"]["pattern"] = json!("^(#[0-9a-fA-F]{6})?$");
            f["expected_revision"] = json!({"type":"integer","minimum":0,"description":"Required for remote writes. Use the snapshot_revision you reviewed. Omit for a local library."});
            f["dry_run"] = json!({"type":"boolean","description":"Inspect current values and proposed patch without sending writes."});
            f["tag_mode"] = json!({"type":"string","enum":["append","remove","replace"]});
            example = json!({"refs":["<asset_ref>"],"tags":"review","tag_mode":"append"});
        }
        "playback" => {
            required.push("action");
            f["action"] = json!({"type":"string","enum":["status","play","pause","stop","seek","volume","audition"]});
            f["ref"] = s.clone();
            f["volume"] = json!({"type":"number","minimum":0,"maximum":1});
            f["seconds"] = json!({"type":"number","minimum":0});
            f["rate"] = n.clone();
            f["pitch"] = n.clone();
            f["mono"] = b.clone();
            f["repeat"] = b.clone();
            example = json!({"action":"play","ref":"<asset_ref>"});
        }
        "desktop" => {
            required.push("action");
            f["action"] =
                json!({"type":"string","enum":["status","context","select","show","job","cancel"]});
            f["action"]["description"] = json!(
                "Use context to identify the visible view. show creates text tasks using the text task conditions. select switches to the text task."
            );
            let scope = json!({"type":"object","properties":{
                "folder_id":{"type":["integer","null"]},"album_id":{"type":["integer","null"]}}});
            out["properties"] = json!({
                "active_view":{"enum":["text","ai","similarity"],"description":"Visible view in a context reply. Absent on older desktops."},
                "request":{"type":"object","description":"Last admitted text task request, including when hidden."},
                "similarity":{"type":["object","null"],"description":"Present only in the similarity view. No reference paths or audio.",
                    "properties":{
                        "channel":{"enum":["dsp384","style128","auto"]},
                        "busy":{"type":"boolean"},
                        "query":{"type":["object","null"],"description":"Snapshot that produced the matches or is in flight. Null before a search.",
                            "properties":{"scope":scope,"keyword":{"type":"string"},"prefer":{"type":"boolean"},"channel":{"enum":["dsp384","style128","auto"]},"options":{"type":"object"}}},
                        "result_scope":scope,"filters":{"type":"object","description":"Applied within retrieved matches only."},
                        "visible_count":{"type":"integer"},"total_files":{"type":"integer"}
                    }}
            });
            f["ref"] = s.clone();
            f["query"] = json!({"type":"array","items":keyword,"minItems":1,"maxItems":8});
            f["job_id"] = s.clone();
            example = json!({"action":"show","query":["metal door","heavy latch"]});
        }
        "history" => {
            page(&mut f);
            f["kind"] = json!({"type":"string","enum":["plays","scans"]});
        }
        "folders" | "albums" => {
            page(&mut f);
            if op == "folders" {
                f["parent"] = i.clone();
            }
        }
        "sync" => {
            f["force"] = b.clone();
        }
        "scan" => {
            f["path"] = s.clone();
            required.push("path");
            f["full"] = b.clone();
            example = json!({"path":"Sounds"});
        }
        "skill" => {
            f["action"] = json!({"type":"string","enum":["export","status","check"],"description":"status/check compares managed files in <destination>/audiolib-explorer without reading local bindings or replacing files. export requires a fresh directory."});
            f["destination"] = s;
            f["bind_cli"] = b;
            required.extend(["action", "destination"]);
            example = json!({"action":"export","destination":".agents/skills"});
        }
        "libraries" => {
            out = json!({"type":"array","items":{"type":"object","required":["source","name","available","active"]}})
        }
        _ => {}
    }
    let mut schema = object(f);
    schema["required"] = json!(required);
    match op {
        "audio_find_similar"
        | "audio_refine"
        | "audio_index_control"
        | "audio_analyze"
        | "audio_compare"
        | "audio_preview_batch" => {
            super::similarity::describe(op, &mut schema, &mut out);
        }
        "theme" => {
            schema["description"] = json!(
                "Library-specific favorite labels. list returns themes. show takes a label ID and returns items including missing files. Continue with next_offset until null. All other actions modify the library."
            );
        }
        "rate" => {
            schema["description"] = json!(
                "Omit score and clear to read the shared rating. score replaces it and clear=true removes it. To verify the target, pass source_key from index and set identity to the exact path or album_name."
            );
            schema["oneOf"] = json!([{"required":["folder"]},{"required":["album_id"]}]);
            schema["not"] = json!({"required":["score","clear"]});
        }
        "waveform" | "reapeaks" => {
            schema["description"] = json!(
                "One complete half-open source range, or the whole recording. Cache ranges expand to native buckets."
            );
            schema["dependentRequired"] = json!({"start_frame":["end_frame"],"end_frame":["start_frame"],
                "start_seconds":["end_seconds"],"end_seconds":["start_seconds"]});
            schema["not"] = json!({"required":["start_frame","start_seconds"]});
            out["properties"]["summary"] = json!({"type":"array","description":"One entry per channel. Levels are sample dBFS, not true peaks or LUFS. Silent or unavailable measurements are null.",
                "items":{"type":"object","required":["peak_dbfs","rms_dbfs","crest_db","peak_range","nonzero_rms_p95_p10_db","peak_spectrum"],
                "properties":{"peak_range":{"type":["array","null"],"description":"[start_frame,end_frame) of the earliest highest bucket"},
                "peak_spectrum":{"type":["object","null"],"description":"Dominant Hz, tonality and RGB at the peak bucket, if available"}}}});
        }
        "search" => schema["oneOf"] = json!([{"required":["query"]},{"required":["queries"]}]),
        "export" => {
            schema["oneOf"] = json!([{"required":["items"]},{"required":["selection"],"properties":{"selection":{"const":true}}}]);
            out = json!({"type":"object","required":["items","succeeded","failed"],"properties":{
                "items":{"type":"array","items":{"type":"object","required":["success","asset_ref"],"properties":{
                    "path":{"type":"string"},"frames":{"type":"integer"},"range":{"type":["object","null"]},"error_code":{"type":"string"}
                }}},"succeeded":{"type":"integer"},"failed":{"type":"integer"},"manifest":{"type":"string"}
            }});
        }
        "resolve" | "probe" => {
            out["required"] = json!(["path", "asset_ref", "cached"]);
            out["properties"] = json!({"path":{"type":"string"},"asset_ref":{"type":"string"},"cached":{"type":"boolean"},"audio":{"type":"object"}});
        }
        "capabilities" => {
            out["required"] = json!(["version", "operations", "platform", "limits", "offline_ai"])
        }
        "describe" => {
            out["required"] = json!(["operation", "input_schema", "output_schema", "example"]);
            out["properties"] = json!({"keyword_prompt":{"type":"string","description":"Optional sound-design guidance for search. Adapt or skip it."}});
        }
        "history" => out = json!({"type":"array","items":{"type":"object"}}),
        "suggest" => {
            out["required"] = json!(["intent", "queries", "search"]);
            out["properties"] = json!({"search":{"type":"object","required":["stdin"],"description":"Pass search.stdin to search. Preserve your own source and filters."}});
        }
        "folders" | "albums" => out["required"] = json!([op]),
        "skill" => {
            out["oneOf"] = json!([{"required":["directory","files"]},{"required":["installed","matches","missing","different","embedded"]}])
        }
        _ => {}
    }
    contract::complete(op, &mut schema, &mut out);
    Ok(
        json!({"operation":op,"input_schema":schema,"example":example,
        "output_schema":{"type":"object","required":["api_version","success","data","error_code","request_id","warnings","execution_time_ms"],
        "properties":{"success":{"type":"boolean"},"api_version":{"const":1},"data":{"anyOf":[out,{"type":"null"}]},"warnings":{"type":"array"},"request_id":{"type":"string"},"error":{"type":["string","null"]},"error_code":{"type":["string","null"]},"execution_time_ms":{"type":"number"}}}}),
    )
}

fn validate(v: &Value, spec: &Value) -> Result<()> {
    match spec["type"].as_str() {
        Some("object") => {
            let o = v.as_object().context("Expected a JSON object")?;
            for (key, value) in o {
                let def = &spec["properties"][key];
                ensure!(!def.is_null(), "Unknown field: {key}");
                validate(value, def).with_context(|| format!("Invalid {key}"))?;
            }
            for k in spec["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                ensure!(o.contains_key(k), "Missing {k}");
            }
        }
        Some("array") => {
            let a = v.as_array().context("Expected an array")?;
            ensure!(
                !a.is_empty() && a.len() <= spec["maxItems"].as_u64().unwrap_or(100) as usize,
                "Invalid collection size"
            );
            for item in a {
                validate(item, &spec["items"])?
            }
        }
        Some("integer") => {
            let x = v.as_i64().context("Expected an integer")?;
            ensure!(
                x >= spec["minimum"].as_i64().unwrap_or(i64::MIN)
                    && x <= spec["maximum"].as_i64().unwrap_or(i64::MAX),
                "Out of range"
            );
        }
        Some("boolean") => ensure!(v.is_boolean(), "Expected a boolean"),
        Some("number") => {
            let value = v.as_f64().context("Expected a number")?;
            ensure!(
                spec["minimum"].as_f64().is_none_or(|min| value >= min)
                    && spec["maximum"].as_f64().is_none_or(|max| value <= max),
                "Out of range"
            );
        }
        _ => {
            let t = v.as_str().context("Expected a string")?;
            ensure!(
                !t.contains('\0')
                    && (spec["minLength"].is_null() || !t.trim().is_empty())
                    && spec["maxLength"]
                        .as_u64()
                        .is_none_or(|max| t.chars().count() <= max as usize),
                "Invalid string"
            );
        }
    }
    if let Some(values) = spec["enum"].as_array() {
        ensure!(values.contains(v), "Expected one of {values:?}");
    }
    Ok(())
}

/// Parse flags with the same allowlist as the JSON input. No shell evaluation.
pub(super) fn parse(args: &[String]) -> Result<(&str, Value)> {
    let op = args.first().map(String::as_str).unwrap_or("capabilities");
    let description = contract_for(op)?;
    let spec = &description["input_schema"];
    let mut input = json!({});
    let mut words = args.iter().skip(1).peekable();
    while let Some(word) = words.next() {
        if word == "--input" {
            ensure!(
                words.next().is_some_and(|x| x == "-"),
                "Use --input - for JSON stdin"
            );
            let mut buf = Vec::new();
            std::io::stdin().take(1_048_577).read_to_end(&mut buf)?;
            ensure!(buf.len() <= 1_048_576, "Input exceeds 1 MiB");
            let obj: Value = serde_json::from_slice(&buf).context("Invalid UTF-8 JSON")?;
            for (k, v) in obj.as_object().context("Expected JSON object")? {
                ensure!(input.get(k).is_none(), "Duplicate {k}");
                input[k] = v.clone();
            }
            continue;
        }
        let flag = word.strip_prefix("--");
        let key = match flag {
            Some("to") => "destination".into(),
            Some(name) => name.replace('-', "_"),
            None => match op {
                "describe" => "operation",
                "ai-search" | "suggest" => "intent",
                "index" | "search" => "query",
                _ => "action",
            }
            .to_string(),
        };
        let property = &spec["properties"][&key];
        ensure!(!property.is_null(), "Unsupported option for {op}: {key}");
        let kind = property["type"].as_str().unwrap_or_default();
        if kind == "boolean" && words.peek().is_none_or(|s| s.starts_with("--")) {
            ensure!(input.get(&key).is_none(), "Duplicate {key}");
            input[&key] = json!(true);
            continue;
        }
        let value = if flag.is_some() {
            words
                .next()
                .filter(|s| !s.starts_with("--"))
                .context("Option requires a value")?
        } else {
            word
        };
        if kind == "array" && property["items"]["type"] == "string" {
            input
                .as_object_mut()
                .unwrap()
                .entry(&key)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .context("Expected an array")?
                .push(json!(value));
        } else {
            ensure!(input.get(&key).is_none(), "Duplicate {key}");
            input[&key] = if kind == "string" {
                json!(value)
            } else {
                serde_json::from_str(value).context("Expected JSON value")?
            };
        }
    }
    if op == "dsp" {
        for (k, x) in input.as_object().unwrap() {
            let field = &spec["properties"][k];
            ensure!(!field.is_null(), "Unknown DSP field {k}");
            match field["type"].as_str() {
                Some("object") => ensure!(x.is_object(), "Expected object for {k}"),
                Some("array") => ensure!(x.is_array(), "Expected array for {k}"),
                _ => validate(x, field)?,
            }
        }
        ensure!(input["action"].is_string(), "DSP action required");
    } else {
        validate(&input, spec)?;
    }
    if matches!(op, "waveform" | "reapeaks") {
        if input["metrics"] == true {
            ensure!(
                input["quality"].as_str().unwrap_or("exact") == "exact",
                "metrics require quality exact"
            );
        }
        let has = |field: &str| input.get(field).is_some();
        ensure!(
            has("start_frame") == has("end_frame")
                && has("start_seconds") == has("end_seconds")
                && !(has("start_frame") && has("start_seconds")),
            "Supply one complete interval in frames or seconds, or omit both"
        );
        if has("start_frame") {
            ensure!(
                input["start_frame"].as_u64() < input["end_frame"].as_u64(),
                "Expected start_frame < end_frame"
            );
        }
        if let Some(start) = input["start_seconds"].as_f64() {
            ensure!(
                start >= 0.0 && input["end_seconds"].as_f64().is_some_and(|end| end > start),
                "Expected 0 <= start_seconds < end_seconds"
            );
        }
    }
    if op == "rate" {
        ensure!(
            input.get("folder").is_some() != input.get("album_id").is_some(),
            "Choose one folder or album_id"
        );
        if let Some(value) = input.get("score") {
            ensure!(
                input.get("clear").is_none()
                    && audiolib_core::ratings::Rating::parse(&value.to_string()).is_some(),
                "Use score 0.0–10.0 with at most one decimal place, or clear"
            );
        }
    }
    contract::check_action(&input, spec)?;
    if op == "search" {
        ensure!(
            input.get("query").is_some() != input.get("queries").is_some(),
            "Supply query or queries"
        );
        for group in input["queries"].as_array().into_iter().flatten() {
            ensure!(
                group["kind"] != "layer"
                    || group["layer"]
                        .as_str()
                        .is_some_and(|v| !v.trim().is_empty()),
                "Layer queries need a nonempty layer"
            );
        }
    }
    if let Some(id) = input["filters"]["design_theme_id"].as_str() {
        audiolib_core::design_theme::validate_id(id)?;
    }
    if op == "edit" {
        ensure!(
            ["tags", "notes", "favorite", "color"]
                .iter()
                .any(|key| input.get(key).is_some()),
            "Missing annotation fields"
        );
    }
    if matches!(
        op,
        "audio_compare" | "audio_preview_batch" | "audio_analyze"
    ) {
        let clips = usize::from(input.get("asset_ref").is_some())
            + ["items", "paths", "refs"]
                .iter()
                .map(|k| input[*k].as_array().map_or(0, Vec::len))
                .sum::<usize>();
        ensure!(
            (1..=12).contains(&clips) && (op != "audio_compare" || clips >= 2),
            "Expected 1–12 clips or at least two to compare"
        );
    }
    if op == "desktop" && input["action"] == "show" {
        for q in input["query"].as_array().context("Missing query")? {
            audiolib_core::ai_search::validate_ai_query(q.as_str().unwrap())?;
        }
    }
    Ok((op, input))
}
