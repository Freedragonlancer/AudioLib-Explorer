// app/audiolib-desktop/src/agent_control.rs
//! Bounded desktop actions. IPC workers do I/O and the Slint event loop owns UI changes.
use super::*;
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Clone)]
struct Job {
    id: String,
    cancel: Option<Arc<AtomicBool>>,
    reply: Arc<Mutex<Value>>,
}
impl Job {
    fn finish(&self, result: Result<Value, String>) {
        *self.reply.lock().unwrap() = match result {
            Ok(data) => json!({"status":"done","result":data}),
            Err(error) => json!({"status":"failed","error":error}),
        };
    }
    fn accepted(&self) -> Value {
        json!({"job_id":self.id,"status":"running"})
    }
}
#[derive(Default)]
pub(super) struct Jobs(Mutex<VecDeque<Job>>);
impl Jobs {
    fn start(&self, cancel: Option<Arc<AtomicBool>>) -> Result<Job, String> {
        let mut jobs = self.0.lock().unwrap();
        if jobs
            .iter()
            .any(|job| job.reply.lock().unwrap()["status"] == "running")
        {
            return Err("BUSY: desktop agent job still running".into());
        }
        if jobs.len() >= 16 {
            jobs.pop_front();
        }
        let job = Job {
            id: format!(
                "{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
            ),
            reply: Arc::new(Mutex::new(json!({"status":"running"}))),
            cancel,
        };
        jobs.push_back(job.clone());
        Ok(job)
    }
    fn inspect(&self, id: &Value, cancel: bool) -> Result<Value, String> {
        let jobs = self.0.lock().unwrap();
        let job = jobs
            .iter()
            .find(|job| id == &job.id)
            .ok_or("Unknown or expired job")?;
        let reply = job.reply.lock().unwrap();
        if cancel && reply["status"] == "running" {
            job.cancel
                .as_ref()
                .ok_or("A requested Metadata write cannot be cancelled")?
                .store(true, Ordering::Release);
        }
        Ok(reply.clone())
    }
}

