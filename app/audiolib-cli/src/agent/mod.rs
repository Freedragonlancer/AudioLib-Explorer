// app/audiolib-cli/src/agent/mod.rs
//! Versioned, non-interactive API. Ordinary CLI and desktop settings stay independent.
mod api;
mod assets;
mod dsp;
mod rate;
mod reapeaks;
mod search;
mod similarity;
mod skill;
mod source;
mod theme;
mod timbre;
mod waveform;
use super::{
    AppConfig, Arc, AtomicBool, DataProvider, Instant, PathBuf, SqliteProvider, Value, json,
};
use anyhow::{Context, Result, bail, ensure};
use audiolib_core::{
    AudioFile, SearchRequest,
    config::{ActiveSource, DataSourceMode},
};
use source::Library;
use std::sync::atomic::Ordering;

pub(super) fn main(args: &[String], database: &Option<PathBuf>) -> std::process::ExitCode {
    let start = Instant::now();
    let request_id = uuid::Uuid::new_v4().to_string();
    let mut invalid = true;
    let cancel = Arc::new(AtomicBool::new(false));
    let response = (|| -> Result<Value> {
        let (op, input) = api::parse(args)?;
        ensure!(
            database.is_none() || input["source"].is_null(),
            "Choose one of --source and --database"
        );
        invalid = false;
        if !matches!(op, "scan" | "sync") {
            let signal = cancel.clone();
            ctrlc::set_handler(move || signal.store(true, Ordering::Release))?;
        }
        execute(op, &input, database, &cancel)
    })();
    let mut reply = match response {
        Ok(v) if v["success"].is_boolean() => v,
        Ok(v) => audiolib_core::success(v),
        Err(e) => {
            let mut result = audiolib_core::failure(&format!("{e:#}"));
            result["error_code"] = json!(if invalid {
                "INVALID_INPUT"
            } else if cancel.load(Ordering::Acquire) {
                "CANCELLED"
            } else {
                code(&e)
            });
            result
        }
    };
    reply["api_version"] = json!(1);
    reply["request_id"] = json!(request_id);
    reply["execution_time_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
    println!("{reply}");
    std::process::ExitCode::from(if reply["success"] == true {
        0
    } else if reply["error_code"] == "PARTIAL_FAILURE" {
        3
    } else if reply["error_code"] == "INVALID_INPUT" {
        2
    } else {
        1
    })
}

fn code(e: &anyhow::Error) -> &'static str {
    for key in [
        "INDEX_UPGRADE_REQUIRED",
        "CONFLICT",
        "PCM_CLIPPING",
        "STALE_ASSET",
        "STALE_SELECTION",
        "STALE_CURSOR",
        "LIBRARY_UNAVAILABLE",
        "DESKTOP_UNAVAILABLE",
        "SNAPSHOT_REQUIRED",
        "AI_UNAVAILABLE",
        "INVALID_INPUT",
        "INVALID_PEAKS",
        "INVALID_WAVEFORM",
        "ALREADY_EXISTS",
        "CACHE_MISS",
        "BUSY",
        "CANCELLED",
        "SOURCE_CHANGED",
    ] {
        if e.chain().any(|cause| cause.to_string().starts_with(key)) {
            return key;
        }
    }
    if e.chain()
        .any(|cause| cause.to_string().contains("CONFLICT:"))
    {
        return "CONFLICT";
    }
    if e.chain()
        .any(|cause| cause.to_string().contains("INDEX_UPGRADE_REQUIRED:"))
    {
        return "INDEX_UPGRADE_REQUIRED";
    }
    match e.downcast_ref::<audiolib_core::Error>() {
        Some(audiolib_core::Error::Validation(_)) => "INVALID_INPUT",
        Some(audiolib_core::Error::Cancelled) => "CANCELLED",
        Some(audiolib_core::Error::Busy(_)) => "BUSY",
        Some(audiolib_core::Error::NotFound(_)) => "NOT_FOUND",
        _ if e.is::<audiolib_ai::AiError>() => "AI_FAILED",
        _ if matches!(
            e.downcast_ref::<audiolib_remote::RemoteError>(),
            Some(audiolib_remote::RemoteError::Busy { .. })
        ) =>
        {
            "BUSY"
        }
        _ if e.is::<audiolib_remote::RemoteError>() => "REMOTE_FAILED",
        _ if e.is::<std::io::Error>() => "IO_ERROR",
        _ => "OPERATION_FAILED",
    }
}
fn desktop(value: Value) -> Result<Value> {
    let reply = audiolib_ipc::request(value)
        .context("DESKTOP_UNAVAILABLE: open the matching desktop profile")?;
    if reply["success"] != true {
        bail!(
            "{}",
            reply["error"].as_str().unwrap_or("Desktop request failed")
        )
    }
    Ok(reply["data"].clone())
}

