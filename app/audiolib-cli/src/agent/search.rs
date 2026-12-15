// app/audiolib-cli/src/agent/search.rs
//! Independent AND searches, bounded interleaving and precise provenance.
use super::*;
use audiolib_ai::{reference::ReferenceIndex, storage::ProfileStore};
use audiolib_core::{
    SearchFilters, SearchScope,
    ai_search::{AiQueryPlan, MAX_AI_QUERIES, validate_ai_query, validate_intent},
    ratings::Kind,
};
use std::collections::{HashMap, HashSet};

pub(super) fn suggest(cfg: &AppConfig, input: &Value, cancel: &AtomicBool) -> Result<AiQueryPlan> {
    let intent = string(input, "intent")?;
    validate_intent(intent)?;
    let layers = input["layers"] == true;
    let index = ReferenceIndex::embedded();
    if input["engine"] != "configured" {
        return Ok(index.local_plan(intent, layers)?);
    }
    // AI profiles and accounting belong to the active desktop, even when searching another library.
    let plan = if let Ok(_guard) = super::super::require_closed_desktop(&cfg.paths.settings) {
        let cfg = AppConfig::load_for_agent()?;
        let mut store = ProfileStore::open(&cfg.data_root())?;
        let job = audiolib_remote::ai_transport::Generation::prepare(
            &mut store,
            &cfg,
            intent,
            layers,
            &chrono::Utc::now().format("%Y-%m").to_string(),
        )?;
        let response = job.execute(cancel)?;
        if store
            .record_tokens(
                job.profile_id(),
                response.input_tokens,
                response.output_tokens,
            )
            .is_err()
        {
            eprintln!("AI token accounting could not be saved");
        }
        response.plan
    } else {
        let reply =
            desktop(json!({"command":"agent","action":"generate","intent":intent,"layers":layers}))
                .context("AI_UNAVAILABLE: desktop is not ready")?;
        serde_json::from_value(source::wait_job(reply, cancel)?)?
    };
    index.validate(&plan)?;
    Ok(plan)
}

fn base(input: &Value) -> Result<SearchRequest> {
    let mut filters = serde_json::to_value(SearchFilters::default())?;
    if let Some(fields) = input["filters"].as_object() {
        for (key, value) in fields {
            if key != "type" {
                filters[key] = value.clone();
            }
        }
    }
    ensure!(
        input["type"].is_null() || input["filters"]["type"].is_null(),
        "INVALID_INPUT: specify type once"
    );
    if let Some(id) = input["album_id"].as_i64() {
        ensure!(
            filters["album_id"].is_null() && filters["album"].is_null(),
            "INVALID_INPUT: specify album once"
        );
        filters["album_id"] = json!(id);
    }
    filters["wav_only"] = json!(input["type"] != "all" && input["filters"]["type"] != "all");
    let mut req = SearchRequest {
        scope: SearchScope::CLIENT_DEFAULT,
        filters: serde_json::from_value(filters).context("INVALID_INPUT: invalid filters")?,
        folder_id: input["folder"].as_i64(),
        include_subfolders: input["direct_only"] != true,
        limit: input["limit"].as_u64().unwrap_or(20) as usize,
        offset: input["offset"].as_u64().unwrap_or(0) as usize,
        descending: input["descending"] == true,
        ..Default::default()
    };
    if !input["sort"].is_null() {
        req.order_by = serde_json::from_value(input["sort"].clone())?
    }
    if !input["scope"].is_null() {
        req.scope = serde_json::from_value(input["scope"].clone())?
    }
    ensure!(
        input["cursor"].is_null() || req.offset == 0,
        "INVALID_INPUT: choose cursor or offset"
    );
    Ok(req)
}

fn direct(input: &Value) -> Result<Vec<Value>> {
    ensure!(
        input["query"].is_null() != input["queries"].is_null(),
        "INVALID_INPUT: supply query or queries"
    );
    let mut rows = if let Some(words) = input["query"].as_array() {
        words
            .iter()
            .map(|w| json!({"text":w,"kind":"main"}))
            .collect()
    } else {
        input["queries"].as_array().unwrap().clone()
    };
    ensure!(
        rows.len() <= MAX_AI_QUERIES,
        "INVALID_INPUT: at most 12 queries"
    );
    let mut seen = HashSet::new();
    for q in &mut rows {
        let text = string(q, "text")?;
        validate_ai_query(text)?;
        let layer = q["layer"].as_str().unwrap_or_default();
        ensure!(
            layer.chars().count() <= 40 && (q["kind"] != "layer" || !layer.trim().is_empty()),
            "INVALID_INPUT: invalid layer"
        );
        if q["kind"].is_null() {
            q["kind"] = json!("main")
        }
    }
    rows.retain(|q| {
        seen.insert((
            audiolib_ai::verify::ai_query_key(q["text"].as_str().unwrap()),
            q["kind"].clone(),
            q["layer"].clone(),
        ))
    });
    Ok(rows)
}