/// Revalidate after the shared write/scan drain barrier and acknowledge actual completion.
pub(super) struct Receipt {
    job: Job,
    key: String,
    refs: Vec<String>,
    pub(super) expected_revision: Option<u64>,
}
impl Receipt {
    pub(super) fn validate(&self, provider: &SqliteProvider, ids: &[i64]) -> Result<(), String> {
        if ids.len() != self.refs.len() {
            return Err("Invalid edit selection".into());
        }
        for (id, reference) in ids.iter().zip(&self.refs) {
            verify(provider, &self.key, reference, *id)?;
        }
        Ok(())
    }
    pub(super) fn finish(&self, result: &Result<String, String>) {
        self.job.finish(
            result
                .as_ref()
                .map(|data| {
                    serde_json::from_str(data).unwrap_or_else(|_| json!({"committed":true}))
                })
                .map_err(Clone::clone),
        );
    }
}
impl Drop for Receipt {
    fn drop(&mut self) {
        let mut reply = self.job.reply.lock().unwrap();
        if reply["status"] == "running" {
            *reply = json!({"status":"failed","error":"BUSY: edit not admitted"});
        }
    }
}
fn verify(
    provider: &SqliteProvider,
    key: &str,
    reference: &str,
    id: i64,
) -> Result<AudioFile, String> {
    let file = provider
        .get_audio(id)
        .map_err(|_| "STALE_ASSET: missing record")?;
    if audiolib_ipc::asset_ref(key, &file) != reference {
        return Err("STALE_ASSET: different record".into());
    }
    Ok(file)
}
impl Controller {
    pub(super) fn agent_request(self: &Arc<Self>, value: Value) -> Result<Value, String> {
        let action = value["action"]
            .as_str()
            .ok_or("Missing desktop action")?
            .to_string();
        match action.as_str() {
            "job" | "cancel" => {
                return self
                    .agent_jobs
                    .inspect(&value["job_id"], action == "cancel");
            }
            "status" => {
                return Ok(
                    json!({"api_version":1,"ready":self.available(),"playback":self.audio.status()}),
                );
            }
            _ => {}
        }
        if !self.available() || self.search_v2_ux.lock().unwrap().declined {
            return Err("BUSY: desktop unavailable".into());
        }
        if action == "generate" {
            let intent = value["intent"]
                .as_str()
                .ok_or("Missing description")?
                .to_owned();
            audiolib_core::ai_search::validate_intent(&intent).map_err(|e| e.to_string())?;
            let layers = value["layers"] == true;
            let cancel = Arc::new(AtomicBool::new(false));
            let job = self.agent_jobs.start(Some(cancel.clone()))?;
            let response = job.accepted();
            let c = self.clone();
            std::thread::spawn(move || {
                let result = survive_panic(
                    || {
                        c.generate_for_agent(&intent, layers, cancel)
                            .map(|plan| json!(plan))
                    },
                    || "AI generation interrupted".to_owned(),
                );
                job.finish(result);
            });
            return Ok(response);
        }
        let source_gen = self.source_generation.load(Ordering::Acquire);
        let library_gen = self.library_generation.load(Ordering::Acquire);
        let selected_gen = self.selection_generation.load(Ordering::Acquire);
        let search_gen = self.search_generation.load(Ordering::Acquire);
        let provider = self.provider();
        let cfg = self.config.lock().unwrap().clone();
        let server = if self.remote_read_only() {
            Some(
                self.remote
                    .lock()
                    .unwrap()
                    .state
                    .as_ref()
                    .ok_or("Server snapshot unavailable")?
                    .library_id
                    .clone(),
            )
        } else {
            None
        };
        let key = audiolib_ipc::source_key(&cfg, server.as_deref()).map_err(|e| e.to_string())?;
        let c = self.clone();
        let current = move || {
            c.available()
                && c.source_generation.load(Ordering::Acquire) == source_gen
                && c.library_generation.load(Ordering::Acquire) == library_gen
                && Arc::ptr_eq(&provider, &c.provider())
        };
        if action == "context"
            && let Some(ui) = self.ui.upgrade()
        {
            return self.desktop_context(&ui, &key, selected_gen, current());
        }
        if action != "context" && value["source_key"] != key {
            return Err("SOURCE_CHANGED: desktop is using a different library".into());
        }
        let selected = if matches!(action.as_str(), "select" | "play") {
            let reference = value["asset_ref"].as_str().ok_or("Missing asset_ref")?;
            let id = audiolib_ipc::asset_id(reference).map_err(|e| e.to_string())?;
            let file = verify(&self.provider(), &key, reference, id)?;
            if file.missing {
                return Err("STALE_ASSET: missing file".into());
            }
            if server.is_none() {
                audiolib_core::validate_audio_path(
                    Path::new(&file.file_path),
                    &cfg.allowed_scan_roots,
                )
                .map_err(|e| e.to_string())?;
            }
            Some(id)
        } else {
            None
        };
        let c = self.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let deadline = Instant::now() + Duration::from_secs(3);
        let queued = try_post(self.ui.clone(), move |ui| {
            let result = (|| -> Result<Value, String> {
                if !current()
                    || Instant::now() > deadline
                    || c.selection_generation.load(Ordering::Acquire) != selected_gen
                    || c.search_generation.load(Ordering::Acquire) != search_gen
                {
                    return Err("SOURCE_CHANGED: desktop interaction superseded".into());
                }
                if let Some(id) = selected {
                    if ui.get_background_blocked() {
                        return Err("BUSY: finish current desktop action".into());
                    }
                    let generation = c
                        .leave_match_tab_guarded(&ui, Some(selected_gen))
                        .ok_or("BUSY: desktop selection changed or blocked")?;
                    c.select_id_guarded(id, (action == "play").into(), Some(generation));
                    if c.selection_generation.load(Ordering::Acquire) == generation {
                        return Err("BUSY: selection not admitted".into());
                    }
                    return Ok(json!({"accepted":true,"id":id,"action":action}));
                }
                match action.as_str() {
                    "context" => c.desktop_context(&ui, &key, selected_gen, current()),
                    "timbre" => {
                        let query: audiolib_core::timbre::Query =
                            serde_json::from_value(value["request"].clone())
                                .map_err(|_| "Invalid audio reference")?;
                        query.validate().map_err(|e| e.to_string())?;
                        if !query.refs.is_empty() || query.features.is_empty() {
                            return Err("Expected audio features".into());
                        }
                        c.timbre_import(&ui, query.features)?;
                        Ok(json!({"accepted":true,"action":"timbre"}))
                    }
                    "show" => {
                        if ui.get_background_blocked() {
                            return Err("BUSY: finish current desktop action".into());
                        }
                        let queries: Vec<String> = serde_json::from_value(value["query"].clone())
                            .map_err(|_| "Invalid queries")?;
                        let ids = c.open_ai_queries(&ui, &queries);
                        if ids.is_empty() {
                            return Err("BUSY: check queries and available search tasks".into());
                        }
                        Ok(json!({"task_ids":ids}))
                    }
                    "rate" => {
                        use audiolib_core::ratings::Change;
                        let change: Change = serde_json::from_value(value["request"].clone())
                            .map_err(|_| "Invalid rating request")?;
                        change.validate().map_err(|e| e.to_string())?;
                        if ui.get_scanning() {
                            return Err("BUSY: scan in progress".into());
                        }
                        let job = c.agent_jobs.start(None)?;
                        let response = job.accepted();
                        c.run_with_receipt(
                            LibraryOperation::Rate(change),
                            Some(Receipt {
                                job,
                                key,
                                refs: Vec::new(),
                                expected_revision: None,
                            }),
                        );
                        Ok(response)
                    }
                    "theme" => {
                        use audiolib_core::design_theme::ThemeChange;
                        let change: ThemeChange = serde_json::from_value(value["request"].clone())
                            .map_err(|_| "Invalid theme change")?;
                        change.validate().map_err(|e| e.to_string())?;
                        let refs: Vec<String> = serde_json::from_value(value["refs"].clone())
                            .map_err(|_| "Invalid references")?;
                        if refs.len() > 100
                            || refs.len() != change.ids().len()
                            || matches!(
                                change,
                                ThemeChange::AddSearch { .. }
                                    | ThemeChange::Add {
                                        target: audiolib_core::design_theme::ThemeTarget {
                                            create_name: Some(_),
                                            ..
                                        },
                                        ..
                                    }
                            )
                        {
                            return Err("Invalid theme selection".into());
                        }
                        let job = c.agent_jobs.start(None)?;
                        let response = job.accepted();
                        c.run_with_receipt(
                            LibraryOperation::Theme(change),
                            Some(Receipt {
                                job,
                                key,
                                refs,
                                expected_revision: None,
                            }),
                        );
                        Ok(response)
                    }
                    "edit" | "edit_at" => {
                        let expected_revision = value["expected_revision"].as_u64();
                        if server.is_some() != (action == "edit_at")
                            || server.is_some() != expected_revision.is_some()
                        {
                            return Err(
                                "INVALID_INPUT: remote Agent edits require a snapshot revision"
                                    .into(),
                            );
                        }
                        let request: BatchMetadataRequest =
                            serde_json::from_value(value["request"].clone())
                                .map_err(|_| "Invalid edit")?;
                        request.validate().map_err(|e| e.to_string())?;
                        let refs: Vec<String> = serde_json::from_value(value["refs"].clone())
                            .map_err(|_| "Invalid references")?;
                        if refs.len() > 100 || refs.len() != request.ids.len() {
                            return Err("Invalid selection size".into());
                        }
                        let job = c.agent_jobs.start(None)?;
                        let response = job.accepted();
                        c.run_with_receipt(
                            LibraryOperation::Batch(request),
                            Some(Receipt {
                                job,
                                key,
                                refs,
                                expected_revision,
                            }),
                        );
                        Ok(response)
                    }
                    _ => Err("Unknown action".into()),
                }
            })();
            let _ = tx.send(result);
        });
        if !queued {
            return Err("DESKTOP_UNAVAILABLE".into());
        }
        rx.recv_timeout(Duration::from_secs(4))
            .map_err(|_| "BUSY: desktop action timeout".to_string())?
    }

    // Read the foreground view and the inspector together on the event loop.
    fn desktop_context(
        &self,
        ui: &AppWindow,
        key: &str,
        generation: u64,
        current: bool,
    ) -> Result<Value, String> {
        let file = self.selected.lock().unwrap().clone();
        let selection = self.agent_selection(key);
        let request = self.request.lock().unwrap().clone();
        let view = if ui.get_timbre_visible() {
            "similarity"
        } else if ui.get_ai_visible() {
            "ai"
        } else {
            "text"
        };
        let similarity = ui.get_timbre_visible().then(|| self.match_context(ui));
        if !current || generation != self.selection_generation.load(Ordering::Acquire) {
            return Err("SOURCE_CHANGED".into());
        }
        Ok(
            json!({"source_key":key,"active_view":view,"similarity":similarity,
            "request":request,"selection":selection,
            "selected":file.map(|f|json!({"asset_ref":audiolib_ipc::asset_ref(key,&f),"filename":f.filename,"id":f.id}))}),
        )
    }
}