fn execute(
    op: &str,
    input: &Value,
    database: &Option<PathBuf>,
    cancel: &Arc<AtomicBool>,
) -> Result<Value> {
    match op {
        "timbre" if input["action"] == "send" => {
            ensure!(
                database.is_none(),
                "INVALID_INPUT: send targets the active desktop"
            );
            return timbre::send(input, cancel);
        }
        "dsp" => return dsp::run(input, database, cancel),
        "reapeaks" => return reapeaks::read(input, cancel),
        "audio_tools" => return similarity::tools(),
        "audio_style_status" => return similarity::model_status(input["verify"] == true),
        "describe" => return api::describe(input["operation"].as_str().unwrap()),
        "skill" if input["action"] != "export" => {
            return skill::status(string(input, "destination")?);
        }
        "skill" => return skill::export(string(input, "destination")?, input["bind_cli"] == true),
        "suggest" => {
            let plan = search::suggest(&AppConfig::load_for_agent()?, input, cancel)?;
            let queries = plan
                .queries
                .iter()
                .map(|q| json!({"text":q.text,"kind":q.kind,"layer":q.layer}))
                .collect::<Vec<_>>();
            let mut data = json!(plan);
            data["search"] = json!({"stdin":{"queries":queries}});
            return Ok(data);
        }
        "capabilities" => {
            let config = AppConfig::load_for_agent();
            let info = desktop(json!({"command":"agent","action":"status"}))
                .ok()
                .map(|status| json!({"ready":status["ready"],"api_version":status["api_version"]}));
            let ai = config
                .as_ref()
                .ok()
                .and_then(|cfg| audiolib_ai::storage::ProfileStore::open(&cfg.data_root()).ok())
                .is_some_and(|store| store.selected().is_some());
            return Ok(
                json!({"version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,
                "operations":api::OPS,"skill":skill::identity(),"search_entrypoint":"search","audio_similarity":{"version":1,"discovery":"audio_tools","analysis_opt_in":true,"review_provider":null},"dsp":dsp::summary(),"desktop":info,"configured_profile":ai,"offline_ai":true,
                "sources":config.as_ref().ok().map(source::libraries),"config_readable":config.is_ok(),
                "limits":{"input_bytes":1048576,"queries":12,"query_chars":500,"limit":500,"exports":100,"edits":100,"waveform_buckets":2048,"waveform_channel_buckets":32768}}),
            );
        }
        _ => {}
    }
    if database.is_some()
        && matches!(op, "desktop" | "playback")
        && input["ref"].is_null()
        && input["action"] != "show"
    {
        bail!("INVALID_INPUT: this action controls the current desktop");
    }
    let cfg = source::select(input, database)?;
    let server = cfg.data_source.mode == DataSourceMode::Server;
    match op {
        "audio_style_install" => {
            ensure!(
                input["confirm"] == true,
                "INVALID_INPUT: confirm installation"
            );
            let file = input["model_file"].as_str().map(std::path::Path::new);
            use audiolib_remote::style::device;
            use audiolib_remote::style::install;
            let mode = input["device"]
                .as_str()
                .map(device::Mode::parse)
                .transpose()?;
            let setup = install::install_auto(
                file,
                None,
                cancel,
                |_, _| {},
                || {
                    if !server {
                        return Ok(None);
                    }
                    Library::open(cfg)
                        .and_then(|lib| lib.client())
                        .map(Some)
                        .map_err(|e| audiolib_core::Error::Validation(e.to_string()))
                },
            )?;
            ensure!(
                setup == install::Setup::Ready,
                "Style 128 unavailable on GitHub and no library mirror. Use --model-file or AUDIOLIB_STYLE_MODEL_URL"
            );
            if let Some(mode) = mode {
                let applied = device::apply(mode, cancel, |_, _| {})?;
                let mut reply = similarity::model_status(false)?;
                reply["backend"] = json!(applied.backend);
                reply["verified"] = json!(applied.backend.is_some());
                reply["restart_required"] = json!(applied.restart);
                reply["fallback"] = json!(applied.warning);
                return Ok(reply);
            }
            return similarity::model_status(true);
        }
        "libraries" => return Ok(source::libraries(&cfg)),
        "sync" => {
            ensure!(server, "INVALID_INPUT: sync requires a server source");
            return source::remote_command(
                &cfg,
                &super::RemoteCommand::Sync {
                    force: input["force"] == true,
                    restart: false,
                },
            );
        }
        "scan" => {
            ensure!(
                !server && cfg.paths.database.is_file(),
                "LIBRARY_UNAVAILABLE: scan needs an existing local library"
            );
            let provider = super::open_provider(&cfg, &Some(cfg.paths.database.clone()))?;
            return super::run_scan(
                provider,
                &cfg,
                std::path::Path::new(string(input, "path")?),
                false,
                input["full"] == true,
                0,
            );
        }
        "desktop"
            if matches!(
                input["action"].as_str(),
                Some("status" | "context" | "job" | "cancel")
            ) =>
        {
            return desktop(
                json!({"command":"agent","action":input["action"],"job_id":input["job_id"]}),
            );
        }
        "playback" if input["ref"].is_null() => {
            let action = input["action"].as_str().unwrap();
            let mut msg = input.clone();
            msg["command"] = json!(action);
            if action == "audition" {
                msg["settings"] = json!({"pitch_semitones":input["pitch"].as_f64().unwrap_or(0.),"rate":input["rate"].as_f64().unwrap_or(1.),
                "mono":input["mono"]==true,"loop_enabled":input["repeat"]==true});
            }
            return desktop(msg);
        }
        _ => {}
    }
    let lib = Library::open(cfg)?;
    let limit = input["limit"].as_u64().unwrap_or(20) as usize;
    let offset = input["offset"].as_u64().unwrap_or_default() as usize;
    match op {
        "search" | "ai-search" => search::search(&lib, input, op == "ai-search", cancel),
        "timbre" => timbre::run(&lib, input, cancel),
        name if name.starts_with("audio_") => similarity::run(&lib, name, input, cancel),
        "index" => search::catalog(&lib, input, cancel),
        "rate" => rate::run(&lib, input, cancel),
        "stats" => Ok(json!(lib.db.stats()?)),
        "folders" => {
            let ratings = lib.db.ratings()?;
            let rows = lib
                .db
                .folders(input["parent"].as_i64())?
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|folder| {
                    let mut row = json!(folder);
                    row["folder_rating"] =
                        json!(ratings.score(audiolib_core::ratings::Kind::Folder, folder.id));
                    row
                })
                .collect::<Vec<_>>();
            Ok(json!({"folders":rows}))
        }
        "albums" => {
            let ratings = lib.db.ratings()?;
            let rows = lib
                .db
                .album_facets(&SearchRequest::default())?
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|album| {
                    let mut row = json!(album);
                    row["album_rating"] =
                        json!(ratings.score(audiolib_core::ratings::Kind::Album, album.album.id));
                    row
                })
                .collect::<Vec<_>>();
            Ok(json!({"albums":rows}))
        }
        "history" => lib.history(input["kind"] == "scans", limit, offset),
        "build-peaks" => reapeaks::build(&lib, input, cancel),
        "waveform" => waveform::run(&lib, input, cancel),
        "info" => {
            let mut file = json!(lib.record(string(input, "ref")?)?);
            file["snapshot_revision"] = json!(lib.state.as_ref().map(|s| s.revision));
            Ok(file)
        }
        "probe" | "resolve" | "export" => assets::run(&lib, op, input, cancel),
        "theme" => theme::run(&lib, input, limit, offset, cancel),
        "edit" => lib.edit(input),
        "desktop" | "playback" => {
            let action = string(input, "action")?;
            if action == "show" {
                return desktop(
                    json!({"command":"agent","action":"show","source_key":lib.key,"query":input["query"]}),
                );
            }
            ensure!(
                matches!(action, "select" | "play"),
                "INVALID_INPUT: --ref supports select/play"
            );
            let reference = string(input, "ref")?;
            lib.record(reference)?;
            desktop(
                json!({"command":"agent","action":action,"source_key":lib.key,"asset_ref":reference}),
            )
        }
        _ => bail!("INVALID_INPUT: unknown operation"),
    }
}
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .with_context(|| format!("INVALID_INPUT: missing {key}"))
}
