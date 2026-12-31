// app/audiolib-cli/src/agent/api/contract.rs
//! Action-specific fields shared by discovery and parsing. Media, permissions,
// paths and record identity are validated by the operation owning them.
use super::*;

// The global properties carry types and limits. Branches only narrow the
// field set, required arguments and values fixed by an action.
fn branch(action: &str, required: &[&str], optional: &[&str]) -> Value {
    let mut props = json!({"action":{"const":action}});
    for key in required.iter().chain(optional) {
        props[key] = json!({});
    }
    json!({"properties":props,"additionalProperties":false,"required":required})
}

pub(super) fn complete(op: &str, input: &mut Value, out: &mut Value) {
    let f = &mut input["properties"];
    let s = json!({"type":"string"});
    let n = json!({"type":"integer","minimum":0});
    let b = json!({"type":"boolean"});
    let list = json!({"type":"array","items":{"type":"object"}});
    let obj = json!({"type":"object"});
    match op {
        "search" => {
            input["description"] = json!(
                "Default text search. Use your own sound-design judgment and library vocabulary. The keyword_prompt in describe search is optional. No planning command is required."
            );
        }
        "suggest" | "ai-search" => {
            input["description"] = json!(
                "Optional planning only when requested. Prefer direct agent-authored search queries. Do not call this before normal search."
            );
        }
        "theme" => {
            let mut delete = branch("delete", &["id", "confirm"], &["source"]);
            delete["properties"]["confirm"] = json!({"const":true});
            input["oneOf"] = json!([
                branch("list", &[], &["source"]),
                branch("show", &["id"], &["source", "offset", "limit"]),
                branch("create", &["name"], &["source"]),
                branch("rename", &["id", "name"], &["source"]),
                delete,
                branch("add", &["id", "refs"], &["source"]),
                branch("remove", &["id", "refs"], &["source"])
            ]);
            out["properties"] = json!({"themes":list,"theme":obj,"items":list,"total_count":n,"offset":n,
              "next_offset":{"type":["integer","null"]},"id":s,"changed":n,"skipped":n});
            out["anyOf"] = json!([{"required":["themes"]},{"required":["theme","items","next_offset"]},{"required":["id","changed","skipped"]}]);
        }
        "desktop" => {
            input["oneOf"] = json!([
                branch("status", &[], &[]),
                branch("context", &[], &[]),
                branch("select", &["ref"], &["source"]),
                branch("show", &["query"], &["source"]),
                branch("job", &["job_id"], &[]),
                branch("cancel", &["job_id"], &[])
            ])
        }
        "playback" => {
            input["oneOf"] = json!([
                branch("status", &[], &[]),
                branch("pause", &[], &[]),
                branch("stop", &[], &[]),
                branch("play", &[], &["source", "ref"]),
                branch("volume", &["volume"], &[]),
                branch("seek", &["seconds"], &[]),
                branch("audition", &[], &["pitch", "rate", "mono", "repeat"])
            ]);
            input["dependentRequired"] = json!({"source":["ref"]});
            out["properties"] = json!({"accepted":b,"id":n,"action":s,"state":s});
        }
        "waveform" => {
            input["if"] = json!({"required":["metrics"],"properties":{"metrics":{"const":true}}});
            input["then"] = json!({"properties":{"quality":{"const":"exact"}}});
        }
        "edit" => {
            input["anyOf"] = json!([{"required":["tags"]},{"required":["color"]},{"required":["notes"]},{"required":["favorite"]}]);
            out["properties"] = json!({"dry_run":b,"before":list,"patch":obj,"tag_mode":s,"updated":n,"report":obj,
                "snapshot_revision":{"type":["integer","null"]},"revision":n,"revision_before":n,"cache":obj});
        }
        "skill" => {
            input["oneOf"] = json!([
                branch("export", &["destination"], &["bind_cli"]),
                branch("status", &["destination"], &[]),
                branch("check", &["destination"], &[])
            ])
        }
        "dsp" => {
            f["jobs"]["minItems"] = json!(1);
            f["jobs"]["maxItems"] = json!(100);
            f["jobs"]["items"]["not"] =
                json!({"anyOf":[{"required":["source"]},{"required":["action"]}]});
            let mut rules = vec![
                branch("list", &[], &["source"]),
                branch("describe", &["tool"], &["options", "source"]),
                branch("waveshaper", &[], &["options"]),
            ];
            for name in [
                "analyze",
                "align",
                "validate",
                "render",
                "export-rpp",
                "envelope",
            ] {
                let mut rule = branch(name, &[], &[]);
                for key in f
                    .as_object()
                    .unwrap()
                    .keys()
                    .filter(|k| !matches!(k.as_str(), "action" | "tool" | "jobs"))
                {
                    rule["properties"][key] = json!({});
                }
                rules.push(rule);
            }
            rules.push(branch("render", &["jobs"], &["source"]));
            input["oneOf"] = json!(rules);
            out["properties"] = json!({"tools":list,"parameters":{"oneOf":[list,obj]},"call":obj,"items":list,"succeeded":n,"failed":n,
                "search":obj,"path":s,"frames":n,"sample_rate":n});
        }
        "audio_index_status" => {
            out["required"] = json!(["source_key", "dsp", "style"]);
            out["properties"] = json!({"source_key":s,"dsp":obj,"style":obj});
        }
        "audio_index_control" => {
            out["required"] = json!(["source_key"]);
            out["properties"] = json!({"source_key":s,"running":b,"job":{"type":["string","null"]},"storage":obj,"dsp":obj,"style":obj});
        }
        "audio_index_inventory" => {
            out["required"] = json!(["source_key", "coverage", "storage", "folders", "albums"]);
            out["properties"] = json!({"source_key":s,"coverage":obj,"storage":obj,"folders":list,"albums":list,"folder_count":n,"album_count":n});
        }
        "audio_style_status" | "audio_style_install" => {
            out["required"] = json!(["configured", "verified", "model", "dimensions"]);
            out["properties"] = json!({"configured":b,"verified":b,"model":s,"dimensions":n,"device":s,"restart_required":b});
        }
        "stats" => {
            out["required"] = json!(["audio_files", "folders", "total_duration", "total_bytes"]);
            out["properties"] = json!({"audio_files":n,"folders":n,"total_duration":{"type":"number"},"total_bytes":n,"missing_files":n});
        }
        "info" => {
            out["required"] = json!(["id", "filename", "snapshot_revision"]);
            out["properties"] = json!({"id":n,"filename":s,"tags":s,"favorite":b,"missing":b,"snapshot_revision":{"type":["integer","null"]}});
        }
        "scan" => {
            out["required"] = json!(["state", "processed", "errors"]);
            out["properties"] = json!({"state":s,"processed":n,"errors":n,"discovered":n,"added":n,"updated":n,"removed":n});
        }
        "sync" => {
            out["required"] = json!(["library_id", "revision", "downloaded"]);
            out["properties"] =
                json!({"library_id":s,"revision":n,"downloaded":b,"database":s,"snapshot_bytes":n});
        }
        _ => {}
    }
}

pub(super) fn check_action(input: &Value, spec: &Value) -> Result<()> {
    let Some(action) = input["action"].as_str() else {
        return Ok(());
    };
    let Some(rules) = spec["oneOf"].as_array() else {
        return Ok(());
    };
    let rule = rules
        .iter()
        .find(|r| {
            r["properties"]["action"]["const"] == action
                && (action != "render"
                    || r["properties"].get("jobs").is_some() == input.get("jobs").is_some())
        })
        .context("Unsupported action")?;
    for key in rule["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
    {
        ensure!(input.get(key).is_some(), "Missing {key} for {action}");
    }
    for (key, value) in input.as_object().unwrap() {
        let field = rule["properties"]
            .get(key)
            .with_context(|| format!("Unexpected field {key} for {action}"))?;
        if let Some(expected) = field.get("const") {
            ensure!(value == expected, "Expected {key}={expected}");
        }
    }
    if action == "play" && input.get("source").is_some() {
        ensure!(input.get("ref").is_some(), "Specify ref with source");
    }
    Ok(())
}
