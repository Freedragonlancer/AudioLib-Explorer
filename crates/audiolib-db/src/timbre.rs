// crates/audiolib-db/src/timbre.rs
//! A rebuildable acoustic index, separate from the schema 8/9 business database and snapshots.
mod assist;
pub use assist::{clips, scanned_folder};
mod codec;
mod pipeline;
use audiolib_core::similarity::Scope;
mod constellation;
mod coverage;
mod ranking;
mod search;
mod store;
mod style;
use crate::{SqliteProvider, db_error};
use audiolib_core::{
    DataProvider, Error, Result,
    timbre::{self, Action, Progress, Range, Source},
};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

/// Identity guard shared by a server and its read-only snapshot. Annotation changes do not affect it.
pub fn stamp(s: &Source) -> String {
    let mut hash = Sha256::new();
    hash.update(s.id.to_le_bytes());
    hash.update(s.size.to_le_bytes());
    hash.update(s.mtime.unwrap_or(i64::MIN).to_le_bytes());
    hash.update(s.rate.to_le_bytes());
    hash.update(s.channels.to_le_bytes());
    hash.update(s.path.as_bytes());
    format!("{:x}", hash.finalize())
}
/// Open a library source after resolving its real path against the configured roots.
pub fn local_file(source: &Source, roots: &[PathBuf]) -> Result<File> {
    let path = audiolib_core::validate_audio_path(Path::new(&source.path), roots)?;
    let file = File::open(path)?;
    version(&file, source)?;
    Ok(file)
}
fn version(file: &File, source: &Source) -> Result<i64> {
    let meta = file.metadata()?;
    let m = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|t| i64::try_from(t.as_nanos()).ok())
        .unwrap_or(i64::MIN);
    if !meta.is_file() || meta.len() != source.size || source.mtime.is_some_and(|t| t != m) {
        return Err(Error::Validation(
            "Audio changed; rescan before indexing".into(),
        ));
    }
    Ok(m)
}
#[derive(Default)]
struct Plan {
    roots: Vec<PathBuf>,
    scope: Scope,
    additional: Vec<Scope>,
}

struct Selection {
    job: String,
    ids: Arc<Vec<i64>>,
}

fn concurrency() -> usize {
    std::thread::available_parallelism()
        .map_or(2, usize::from)
        .clamp(1, 4)
}

