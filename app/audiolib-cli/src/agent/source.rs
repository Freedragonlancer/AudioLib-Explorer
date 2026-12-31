// app/audiolib-cli/src/agent/source.rs
//! Source selection is scoped to a single invocation, never persisted.
use super::*;
use audiolib_core::{BatchMetadataRequest, MetadataPatch, TagEditMode};
use audiolib_remote::{CacheState, RemoteCache, RemoteClient};

pub(super) fn select(input: &Value, database: &Option<PathBuf>) -> Result<AppConfig> {
    let mut cfg = AppConfig::load_for_agent()?;
    if let Some(path) = database {
        cfg.paths.database = path.clone();
        cfg.data_source.set_active(&ActiveSource::Local)?;
    } else if let Some(source) = input["source"].as_str() {
        if let Some(id) = source.strip_prefix("local:") {
            cfg.select_local_library(id)?;
            cfg.data_source.set_active(&ActiveSource::Local)?;
        } else if let Some(id) = source.strip_prefix("server:") {
            cfg.data_source
                .set_active(&ActiveSource::Profile(id.into()))?;
        } else {
            bail!("INVALID_INPUT: choose a source returned by libraries")
        }
    }
    Ok(cfg)
}
// Load legacy bindings against the committed settings first. Switching a profile
// only changes which validated credential is mirrored into this request.
fn credentials(cfg: &AppConfig) -> Result<audiolib_remote::RemoteSecrets> {
    let saved = AppConfig::load_for_agent()?;
    ensure!(
        saved.data_source.profiles == cfg.data_source.profiles,
        "SOURCE_CHANGED: server configuration changed"
    );
    let mut secrets =
        audiolib_remote::load_profile_secrets(&saved.data_root(), &saved.data_source)?;
    secrets.mirror(&cfg.data_source);
    Ok(secrets)
}
pub(super) fn remote_command(
    cfg: &AppConfig,
    command: &super::super::RemoteCommand,
) -> Result<Value> {
    super::super::remote_with_secrets(cfg, command, credentials(cfg)?)
}
fn snapshot(cfg: &AppConfig) -> Option<CacheState> {
    let cache = RemoteCache::new(&cfg.data_root());
    let profile = cfg.data_source.active_profile()?;
    let state = match profile.library_id.as_deref() {
        Some(id) => cache.state(id)?,
        None => cache.active()?,
    };
    audiolib_remote::same_api_endpoint(&state.server_url, &profile.server_url).then_some(state)
}

pub(super) fn libraries(cfg: &AppConfig) -> Value {
    let local = cfg.data_source.mode == DataSourceMode::Local;
    let mut rows = Vec::new();
    for item in &cfg.data_source.local_libraries {
        rows.push(json!({"source":format!("local:{}",item.id),"name":item.name,
            "active":local && cfg.paths.database==item.database,"available":item.database.is_file()}));
    }
    for item in &cfg.data_source.profiles {
        let mut target = cfg.clone();
        if target
            .data_source
            .set_active(&ActiveSource::Profile(item.id.clone()))
            .is_err()
        {
            continue;
        }
        let cache = snapshot(&target);
        rows.push(
            json!({"source":format!("server:{}",item.id),"name":item.name,
            "active":!local && cfg.data_source.active.as_ref()==Some(&item.id),
            "available":cache.is_some(),"revision":cache.map(|x|x.revision)}),
        );
    }
    json!(rows)
}

pub(super) struct Library {
    pub cfg: AppConfig,
    pub db: SqliteProvider,
    pub key: String,
    pub state: Option<CacheState>,
}

