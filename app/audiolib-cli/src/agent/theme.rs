// app/audiolib-cli/src/agent/theme.rs
//! Agent access to library-owned design themes. Never trust raw record IDs.
use super::*;
use audiolib_core::{FileVisibility, SearchFilters, design_theme::*};

pub(super) fn run(
    lib: &Library,
    input: &Value,
    limit: usize,
    offset: usize,
    cancel: &Arc<AtomicBool>,
) -> Result<Value> {
    let action = string(input, "action")?;
    if action == "list" {
        return Ok(json!({"themes":lib.db.design_themes(None)?}));
    }
    let id = if action == "create" {
        uuid::Uuid::new_v4().to_string()
    } else {
        string(input, "id")?.to_owned()
    };
    if action == "show" {
        let theme = lib
            .db
            .design_themes(None)?
            .into_iter()
            .find(|t| t.id == id)
            .context("Design theme not found")?;
        let request = SearchRequest {
            filters: SearchFilters {
                design_theme_id: Some(id),
                visibility: FileVisibility::All,
                ..Default::default()
            },
            limit,
            offset,
            ..Default::default()
        };
        let page = lib.db.search_cancellable(&request, cancel.clone())?;
        let items=page.results.iter().map(|f|json!({"asset_ref":audiolib_ipc::asset_ref(&lib.key,f),"filename":f.filename,"duration":f.duration,"tags":f.tags,"sample_rate":f.sample_rate,"bit_depth":f.bit_depth,"channels":f.channels,"missing":f.missing})).collect::<Vec<_>>();
        let next = offset.saturating_add(items.len());
        return Ok(
            json!({"theme":theme,"items":items,"total_count":page.total_count,"offset":offset,"next_offset":((next as u64)<page.total_count).then_some(next)}),
        );
    }
    let refs: Vec<String> =
        serde_json::from_value(input.get("refs").cloned().unwrap_or_else(|| json!([])))?;
    let ids = refs
        .iter()
        .map(|r| lib.record(r).map(|f| f.id))
        .collect::<Result<Vec<_>>>()?;
    let change = match action {
        "create" => ThemeChange::Create {
            id,
            name: string(input, "name")?.to_owned(),
        },
        "rename" => ThemeChange::Rename {
            id,
            name: string(input, "name")?.to_owned(),
        },
        "delete" => ThemeChange::Delete { id },
        "add" => ThemeChange::Add {
            target: ThemeTarget {
                id,
                create_name: None,
            },
            ids,
        },
        "remove" => ThemeChange::Remove { id, ids },
        _ => bail!("INVALID_INPUT: invalid theme action"),
    };
    change.validate().context("INVALID_INPUT: invalid theme")?;
    let Ok(_guard) = super::super::require_closed_desktop(&lib.cfg.paths.settings) else {
        let reply = desktop(
            json!({"command":"agent","action":"theme","source_key":lib.key,"request":change,"refs":refs}),
        )?;
        return source::wait_job(reply, cancel);
    };
    if let Some(state) = &lib.state {
        let client = lib.client()?;
        let cache = audiolib_remote::RemoteCache::new(&lib.cfg.data_root());
        let writer = audiolib_remote::RemoteWriter::new(
            client.clone(),
            cache.clone(),
            state.library_id.clone(),
        );
        let result = writer.change_theme(&lib.db, &change).map(|o| {
            (
                "theme",
                json!(o.value),
                o.revision_before,
                o.revision,
                o.cache,
            )
        });
        return super::super::remote_write_reply(&client, &cache, result);
    }
    let provider = super::super::open_provider(&lib.cfg, &Some(lib.cfg.paths.database.clone()))?;
    for (id, r) in change.ids().iter().zip(refs) {
        ensure!(
            audiolib_ipc::asset_ref(&lib.key, &provider.get_audio(*id)?) == r,
            "STALE_ASSET: changed before theme edit"
        );
    }
    Ok(json!(provider.change_theme(&change)?))
}