/// Per-provider runtime. Clients using remote snapshots never open this store.
pub struct Index {
    path: PathBuf,
    owner: String,
    // Protected by the provider's timbre_index mutex. Inspecting an index may
    // populate its vector caches but must never count as explicit preparation.
    prepared: AtomicBool,
    progress: Mutex<Progress>,
    cancel: AtomicBool,
    paused: AtomicBool,
    rescan: AtomicBool,
    bank: Mutex<Option<(i64, Arc<Vec<search::Row>>)>>,
    style_bank: Mutex<Option<style::Bank>>,
    coverage: Mutex<Option<coverage::Cached>>,
    selection: Mutex<Option<Selection>>,
    handoff: Mutex<pipeline::Handoff>,
    clock: Mutex<Option<std::time::Instant>>,
}
impl SqliteProvider {
    /// Prepare/upgrade the local or authoritative server index lazily. The source database is untouched.
    pub fn timbre(&self, server_id: Option<&str>) -> Result<Arc<Index>> {
        self.open_timbre(server_id, true, true)?
            .ok_or_else(|| Error::Database("Audio index could not be opened".into()))
    }
    /// Readers never create a vector database. Building is a separate, explicit operation.
    pub fn existing_timbre(&self, server_id: Option<&str>) -> Result<Arc<Index>> {
        self.inspect_timbre(server_id)?.ok_or_else(|| {
            Error::Validation("Build DSP 384 first / 请先选择范围并建立 DSP 384".into())
        })
    }
    /// Upgrade an existing derived database on demand without starting analysis.
    pub fn migrate_timbre(&self, server_id: Option<&str>) -> Result<Option<Arc<Index>>> {
        self.open_timbre(server_id, false, true)
    }
    /// Inspect an existing index without initializing, migrating or invalidating features.
    pub fn inspect_timbre(&self, server_id: Option<&str>) -> Result<Option<Arc<Index>>> {
        self.open_timbre(server_id, false, false)
    }
    /// Stop the current provider's background indexer when its owner is going away.
    pub fn stop_timbre(&self) -> bool {
        if let Some(index) = self
            .timbre_index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            index.cancel_background();
            return index
                .progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .running;
        }
        false
    }
    fn open_timbre(
        &self,
        server_id: Option<&str>,
        create: bool,
        prepare: bool,
    ) -> Result<Option<Arc<Index>>> {
        let mut slot = self.timbre_index.lock().unwrap_or_else(|e| e.into_inner());
        let owner = format!(
            "{}:{}",
            server_id.unwrap_or("local"),
            self.album_namespace()
        );
        if let Some(index) = slot.as_ref().filter(|v| v.owner == owner) {
            if prepare && !index.prepared.load(Ordering::Acquire) {
                index.prepare_for_write()?;
            }
            return Ok(Some(index.clone()));
        }
        let suffix = format!(".{:x}.timbre.db", Sha256::digest(owner.as_bytes()));
        let mut name = self.path.as_os_str().to_owned();
        name.push(suffix);
        if !create && !Path::new(&name).try_exists()? {
            return Ok(None);
        }
        let index = Arc::new(Index {
            path: PathBuf::from(name),
            prepared: false.into(),
            owner,
            progress: Default::default(),
            cancel: false.into(),
            paused: false.into(),
            rescan: false.into(),
            bank: Default::default(),
            style_bank: Default::default(),
            coverage: Default::default(),
            selection: Default::default(),
            handoff: Default::default(),
            clock: Default::default(),
        });
        if prepare {
            index.prepare_for_write()?;
        } else {
            index.read_connection()?;
        }
        *slot = Some(index.clone());
        Ok(Some(index))
    }
}
impl Index {
    fn prepare_for_write(&self) -> Result<()> {
        self.prepare()?;
        if self.upgrade_style().is_err() {
            tracing::warn!("Style 128 upgrade deferred; DSP index remains available");
        }
        self.prepared.store(true, Ordering::Release);
        Ok(())
    }