// Native directory cursors are deliberately scoped to one provider session.
// Between CLI invocations, read one overlapping row and validate its identity
// against the same source, search, snapshot and position before advancing.
fn continuation(
    lib: &Library,
    request: &SearchRequest,
    offset: usize,
    anchor: &AudioFile,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut identity = request.clone();
    identity.offset = offset;
    let payload = serde_json::to_vec(&(
        identity,
        lib.state.as_ref().map(|s| s.revision),
        audiolib_ipc::asset_ref(&lib.key, anchor),
    ))?;
    Ok(format!("alpage1.{offset}.{:x}", Sha256::digest(payload)))
}

fn position(cursor: &str) -> Result<usize> {
    let (offset, digest) = cursor
        .strip_prefix("alpage1.")
        .and_then(|s| s.split_once('.'))
        .context("INVALID_INPUT: invalid cursor")?;
    ensure!(
        digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()),
        "INVALID_INPUT: invalid cursor"
    );
    offset
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0 && *n <= i64::MAX as usize)
        .context("INVALID_INPUT: invalid cursor position")
}

pub(super) fn catalog(lib: &Library, input: &Value, cancel: &Arc<AtomicBool>) -> Result<Value> {
    let mut search = base(input)?;
    search.query = input["query"].as_str().unwrap_or_default().to_owned();
    if !input["scope"].is_null() && matches!(search.scope, SearchScope::All | SearchScope::Path) {
        ensure!(
            lib.db.path_search_ready()?,
            "INVALID_INPUT: directory index unavailable for this scope"
        );
    }
    let request = audiolib_core::catalog::CatalogQuery {
        search,
        depth: input["depth"].as_u64().map(|d| d as u32),
        path: input["path"].as_str().map(str::to_owned),
        album_name: input["album_name"].as_str().map(str::to_owned),
        album_kind: serde_json::from_value(input["album_kind"].clone())?,
    };
    request
        .validate()
        .context("INVALID_INPUT: invalid index filters")?;
    let rev = lib.db.search_revision()?;
    let page = lib.db.catalog(&request, cancel.clone())?;
    let ratings = lib.db.ratings()?;
    ensure!(
        rev == lib.db.search_revision()?,
        "SOURCE_CHANGED: repeat index"
    );
    let mut template = input.clone();
    let fields = template.as_object_mut().unwrap();
    for key in [
        "path",
        "album_name",
        "album_kind",
        "depth",
        "limit",
        "offset",
        "query",
    ] {
        fields.remove(key);
    }
    if let Some(filters) = template.get_mut("filters").and_then(Value::as_object_mut) {
        filters.remove("album_id");
    }
    if !request.search.query.is_empty() {
        template["query"] = json!([request.search.query]);
    }
    let mut groups = Vec::new();
    for hit in page.groups {
        let mut row = serde_json::to_value(&hit)?;
        row["album_rating"] = json!(ratings.score(Kind::Album, hit.album_id));
        row["folder_rating"] = json!(ratings.score(Kind::Folder, hit.folder_id));
        let mut args = template.clone();
        args["album_id"] = json!(hit.album_id);
        args["folder"] = json!(hit.folder_id);
        args["direct_only"] = json!(hit.direct_only);
        row["search"] = args;
        groups.push(row);
    }
    let next = request.search.offset as u64 + groups.len() as u64;
    Ok(
        json!({"source_key":lib.key,"snapshot_revision":lib.state.as_ref().map(|s|s.revision),
        "total_groups":page.total_groups,"total_matches":page.total_matches,"returned_count":groups.len(),
        "next_offset":(next < page.total_groups).then_some(next),"groups":groups}),
    )
}