impl Library {
    pub fn open(cfg: AppConfig) -> Result<Self> {
        let state = if cfg.data_source.mode == DataSourceMode::Server {
            Some(snapshot(&cfg).context("SNAPSHOT_REQUIRED: sync the selected server first")?)
        } else {
            None
        };
        let path = state
            .as_ref()
            .map(|s| RemoteCache::new(&cfg.data_root()).database_path(s))
            .unwrap_or_else(|| cfg.paths.database.clone());
        ensure!(
            path.is_file(),
            "LIBRARY_UNAVAILABLE: select an existing library"
        );
        let db = SqliteProvider::open_read_only(&path)
            .context("LIBRARY_UNAVAILABLE: existing library failed validation")?;
        let key = audiolib_ipc::source_key(&cfg, state.as_ref().map(|s| s.library_id.as_str()))?;
        Ok(Self {
            cfg,
            db,
            key,
            state,
        })
    }
    pub fn record(&self, reference: &str) -> Result<AudioFile> {
        let file = self
            .db
            .get_audio(audiolib_ipc::asset_id(reference)?)
            .context("STALE_ASSET: record unavailable")?;
        ensure!(
            audiolib_ipc::asset_ref(&self.key, &file) == reference,
            "STALE_ASSET: search this source again"
        );
        Ok(file)
    }
    pub fn client(&self) -> Result<RemoteClient> {
        let state = self.state.as_ref().context("Expected server source")?;
        let settings = &self.cfg.data_source;
        let bound = credentials(&self.cfg)?;
        let client = RemoteClient::new(&settings.server_url, &bound.token)?;
        ensure!(
            client.library()?.library_id == state.library_id,
            "SOURCE_CHANGED: sync again"
        );
        Ok(client.with_library_id(&state.library_id)?)
    }
    pub fn history(&self, scans: bool, limit: usize, offset: usize) -> Result<Value> {
        if scans {
            if self.state.is_some() {
                return Ok(json!(self.client()?.scan_history(limit, offset)?));
            }
            return Ok(json!(self.db.scan_history(limit, offset)?));
        }
        use audiolib_db::local_play_history::{LocalPlayHistory, local_library_id};
        let scope = match self.state.as_ref() {
            Some(s) => format!("server-{}", s.library_id),
            None => local_library_id(&self.cfg.paths.database)?,
        };
        Ok(json!(LocalPlayHistory::existing_page(
            &self.cfg.data_root(),
            &scope,
            limit,
            offset
        )?))
    }
    pub fn edit(&self, input: &Value) -> Result<Value> {
        let refs = input["refs"]
            .as_array()
            .context("INVALID_INPUT: refs required")?;
        let patch = MetadataPatch {
            favorite: input["favorite"].as_bool(),
            tags: input["tags"].as_str().map(String::from),
            color: input["color"].as_str().map(String::from),
            notes: input["notes"].as_str().map(String::from),
        };
        let tag_mode = match input["tag_mode"].as_str() {
            Some("replace") => TagEditMode::Replace,
            Some("remove") => TagEditMode::Remove,
            _ => TagEditMode::Append,
        };
        let preview = input["dry_run"] == true;
        let mut before = Vec::new();
        let mut ids = Vec::with_capacity(refs.len());
        for reference in refs {
            let file = self.record(reference.as_str().context("INVALID_INPUT: invalid ref")?)?;
            ids.push(file.id);
            if preview {
                let mut row = json!({"asset_ref":reference});
                // Include only the annotations affected by this patch.
                if patch.tags.is_some() {
                    row["tags"] = json!(file.tags);
                }
                if patch.color.is_some() {
                    row["color"] = json!(file.color);
                }
                if patch.notes.is_some() {
                    row["notes"] = json!(file.notes);
                }
                if patch.favorite.is_some() {
                    row["favorite"] = json!(file.favorite);
                }
                before.push(row);
            }
        }
        let request = BatchMetadataRequest {
            ids,
            patch,
            tag_mode,
        };
        request.validate()?;
        let revision = self.state.as_ref().map(|state| state.revision);
        if let Some(expected) = input["expected_revision"].as_u64() {
            ensure!(
                revision.is_some(),
                "INVALID_INPUT: expected_revision is for server snapshots"
            );
            ensure!(
                revision == Some(expected),
                "CONFLICT: refresh the snapshot and review changes"
            );
        }
        if preview {
            return Ok(
                json!({"dry_run":true,"source_key":self.key,"snapshot_revision":revision,"before":before,"patch":request.patch,"tag_mode":request.tag_mode}),
            );
        }
        ensure!(
            revision.is_none() || input.get("expected_revision").is_some(),
            "INVALID_INPUT: remote edits require expected_revision from the reviewed search, info or dry_run"
        );
        let Ok(_guard) = super::super::require_closed_desktop(&self.cfg.paths.settings) else {
            let reply = desktop(
                json!({"command":"agent","action":if revision.is_some() {"edit_at"}else{"edit"},"expected_revision":revision,"source_key":self.key,"refs":refs,"request":request}),
            )?;
            return wait_job(reply, &AtomicBool::new(false));
        };
        if let Some(state) = &self.state {
            let client = self.client()?;
            let cache = RemoteCache::new(&self.cfg.data_root());
            let writer = audiolib_remote::RemoteWriter::new(
                client.clone(),
                cache.clone(),
                state.library_id.clone(),
            );
            let result = writer
                .conditional_batch(&self.db, &request, state.revision)
                .map(|o| {
                    (
                        "batch",
                        json!({"report":o.value.0}),
                        o.revision_before,
                        o.revision,
                        o.cache,
                    )
                });
            return super::super::remote_write_reply(&client, &cache, result);
        }
        let provider =
            super::super::open_provider(&self.cfg, &Some(self.cfg.paths.database.clone()))?;
        for (id, r) in request.ids.iter().zip(refs) {
            ensure!(
                audiolib_ipc::asset_ref(&self.key, &provider.get_audio(*id)?) == *r,
                "STALE_ASSET: changed before edit"
            );
        }
        Ok(json!(provider.update_metadata_batch(&request)?))
    }
}
pub(super) fn wait_job(reply: Value, cancel: &AtomicBool) -> Result<Value> {
    let id = string(&reply, "job_id")?;
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = desktop(json!({"command":"agent","action":"cancel","job_id":id}));
            bail!("CANCELLED: check job {id} before retrying")
        }
        ensure!(
            start.elapsed().as_secs() < 630,
            "BUSY: check job {id} before retrying"
        );
        std::thread::sleep(std::time::Duration::from_millis(120));
        let state = desktop(json!({"command":"agent","action":"job","job_id":id}))
            .with_context(|| format!("Check desktop job {id} before retrying"))?;
        match state["status"].as_str() {
            Some("running") => continue,
            Some("done") => return Ok(state["result"].clone()),
            _ => bail!(
                "{}",
                state["error"].as_str().unwrap_or("Desktop job failed")
            ),
        }
    }
}