    fn update_elapsed(&self, p: &mut Progress) {
        let mut since = self.clock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = since.take() {
            p.elapsed_ms = p
                .elapsed_ms
                .saturating_add(last.elapsed().as_millis() as u64);
        }
        if p.running && !p.paused {
            *since = Some(std::time::Instant::now());
        }
    }
    /// Pause, resume, cancel, or inspect the background job and persistent counts.
    pub fn control(&self, action: Action) -> Result<Progress> {
        let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        match action {
            Action::Status => {}
            Action::Build => return Err(Error::Validation("Use the build operation".into())),
            _ if !status.running => return Err(Error::Validation("No active indexing job".into())),
            Action::Pause | Action::Resume | Action::Cancel => {
                if action == Action::Cancel {
                    self.cancel.store(true, Ordering::Release);
                } else {
                    self.paused
                        .store(action == Action::Pause, Ordering::Release);
                }
            }
        }
        status.paused = status.running && self.paused.load(Ordering::Acquire);
        self.update_elapsed(&mut status);
        let mut progress = status.clone();
        drop(status);
        self.counts(&mut progress)?;
        Ok(progress)
    }
    fn reserve(&self, scope: Scope) -> Result<File> {
        let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if status.running {
            return Err(Error::Busy("Acoustic index already building".into()));
        }
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_extension("lock"))?;
        lock.try_lock()
            .map_err(|_| Error::Busy("Acoustic index in use".into()))?;
        self.paused.store(false, Ordering::Release);
        self.cancel.store(false, Ordering::Release);
        self.rescan.store(false, Ordering::Release);
        *status = Progress {
            running: true,
            job: Some(uuid::Uuid::new_v4().to_string()),
            folder_id: scope.folder_id,
            album_id: scope.album_id,
            workers: concurrency() as u32,
            ..Default::default()
        };
        *self.clock.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        *self.selection.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.handoff() = Default::default();
        Ok(lock)
    }
    /// Background job; exclusive across processes. Committed files survive cancellation or restart.
    pub fn start<F>(self: &Arc<Self>, db: Arc<SqliteProvider>, open: F) -> Result<Progress>
    where
        F: Fn(&Source) -> Result<File> + Send + 'static,
    {
        self.start_in(db, vec![], None, open)
    }
    /// Build the intersection of a selected folder and the service's configured roots.
    pub fn start_in<F>(
        self: &Arc<Self>,
        db: Arc<SqliteProvider>,
        roots: Vec<PathBuf>,
        folder: Option<i64>,
        open: F,
    ) -> Result<Progress>
    where
        F: Fn(&Source) -> Result<File> + Send + 'static,
    {
        // Legacy openers may own single-threaded state. Only serialize the open itself.
        let open = Mutex::new(open);
        self.start_scoped(
            db,
            roots,
            Scope {
                folder_id: folder,
                album_id: None,
            },
            move |s| open.lock().unwrap_or_else(|e| e.into_inner())(s),
        )
    }
    /// Start only on explicit request. A bad or unavailable scope must not widen to all files.
    pub fn start_scoped<F>(
        self: &Arc<Self>,
        db: Arc<SqliteProvider>,
        roots: Vec<PathBuf>,
        scope: Scope,
        open: F,
    ) -> Result<Progress>
    where
        F: Fn(&Source) -> Result<File> + Send + Sync + 'static,
    {
        self.start_scopes(db, roots, vec![scope], open)
    }
    /// Resolve a nonempty union under one lease. Only a single explicit empty scope means all.
    pub fn start_scopes<F>(
        self: &Arc<Self>,
        db: Arc<SqliteProvider>,
        roots: Vec<PathBuf>,
        scopes: Vec<Scope>,
        open: F,
    ) -> Result<Progress>
    where
        F: Fn(&Source) -> Result<File> + Send + Sync + 'static,
    {
        let Some((&first, rest)) = scopes.split_first() else {
            return Err(Error::Validation("Empty indexing selection".into()));
        };
        if scopes.len() > 256 || (scopes.len() > 1 && scopes.iter().any(|s| !s.selected())) {
            return Err(Error::Validation(
                "Invalid indexing selection (maximum 256 scopes)".into(),
            ));
        }
        for scope in &scopes {
            scope.validate()?;
            if let Some(id) = scope.folder_id {
                db.get_folder(id)?;
            }
            if let Some(id) = scope.album_id {
                db.get_album(id)?;
            }
        }
        let scope = first;
        let additional = rest.to_vec();
        let lease = self.reserve(scope)?;
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .scope_count = scopes.len() * usize::from(first.selected());
        let me = self.clone();
        let started = std::thread::Builder::new()
            .name("timbre-index".into())
            .spawn(move || {
                let _ = me.run(
                    db.as_ref(),
                    lease,
                    open,
                    &AtomicBool::new(false),
                    &Plan {
                        roots,
                        scope,
                        additional,
                    },
                );
            });
        if let Err(err) = started {
            self.progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .running = false;
            return Err(err.into());
        }
        self.control(Action::Status)
    }
    /// Coalesce scan notifications even if a running build has passed some changed files.
    pub fn follow_scan<F>(self: &Arc<Self>, db: Arc<SqliteProvider>, open: F) -> Result<()>
    where
        F: Fn(&Source) -> Result<File> + Send + 'static,
    {
        self.follow_scan_in(db, vec![], open)
    }
    /// Reconcile the service's authorized roots without scheduling unavailable folders.
    pub fn follow_scan_in<F>(
        self: &Arc<Self>,
        db: Arc<SqliteProvider>,
        roots: Vec<PathBuf>,
        open: F,
    ) -> Result<()>
    where
        F: Fn(&Source) -> Result<File> + Send + 'static,
    {
        {
            let status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
            if status.running {
                self.rescan.store(true, Ordering::Release);
                return Ok(());
            }
        }
        self.start_in(db, roots, None, open).map(|_| ())
    }
    /// Synchronous incremental build with caller cancellation for CLI and isolated jobs.
    pub fn build(
        &self,
        db: &dyn DataProvider,
        open: impl Fn(&Source) -> Result<File> + Sync,
        cancel: &AtomicBool,
    ) -> Result<Progress> {
        self.build_scoped(db, vec![], Scope::default(), open, cancel)
    }
    /// Synchronous, explicitly scoped CLI operation.
    pub fn build_scoped(
        &self,
        db: &dyn DataProvider,
        roots: Vec<PathBuf>,
        scope: Scope,
        open: impl Fn(&Source) -> Result<File> + Sync,
        cancel: &AtomicBool,
    ) -> Result<Progress> {
        scope.validate()?;
        self.run(
            db,
            self.reserve(scope)?,
            open,
            cancel,
            &Plan {
                roots,
                scope,
                additional: Vec::new(),
            },
        )
    }
    /// Run an explicitly requested local joint job. Keep the provider borrowed until both
    /// stages drain, including cancellation and a failure to initialize the client model.
    pub fn build_joint<T>(
        &self,
        db: &dyn DataProvider,
        roots: Vec<PathBuf>,
        scope: Scope,
        open: impl Fn(&Source) -> Result<File> + Send + Sync,
        cancel: &AtomicBool,
        follow: impl FnOnce(&str) -> Result<T>,
    ) -> Result<(Progress, T)> {
        scope.validate()?;
        let lease = self.reserve(scope)?;
        let job = self
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job
            .clone()
            .expect("reserved job");
        self.handoff().follow(&job);
        std::thread::scope(|threads| {
            let build = std::thread::Builder::new()
                .name("timbre-index".into())
                .spawn_scoped(threads, move || {
                    self.run(
                        db,
                        lease,
                        open,
                        cancel,
                        &Plan {
                            roots,
                            scope,
                            additional: Vec::new(),
                        },
                    )
                })
                .inspect_err(|_| {
                    self.progress
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .running = false;
                    *self.handoff() = Default::default();
                })?;
            let style = follow(&job);
            if style.is_err() {
                let p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                if p.running && p.job.as_ref() == Some(&job) {
                    self.cancel.store(true, Ordering::Release);
                }
            }
            let result = build
                .join()
                .map_err(|_| Error::Database("DSP worker failed".into()))?;
            match (result, style) {
                (Err(Error::Cancelled), Err(e)) => Err(e),
                (d, s) => Ok((d?, s?)),
            }
        })
    }
    fn run(
        &self,
        db: &dyn DataProvider,
        lease: File,
        open: impl Fn(&Source) -> Result<File> + Sync,
        external: &AtomicBool,
        plan: &Plan,
    ) -> Result<Progress> {
        let (result, mut status) = loop {
            let result = self.refresh(db, &open, external, plan);
            let status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
            if result.is_ok() && self.rescan.swap(false, Ordering::AcqRel) {
                continue;
            }
            break (result, status);
        };
        drop(lease);
        status.running = false;
        if result.is_err() {
            *self.handoff() = Default::default();
        }
        self.update_elapsed(&mut status);
        status.paused = false;
        status.cancelled = matches!(result, Err(Error::Cancelled));
        if result.is_err() && !status.cancelled {
            status.error = Some("Index refresh failed".into());
        }
        let mut summary = status.clone();
        drop(status);
        result?;
        self.counts(&mut summary)?;
        Ok(summary)
    }
    fn checkpoint(&self, external: &AtomicBool) -> Result<()> {
        loop {
            if self.cancel.load(Ordering::Acquire) || external.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if !self.paused.load(Ordering::Acquire) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    fn refresh(
        &self,
        db: &dyn DataProvider,
        open: &(impl Fn(&Source) -> Result<File> + Sync),
        external: &AtomicBool,
        plan: &Plan,
    ) -> Result<()> {
        self.checkpoint(external)?;
        let mut ids = db.timbre_plan(&plan.roots, plan.scope, &self.cancel)?;
        if !plan.additional.is_empty() {
            let mut union = std::collections::BTreeSet::from_iter(ids);
            for &other in &plan.additional {
                self.checkpoint(external)?;
                union.extend(db.timbre_plan(&plan.roots, other, &self.cancel)?);
            }
            ids = union.into_iter().collect();
        }
        let ids = Arc::new(ids);
        let mut conn = self.connection()?;
        {
            let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());

            let job = status
                .job
                .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
                .clone();
            status.total = status.checked + ids.len() as u64;
            *self.selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(Selection {
                job,
                ids: ids.clone(),
            });
        }
        for page in ids.chunks(512) {
            self.checkpoint(external)?;
            let sources = db.timbre_page(page)?;
            let mut known = std::collections::HashMap::with_capacity(sources.len());
            {
                let marks = std::iter::repeat_n("?", page.len())
                    .collect::<Vec<_>>()
                    .join(",");
                let mut stmt = conn
                    .prepare_cached(&format!(
                        "SELECT id,stamp,mtime FROM sounds WHERE id IN ({marks})"
                    ))
                    .map_err(db_error)?;
                let mut rows = stmt
                    .query(rusqlite::params_from_iter(page))
                    .map_err(db_error)?;
                while let Some(r) = rows.next().map_err(db_error)? {
                    known.insert(
                        r.get::<_, i64>(0).map_err(db_error)?,
                        (
                            r.get::<_, String>(1).map_err(db_error)?,
                            r.get::<_, i64>(2).map_err(db_error)?,
                        ),
                    );
                }
            }
            self.process_page(&mut conn, &sources, &known, open, external)?;
            let vanished = (page.len() - sources.len()) as u64;
            if vanished > 0 {
                let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                status.checked += vanished;
                status.failed += vanished;
            }
        }
        // A folder job must never invalidate other folders' completed descriptors.
        if !plan.scope.selected() {
            let mut after = i64::MIN;
            loop {
                self.checkpoint(external)?;
                let batch: Vec<i64> = conn
                    .prepare_cached("SELECT id FROM sounds WHERE id>?1 ORDER BY id LIMIT 512")
                    .map_err(db_error)?
                    .query_map([after], |r| r.get(0))
                    .map_err(db_error)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(db_error)?;
                let Some(&last) = batch.last() else {
                    break;
                };
                after = last;
                let mut stale: Vec<_> = batch
                    .into_iter()
                    .filter(|id| ids.binary_search(id).is_err())
                    .collect();
                if !plan.roots.is_empty() && !stale.is_empty() {
                    // A configured root can be unavailable or deliberately excluded. Only
                    // remove entries confirmed missing from the authoritative library.
                    let present = db.timbre_page(&stale)?;
                    stale.retain(|id| present.binary_search_by_key(id, |s| s.id).is_err());
                }
                if stale.is_empty() {
                    continue;
                }
                let tx = conn.transaction().map_err(db_error)?;
                for id in stale {
                    store::remove(&tx, id)?;
                }
                store::bump(&tx)?;
                tx.commit().map_err(db_error)?;
            }
        }
        Ok(())
    }
    fn publish(&self, conn: &mut Connection, rows: &mut Vec<store::Update>) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let tx = conn.transaction().map_err(db_error)?;
        let mut count = 0;
        for (id, key, rate, maybe) in rows.drain(..) {
            store::remove(&tx, id)?;
            if let Some((mtime, frames, data)) = maybe {
                tx.execute("UPDATE timbre_meta SET files=files+1,head_bytes=head_bytes+?1,tail_bytes=tail_bytes+?2",
                    params![data.heads.len() as i64,data.tails.len() as i64]).map_err(db_error)?;
                tx.execute("INSERT OR REPLACE INTO sounds(id,stamp,mtime,rate,frames,heads,tails) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![id,key,mtime,rate,i64::try_from(frames).map_err(|_|Error::Validation("Invalid frame count".into()))?,data.heads,data.tails]).map_err(db_error)?;
                count += 1;
            }
        }
        store::bump(&tx)?;
        tx.commit().map_err(db_error)?;
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .updated += count;
        Ok(())
    }
}

/// Re-resolve server and local hits against the displayed provider before accepting their ranges.
pub fn resolve(db: &dyn DataProvider, hit: &timbre::Hit) -> Result<audiolib_core::AudioFile> {
    let file = db.get_audio(hit.id)?;
    let max_frames = (file.duration * file.sample_rate as f64).ceil() as u64;
    if file.missing
        || file.sample_rate != hit.rate
        || stamp(&Source::from(&file)) != hit.stamp
        || hit
            .matches
            .iter()
            .any(|m| m.range.start >= m.range.end || m.range.end > max_frames.saturating_add(1))
    {
        return Err(Error::Validation(
            "Stale audio match. Refresh the library".into(),
        ));
    }
    Ok(file)
}

impl Index {
    /// Cancel a background build on source invalidation without touching disk on the event loop.
    pub fn cancel_background(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests;