pub(super) fn search(
    lib: &Library,
    input: &Value,
    generate: bool,
    cancel: &Arc<AtomicBool>,
) -> Result<Value> {
    let mut request = base(input)?;
    // Reject invalid filters before any configured model request or accounting.
    request.validate()?;
    if let Some(intent) = input["intent"].as_str() {
        validate_intent(intent)?;
    }
    // An implicit All uses the provider's main-field fallback on older libraries.
    // Keep the readiness guarantee for callers requesting an explicit scope.
    if !input["scope"].is_null() && matches!(request.scope, SearchScope::All | SearchScope::Path) {
        ensure!(
            lib.db.path_search_ready()?,
            "INVALID_INPUT: directory index unavailable for this scope"
        );
    }
    let mut plan = None;
    let queries = if generate {
        let mut generated = suggest(&lib.cfg, input, cancel)?;
        audiolib_ai::verify::verify_plan(
            &lib.db,
            &request,
            cancel,
            &mut generated,
            input["layers"] == true,
            || cancel.load(Ordering::Acquire),
        )?;
        let rows = generated.queries.iter().map(|q| json!(q)).collect();
        plan = Some(generated);
        rows
    } else {
        direct(input)?
    };
    ensure!(
        queries.len() == 1 || input["cursor"].is_null(),
        "INVALID_INPUT: continue one group per cursor"
    );
    let rev = lib.db.search_revision()?;
    let ratings = lib.db.ratings()?;
    let mut groups = Vec::new();
    let mut ranked = Vec::new();
    let mut matched: HashMap<i64, Vec<usize>> = HashMap::new();
    for (index, q) in queries.iter().enumerate() {
        request.query = string(q, "text")?.to_owned();
        request.validate()?;
        ensure!(
            !request.needs_more_search_text(),
            "INVALID_INPUT: more search text required"
        );
        let cursor = input["cursor"].as_str();
        let mut read = request.clone();
        let mut offset = read.offset;
        if let Some(token) = cursor {
            offset = position(token)?;
            read.offset = offset - 1;
            read.limit += 1;
        }
        let mut page = lib.db.search_cancellable(&read, cancel.clone())?;
        if let Some(token) = cursor {
            let anchor = page
                .results
                .first()
                .context("STALE_CURSOR: restart this query")?;
            ensure!(
                continuation(lib, &request, offset, anchor)? == token,
                "STALE_CURSOR: query or source changed"
            );
            page.results.remove(0);
        }
        let next = offset.saturating_add(page.results.len());
        let more = page.next_cursor.is_some() || page.total_count > next as u64;
        let next_cursor = if more {
            page.results
                .last()
                .map(|last| continuation(lib, &request, next, last))
                .transpose()?
        } else {
            None
        };
        let mut refs = Vec::new();
        for f in &page.results {
            matched.entry(f.id).or_default().push(index);
            refs.push(audiolib_ipc::asset_ref(&lib.key, f));
        }
        groups.push(json!({"query":q,"asset_refs":refs,"total_count":page.total_count,"total_count_exact":page.total_count_exact,
            "returned_count":page.results.len(),"next_cursor":next_cursor,"offset":offset,
            "count_scope":"query"}));
        ranked.push(page.results);
    }
    ensure!(
        rev == lib.db.search_revision()?,
        "SOURCE_CHANGED: repeat search"
    );
    let mut results = Vec::new();
    'rows: for rank in 0..request.limit {
        for group in &ranked {
            if let Some(file) = group.get(rank)
                && let Some(indices) = matched.remove(&file.id)
            {
                results.push(json!({"asset_ref":audiolib_ipc::asset_ref(&lib.key,file),"id":file.id,
                    "folder_id":file.folder_id,"album_id":file.album_id,
                    "folder_rating":file.folder_id.and_then(|id|ratings.score(Kind::Folder,id)),
                    "album_rating":file.album_id.and_then(|id|ratings.score(Kind::Album,id)),
                    "filename":file.filename,"duration":file.duration,"sample_rate":file.sample_rate,
                    "bit_depth":file.bit_depth,"channels":file.channels,"bytes":file.file_size,"missing":file.missing,
                    "favorite":file.favorite,"matched_queries":indices}));
                if results.len() >= request.limit {
                    break 'rows;
                }
            }
        }
    }
    Ok(
        json!({"source_key":lib.key,"intent":input["intent"],"snapshot_revision":lib.state.as_ref().map(|s|s.revision),
        "plan":plan,"groups":groups,"returned_count":results.len(),"results":results,"truncated_merge":!matched.is_empty()}),
    )
}
