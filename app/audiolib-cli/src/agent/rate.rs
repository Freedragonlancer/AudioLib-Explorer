// app/audiolib-cli/src/agent/rate.rs
//! Read or edit the same quality rating shown by the desktop.
use super::*;
use audiolib_core::ratings::{Change, Kind, Rating};

pub(super) fn run(lib: &Library, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    if let Some(key) = input["source_key"].as_str() {
        ensure!(key == lib.key, "SOURCE_CHANGED: select this library again");
    }
    let (kind, id, identity) = if let Some(id) = input["folder"].as_i64() {
        (Kind::Folder, id, lib.db.get_folder(id)?.path)
    } else {
        let id = input["album_id"]
            .as_i64()
            .context("INVALID_INPUT: missing album_id")?;
        (Kind::Album, id, lib.db.get_album(id)?.name)
    };
    if let Some(expected) = input["identity"].as_str() {
        ensure!(expected == identity, "STALE_SELECTION: refresh the index");
    }
    let mut reply = json!({"source_key":lib.key,"kind":kind,"id":id,"identity":identity});
    let rating = if input["clear"] == true {
        Rating::Clear
    } else if let Some(score) = input.get("score") {
        Rating::parse(&score.to_string()).context("INVALID_INPUT: invalid score")?
    } else {
        reply["rating"] = json!(lib.db.ratings()?.score(kind, id));
        return Ok(reply);
    };
    let score = match rating {
        Rating::Set(tenths) => Some(f64::from(tenths) / 10.0),
        Rating::Clear => None,
    };
    let change = Change {
        kind,
        id,
        identity,
        rating,
    };
    change.validate()?;
    ensure!(
        !cancel.load(Ordering::Acquire),
        "CANCELLED: rating not submitted"
    );
    let outcome = if let Ok(_guard) = super::super::require_closed_desktop(&lib.cfg.paths.settings)
    {
        if let Some(state) = &lib.state {
            let client = lib.client()?;
            let cache = audiolib_remote::RemoteCache::new(&lib.cfg.data_root());
            let writer = audiolib_remote::RemoteWriter::new(
                client.clone(),
                cache.clone(),
                state.library_id.clone(),
            );
            let result = writer.rate(&lib.db, &change).map(|o| {
                (
                    "rate",
                    json!({"changed":o.value}),
                    o.revision_before,
                    o.revision,
                    o.cache,
                )
            });
            super::super::remote_write_reply(&client, &cache, result)?
        } else {
            let provider =
                super::super::open_provider(&lib.cfg, &Some(lib.cfg.paths.database.clone()))?;
            json!({"changed":provider.rate(&change)?})
        }
    } else {
        let job = desktop(
            json!({"command":"agent","action":"rate","source_key":lib.key,"request":change}),
        )?;
        source::wait_job(job, cancel)?
    };
    reply["rating"] = json!(score);
    reply["write"] = outcome;
    Ok(reply)
}
