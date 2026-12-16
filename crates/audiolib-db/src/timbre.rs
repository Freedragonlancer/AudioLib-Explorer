// crates/audiolib-db/src/timbre.rs
//! A rebuildable acoustic index, separate from the schema 8/9 business database and snapshots.
mod codec;
mod constellation;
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
/// Per-provider runtime. Clients using remote snapshots never open this store.
pub struct Index {
    path: PathBuf,
    owner: String,
    progress: Mutex<Progress>,
    cancel: AtomicBool,
    paused: AtomicBool,
    rescan: AtomicBool,
    bank: Mutex<Option<(i64, Arc<Vec<search::Row>>)>>,
    style_bank: Mutex<Option<style::Bank>>,
}
impl SqliteProvider {
    /// Prepare/upgrade the local or authoritative server index lazily. The source database is untouched.
    pub fn timbre(&self, server_id: Option<&str>) -> Result<Arc<Index>> {
        self.open_timbre(server_id, true)?
            .ok_or_else(|| Error::Database("Audio index could not be opened".into()))
    }
    /// Upgrade an existing derived database on startup without opting a new library into a scan.
    pub fn migrate_timbre(&self, server_id: Option<&str>) -> Result<Option<Arc<Index>>> {
        self.open_timbre(server_id, false)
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
    fn open_timbre(&self, server_id: Option<&str>, create: bool) -> Result<Option<Arc<Index>>> {
        let mut slot = self.timbre_index.lock().unwrap_or_else(|e| e.into_inner());
        let owner = format!(
            "{}:{}",
            server_id.unwrap_or("local"),
            self.album_namespace()
        );
        if let Some(index) = slot.as_ref().filter(|v| v.owner == owner) {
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
            owner,
            progress: Default::default(),
            cancel: false.into(),
            paused: false.into(),
            rescan: false.into(),
            bank: Default::default(),
            style_bank: Default::default(),
        });
        index.prepare()?;
        if index.upgrade_style().is_err() {
            tracing::warn!("Style 128 upgrade deferred; DSP index remains available");
        }
        *slot = Some(index.clone());
        Ok(Some(index))
    }
}
impl Index {
    /// Pause, resume, cancel, or inspect the background job and persistent counts.
    pub fn control(&self, action: Action) -> Result<Progress> {
        let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        match action {
            Action::Status => {}
            Action::Build => return Err(Error::Validation("Use the build operation".into())),
            _ if !status.running => return Err(Error::Validation("No active indexing job".into())),
            Action::Pause => self.paused.store(true, Ordering::Release),
            Action::Resume => self.paused.store(false, Ordering::Release),
            Action::Cancel => self.cancel.store(true, Ordering::Release),
        }
        status.paused = status.running && self.paused.load(Ordering::Acquire);
        let mut progress = status.clone();
        drop(status);
        self.counts(&mut progress)?;
        Ok(progress)
    }
    fn reserve(&self) -> Result<File> {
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
            ..Default::default()
        };
        Ok(lock)
    }
    /// Background job; exclusive across processes. Committed files survive cancellation or restart.
    pub fn start<F>(self: &Arc<Self>, db: Arc<SqliteProvider>, open: F) -> Result<Progress>
    where
        F: Fn(&Source) -> Result<File> + Send + 'static,
    {
        let lease = self.reserve()?;
        let me = self.clone();
        let started = std::thread::Builder::new()
            .name("timbre-index".into())
            .spawn(move || {
                let _ = me.run(db.as_ref(), lease, open, &AtomicBool::new(false));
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
        {
            let status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
            if status.running {
                self.rescan.store(true, Ordering::Release);
                return Ok(());
            }
        }
        self.start(db, open).map(|_| ())
    }
    /// Synchronous incremental build with caller cancellation for CLI and isolated jobs.
    pub fn build(
        &self,
        db: &dyn DataProvider,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<Progress> {
        self.run(db, self.reserve()?, open, cancel)
    }
    fn run(
        &self,
        db: &dyn DataProvider,
        lease: File,
        open: impl Fn(&Source) -> Result<File>,
        external: &AtomicBool,
    ) -> Result<Progress> {
        let (result, mut status) = loop {
            let result = self.refresh(db, &open, external);
            let status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
            if result.is_ok() && self.rescan.swap(false, Ordering::AcqRel) {
                continue;
            }
            break (result, status);
        };
        drop(lease);
        status.running = false;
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
        open: &impl Fn(&Source) -> Result<File>,
        external: &AtomicBool,
    ) -> Result<()> {
        let mut conn = self.connection()?;
        conn.execute("UPDATE timbre_meta SET enabled=1 WHERE enabled=0", [])
            .map_err(db_error)?;
        let mut cursor = None;
        loop {
            self.checkpoint(external)?;
            let sources = db.timbre_sources(cursor)?;
            let last = sources.last().map(|s| s.id);
            // Process small groups and never retain a SQLite transaction while reading audio.
            let mut pending = Vec::new();
            let mut known = std::collections::HashMap::with_capacity(sources.len());
            if let Some(end) = last {
                let mut stmt = conn
                    .prepare_cached(
                        "SELECT id,stamp,mtime FROM sounds WHERE id>?1 AND id<=?2 ORDER BY id",
                    )
                    .map_err(db_error)?;
                let mut rows = stmt
                    .query(params![cursor.unwrap_or(i64::MIN), end])
                    .map_err(db_error)?;
                while let Some(r) = rows.next().map_err(db_error)? {
                    let id = r.get::<_, i64>(0).map_err(db_error)?;
                    if sources.binary_search_by_key(&id, |s| s.id).is_ok() {
                        known.insert(
                            id,
                            (
                                r.get::<_, String>(1).map_err(db_error)?,
                                r.get::<_, i64>(2).map_err(db_error)?,
                            ),
                        );
                    }
                }
            }
            for source in &sources {
                self.checkpoint(external)?;
                let id = source.id;
                let key = stamp(source);
                let saved = known.remove(&id);
                let cached = saved
                    .as_ref()
                    .is_some_and(|(k, m)| *k == key && Some(*m) == source.mtime);
                let res = if cached {
                    Ok(None)
                } else {
                    (|| {
                        let file = open(source)?;
                        let mtime = version(&file, source)?;
                        if saved == Some((key.clone(), mtime)) {
                            return Ok(None);
                        }
                        let guard = file.try_clone()?;
                        let analysis = audiolib_audio::timbre::analyze(
                            file,
                            Range::default(),
                            500,
                            &self.cancel,
                        )?;
                        if analysis.rate != source.rate || version(&guard, source)? != mtime {
                            return Err(Error::Validation("Audio changed during analysis".into()));
                        }
                        let packed = codec::encode(&analysis.events, &self.cancel)?;
                        Ok(Some((mtime, analysis.frames, packed)))
                    })()
                };
                let mut status = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                status.checked += 1;
                match res {
                    Ok(None) => {}
                    Ok(Some(row)) => pending.push((id, key, source.rate, Some(row))),
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(_) => {
                        status.failed += 1;
                        pending.push((id, key, source.rate, None));
                    }
                }
                drop(status);
                if pending.len() >= 32
                    || pending
                        .last()
                        .and_then(|v| v.3.as_ref())
                        .is_some_and(|v| v.2.heads.len() + v.2.tails.len() > 512 * 1024)
                {
                    self.publish(&mut conn, &mut pending)?;
                }
            }
            self.publish(&mut conn, &mut pending)?;
            let tx = conn.transaction().map_err(db_error)?;
            let mut deleted = 0;
            {
                let mut s = tx
                    .prepare("SELECT id FROM sounds WHERE id>?1 AND id<=?2")
                    .map_err(db_error)?;
                let ids = s
                    .query_map(
                        params![cursor.unwrap_or(i64::MIN), last.unwrap_or(i64::MAX)],
                        |r| r.get::<_, i64>(0),
                    )
                    .map_err(db_error)?;
                let mut stale = vec![];
                for id in ids {
                    let id = id.map_err(db_error)?;
                    if sources.binary_search_by_key(&id, |s| s.id).is_err() {
                        stale.push(id);
                    }
                }
                drop(s);
                for id in stale {
                    deleted += store::remove(&tx, id)?;
                }
            }
            if deleted > 0 {
                store::bump(&tx)?;
            }
            tx.commit().map_err(db_error)?;
            let Some(next) = last else { break };
            cursor = Some(next);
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
