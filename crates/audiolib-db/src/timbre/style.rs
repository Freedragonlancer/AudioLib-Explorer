// crates/audiolib-db/src/timbre/style.rs
//! Optional companion store. DSP schema 3 stays readable by clients with no style support.
use super::*;
use audiolib_core::style::{self as api, BATCH, Vector, WIDTH};
use audiolib_core::timbre::{Hit, Match, Reference};
use rusqlite::{OpenFlags, TransactionBehavior};
use std::time::SystemTime;
const APP: i64 = 0x414c5331;
const VERSION: i64 = 3;
const SPARSE: &str = "ALTER TABLE embeddings ADD COLUMN quiet BLOB NOT NULL DEFAULT X'';";
/// Little-endian, zero-based indices among DSP heads. No fake vectors enter the cosine bank.
fn quiet_slots(bytes: &[u8], expected: usize) -> Result<Vec<usize>> {
    if expected > codec::MAX_EVENTS || bytes.len() > 2 * expected || !bytes.len().is_multiple_of(2)
    {
        return Err(invalid());
    }
    let mut slots = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let i = u16::from_le_bytes([pair[0], pair[1]]) as usize;
        if i >= expected || slots.last().is_some_and(|&last| last >= i) {
            return Err(invalid());
        }
        slots.push(i);
    }
    Ok(slots)
}
const SCHEMA:&str="CREATE TABLE info(owner TEXT PRIMARY KEY,model TEXT NOT NULL,dsp INTEGER NOT NULL,epoch INTEGER NOT NULL) WITHOUT ROWID;
 CREATE TABLE embeddings(id INTEGER PRIMARY KEY,stamp TEXT NOT NULL,mtime INTEGER NOT NULL,expected INTEGER NOT NULL,data BLOB NOT NULL);";
const UPGRADE: &str = "ALTER TABLE embeddings ADD COLUMN token TEXT;
 ALTER TABLE embeddings ADD COLUMN expires INTEGER NOT NULL DEFAULT 0;
 ALTER TABLE embeddings ADD COLUMN quota INTEGER NOT NULL DEFAULT 0;
 CREATE INDEX embedding_ticket ON embeddings(token) WHERE token IS NOT NULL;";
fn invalid() -> Error {
    Error::Validation("Incompatible or corrupt Style 128 index".into())
}
fn stale() -> Error {
    Error::Validation("Style 128 source or lease changed; refresh the library".into())
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn check_schema(c: &Connection, owner: &str, v: i64) -> Result<(String, u32)> {
    if v > VERSION {
        return Err(Error::NewerDatabase {
            what: "Style 128".into(),
            found: v,
            supported: VERSION,
        });
    }
    if !(1..=VERSION).contains(&v)
        || c.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))
            .map_err(db_error)?
            != APP
    {
        return Err(invalid());
    }
    let extra:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') OR (type='table' AND name NOT IN ('info','embeddings') AND name NOT LIKE 'sqlite_%'))",[],|r|r.get(0)).map_err(db_error)?;
    let expected = [
        "id", "stamp", "mtime", "expected", "data", "token", "expires", "quota", "quiet",
    ];
    if extra
        || c.prepare("SELECT * FROM embeddings LIMIT 0")
            .map_err(db_error)?
            .column_names()
            != expected[..match v {
                1 => 5,
                2 => 8,
                _ => 9,
            }]
        || c.prepare("SELECT * FROM info LIMIT 0")
            .map_err(db_error)?
            .column_names()
            != ["owner", "model", "dsp", "epoch"]
    {
        return Err(invalid());
    }
    let (id, model, dsp, n): (String, String, u32, i64) = c
        .query_row("SELECT owner,model,dsp,count(*) FROM info", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(db_error)?;
    if n != 1 || id != owner || dsp > timbre::VERSION || model != api::active_model() {
        return Err(invalid());
    }
    Ok((model, dsp))
}
impl Index {
    pub(super) fn style_path(&self) -> PathBuf {
        self.path.with_extension(if api::legacy() {
            "style128.db"
        } else {
            "style128-cc0-v1.db"
        })
    }
    pub(super) fn upgrade_style(&self) -> Result<()> {
        if self.style_path().try_exists()? {
            self.style_connection()?;
        }
        Ok(())
    }
    pub(super) fn style_reader(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            self.style_path(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db_error)?;
        conn.busy_timeout(Duration::from_secs(4))
            .map_err(db_error)?;
        conn.pragma_update(None, "trusted_schema", false)
            .map_err(db_error)?;
        let version = conn
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .map_err(db_error)?;
        if check_schema(&conn, &self.owner, version)?.1 != timbre::VERSION || version != VERSION {
            return Err(Error::Validation(
                "INDEX_UPGRADE_REQUIRED: Style index needs an explicit build".into(),
            ));
        }
        self.attach_dsp(conn)
    }
    pub(super) fn style_connection(&self) -> Result<Connection> {
        let path = self.style_path();
        let new = !path.try_exists()?;
        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        if new {
            flags |= OpenFlags::SQLITE_OPEN_CREATE;
        }
        let mut c = Connection::open_with_flags(path, flags).map_err(db_error)?;
        c.busy_timeout(Duration::from_secs(4)).map_err(db_error)?;
        c.pragma_update(None, "trusted_schema", false)
            .map_err(db_error)?;
        let version = |conn: &Connection| {
            conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .map_err(db_error)
        };
        let v = version(&c)?;
        if v != VERSION || check_schema(&c, &self.owner, v)?.1 != timbre::VERSION {
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            let mut v = version(&tx)?;
            if new && v == 0 {
                let empty:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema) AND (SELECT application_id FROM pragma_application_id)=0",[],|r|r.get(0)).map_err(db_error)?;
                if !empty {
                    return Err(invalid());
                }
                tx.execute_batch(SCHEMA).map_err(db_error)?;
                tx.pragma_update(None, "application_id", APP)
                    .map_err(db_error)?;
                tx.execute(
                    "INSERT INTO info VALUES(?1,?2,?3,0)",
                    params![self.owner, api::active_model(), timbre::VERSION],
                )
                .map_err(db_error)?;
                v = 1;
            }
            let (_, dsp) = check_schema(&tx, &self.owner, v)?;
            if v == 1 {
                tx.execute_batch(UPGRADE).map_err(db_error)?;
            }
            if v < 3 {
                tx.execute_batch(SPARSE).map_err(db_error)?;
            }
            if dsp < timbre::VERSION {
                tx.execute("DELETE FROM embeddings", []).map_err(db_error)?;
                tx.execute("UPDATE info SET dsp=?1,epoch=epoch+1", [timbre::VERSION])
                    .map_err(db_error)?;
            }
            tx.pragma_update(None, "user_version", VERSION)
                .map_err(db_error)?;
            check_schema(&tx, &self.owner, VERSION)?;
            tx.commit().map_err(db_error)?;
            c.execute_batch("PRAGMA journal_mode=WAL;")
                .map_err(db_error)?;
        }
        self.attach_dsp(c)
    }
    fn attach_dsp(&self, c: Connection) -> Result<Connection> {
        // Only attach this provider's validated DSP store. No user or HTTP path enters SQL.
        drop(self.read_connection()?);
        c.execute(
            "ATTACH DATABASE ?1 AS dsp",
            [self.path.to_str().ok_or_else(invalid)?],
        )
        .map_err(db_error)?;
        let ok: bool = c
            .query_row(
                "SELECT owner=?1 AND feature=?2 FROM dsp.timbre_meta",
                params![self.owner, timbre::VERSION],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if !ok {
            return Err(invalid());
        }
        Ok(c)
    }
    fn bind_selection(&self, c: &Connection, job: Option<&str>) -> Result<(i64, i64)> {
        let ids = if let Some(job) = job {
            let current = self.selection.lock().unwrap_or_else(|e| e.into_inner());
            let scope = current
                .as_ref()
                .filter(|v| v.job == job)
                .ok_or_else(stale)?;
            Some(scope.ids.clone())
        } else {
            None
        };
        // Bound the SQL range first so e.g. a small folder cannot repeatedly walk
        // the remainder of a million-row library when its worker catches up.
        let bounds = match &ids {
            Some(ids) => (
                ids.first().copied().unwrap_or(1),
                ids.last().copied().unwrap_or(0),
            ),
            None => (i64::MIN, i64::MAX),
        };
        c.create_scalar_function(
            "in_build",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            move |ctx| {
                let id = ctx.get::<i64>(0)?;
                Ok(ids
                    .as_ref()
                    .is_none_or(|ids| ids.binary_search(&id).is_ok()))
            },
        )
        .map_err(db_error)?;
        Ok(bounds)
    }
    /// Count only rows which still match an indexed, present source.
    pub fn style_status(&self) -> Result<api::Coverage> {
        self.style_status_in(None)
    }
    /// Limit the denominator to the same immutable plan as a specific DSP build.
    pub fn style_status_in(&self, job: Option<&str>) -> Result<api::Coverage> {
        if !self.style_path().try_exists()? {
            let conn = self.read_connection()?;
            let (first, last) = self.bind_selection(&conn, job)?;
            let total:i64=if job.is_some(){
                conn.query_row("SELECT coalesce(sum(length(heads)),0)/?1 FROM sounds WHERE id BETWEEN ?2 AND ?3 AND in_build(id)", params![codec::FULL as i64,first,last],|r|r.get(0))
            }else{
                conn.query_row("SELECT head_bytes/?1 FROM timbre_meta",[codec::FULL as i64],|r|r.get(0))
            }.map_err(db_error)?;
            return Ok(api::Coverage {
                model: api::active_model().into(),
                total: total.try_into().map_err(|_| invalid())?,
                ..Default::default()
            });
        }
        let mut conn = self.style_reader()?;
        let (first, last) = self.bind_selection(&conn, job)?;
        let c = conn.transaction().map_err(db_error)?;
        let (indexed,leased,quiet):(i64,i64,i64)=c.query_row("SELECT coalesce(sum(length(e.data)/?1),0),coalesce(sum(CASE WHEN e.expires>?2 THEN e.quota ELSE 0 END),0),coalesce(sum(length(e.quiet)/2),0)
          FROM embeddings e JOIN dsp.sounds s ON s.id=e.id AND s.stamp=e.stamp AND s.mtime=e.mtime AND length(s.heads)=e.expected*?3 WHERE e.id BETWEEN ?4 AND ?5 AND in_build(e.id)",
          params![WIDTH as i64,now(),codec::FULL as i64,first,last],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
        let total: i64 = if job.is_some() {
            c.query_row(
                "SELECT coalesce(sum(length(heads)),0)/?1 FROM dsp.sounds WHERE id BETWEEN ?2 AND ?3 AND in_build(id)",
                params![codec::FULL as i64,first,last],
                |r| r.get(0),
            )
        } else {
            c.query_row("SELECT head_bytes/?1 FROM dsp.timbre_meta", [codec::FULL as i64], |r| r.get(0))
        }.map_err(db_error)?;
        let total = total.checked_sub(quiet).ok_or_else(invalid)?;
        if quiet < 0 || indexed < 0 || leased < 0 || indexed.saturating_add(leased) > total {
            return Err(invalid());
        }
        Ok(api::Coverage {
            model: api::active_model().into(),
            indexed: indexed as u64,
            total: total as u64,
            leased: leased as u64,
            quiet: quiet as u64,
        })
    }
}

struct Task {
    id: i64,
    stamp: String,
    mtime: i64,
    quota: usize,
    ranges: Vec<Range>,
    slots: Vec<usize>,
    quiet: Vec<usize>,
}

impl Index {
    fn reserve_style(
        &self,
        after: i64,
        job: Option<&str>,
        limit: usize,
    ) -> Result<(String, Vec<Task>, i64)> {
        let mut c = self.style_connection()?;
        let (first, last) = self.bind_selection(&c, job)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let token = uuid::Uuid::new_v4().to_string();
        let mut left = limit;
        let mut cursor = after;
        let mut tasks = vec![];
        let mut stmt=tx.prepare("SELECT s.id,s.stamp,s.mtime,s.frames,s.heads,coalesce(length(e.data),0),coalesce(e.quiet,X'')
            FROM dsp.sounds s LEFT JOIN embeddings e ON s.id=e.id AND s.stamp=e.stamp AND s.mtime=e.mtime AND length(s.heads)=e.expected*?1
            WHERE s.id>?2 AND s.id<=?6 AND in_build(s.id) AND length(s.heads)>0 AND (e.id IS NULL OR (length(e.data)<(e.expected-length(e.quiet)/2)*?3 AND e.expires<=?4))
            ORDER BY s.id LIMIT ?5").map_err(db_error)?;
        let mut rows = stmt
            .query(params![
                codec::FULL as i64,
                after.max(first.saturating_sub(1)),
                WIDTH as i64,
                now(),
                limit as i64,
                last
            ])
            .map_err(db_error)?;
        while left > 0 {
            let Some(r) = rows.next().map_err(db_error)? else {
                break;
            };
            let id: i64 = r.get(0).map_err(db_error)?;
            let key: String = r.get(1).map_err(db_error)?;
            let mtime: i64 = r.get(2).map_err(db_error)?;
            let frames =
                u64::try_from(r.get::<_, i64>(3).map_err(db_error)?).map_err(|_| invalid())?;
            let heads: Vec<u8> = r.get(4).map_err(db_error)?;
            let used = r.get::<_, u32>(5).map_err(db_error)? as usize;
            let count = heads.len() / codec::FULL;
            if !used.is_multiple_of(WIDTH)
                || !heads.len().is_multiple_of(codec::FULL)
                || count > codec::MAX_EVENTS
                || used / WIDTH >= count
            {
                return Err(invalid());
            }
            let quiet = quiet_slots(&r.get::<_, Vec<u8>>(6).map_err(db_error)?, count)?;
            let eligible = count - quiet.len();
            if used / WIDTH >= eligible {
                return Err(invalid());
            }
            let quota = left.min(eligible - used / WIDTH);
            let slots = if quiet.is_empty() {
                (used / WIDTH..used / WIDTH + quota).collect::<Vec<_>>()
            } else {
                (0..count)
                    .filter(|i| quiet.binary_search(i).is_err())
                    .skip(used / WIDTH)
                    .take(quota)
                    .collect()
            };
            let ranges = slots
                .iter()
                .map(|&slot| {
                    let h = &heads[slot * codec::FULL..][..codec::FULL];
                    let start = u64::from_le_bytes(h[..8].try_into().unwrap());
                    let end = start
                        .checked_add(u64::from(u32::from_le_bytes(h[8..12].try_into().unwrap())))
                        .ok_or_else(invalid)?;
                    if end > frames || start >= end {
                        return Err(invalid());
                    }
                    Ok(Range { start, end })
                })
                .collect::<Result<Vec<_>>>()?;
            cursor = if used / WIDTH + quota == eligible {
                id
            } else {
                id - 1
            };
            left -= quota;
            tasks.push((
                Task {
                    id,
                    stamp: key,
                    mtime,
                    quota,
                    ranges,
                    slots,
                    quiet,
                },
                count,
            ));
        }
        drop(rows);
        drop(stmt);
        for (task, count) in &tasks {
            tx.execute("INSERT INTO embeddings(id,stamp,mtime,expected,data,token,expires,quota) VALUES(?1,?2,?3,?4,X'',?5,?6,?7)
                ON CONFLICT(id) DO UPDATE SET data=CASE WHEN stamp=excluded.stamp AND mtime=excluded.mtime AND expected=excluded.expected THEN data ELSE X'' END,
                quiet=CASE WHEN stamp=excluded.stamp AND mtime=excluded.mtime AND expected=excluded.expected THEN quiet ELSE X'' END,
                stamp=excluded.stamp,mtime=excluded.mtime,expected=excluded.expected,token=excluded.token,expires=excluded.expires,quota=excluded.quota",
                params![task.id,task.stamp,task.mtime,*count as i64,token,now()+180,task.quota as i64]).map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok((
            token,
            tasks.into_iter().map(|(task, _)| task).collect(),
            cursor,
        ))
    }
    /// Lease up to eight representatives. Decode only after releasing the SQLite writer.
    pub fn style_claim(
        &self,
        db: &dyn DataProvider,
        after: i64,
        open: impl Fn(&Source) -> Result<File> + Sync,
        cancel: &AtomicBool,
    ) -> Result<api::Batch> {
        self.style_claim_in(db, after, None, open, cancel)
    }
    /// Only claim representatives from this DSP job. Other folders are left intact.
    pub fn style_claim_in(
        &self,
        db: &dyn DataProvider,
        after: i64,
        job: Option<&str>,
        open: impl Fn(&Source) -> Result<File> + Sync,
        cancel: &AtomicBool,
    ) -> Result<api::Batch> {
        self.style_claim_bounded(db, after, job, None, open, cancel)
    }
    /// A negotiated batch still uses the original lease, identity and cancellation checks.
    pub fn style_claim_bounded(
        &self,
        db: &dyn DataProvider,
        after: i64,
        job: Option<&str>,
        binary_limit: Option<usize>,
        open: impl Fn(&Source) -> Result<File> + Sync,
        cancel: &AtomicBool,
    ) -> Result<api::Batch> {
        let limit = binary_limit.unwrap_or(BATCH);
        if after < 0 || !(1..=api::MAX_WIRE_BATCH).contains(&limit) {
            return Err(invalid());
        }
        check(cancel)?;
        loop {
            check(cancel)?;
            let (token, tasks, mut next) = self.reserve_style(after, job, limit)?;
            let done = tasks.is_empty();
            // With a split file, this cursor can advance only after the current ticket is submitted.
            let prefetch = tasks.last().is_some_and(|t| next >= t.id);
            if let Some(id) = job {
                let state = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                if state.job.as_deref() == Some(id) && !state.cancelled {
                    if !state.running && done {
                        *self.handoff() = Default::default();
                    } else if state.running {
                        self.handoff().follow(id);
                    }
                }
            }
            let mut skipped = 0;
            let mut quiet_count = 0;
            // Validate the current path, permissions, stamp and physical version even on a RAM hit.
            // No SQLite writer is held during opens, decoding, or the ordered gather.
            let mut parts = vec![Vec::new(); tasks.len()];
            let result = pipeline::parallel(
                "timbre-mel",
                &tasks,
                |task| {
                    check(cancel)?;
                    let file = verified_file(db, task.id, &task.stamp, Some(task.mtime), &open);
                    Ok(file.and_then(|file| {
                        if let Some(wav) = job
                            .and_then(|j| self.handoff().take(j, task.id, &task.stamp, task.mtime))
                        {
                            wav.spectra_with_codec(&task.ranges, cancel, binary_limit.is_some())
                        } else {
                            audiolib_audio::timbre::style::spectra_with_codec(
                                file,
                                &task.ranges,
                                cancel,
                                binary_limit.is_some(),
                            )
                        }
                    }))
                },
                |slot, result| {
                    match result {
                        Ok(items) => {
                            let task = &tasks[slot];
                            if items.len() != task.quota {
                                return Err(invalid());
                            }
                            let mut quiet = task.quiet.clone();
                            for (i, entry) in items.into_iter().enumerate() {
                                if let Some(s) = entry {
                                    parts[slot].push(s)
                                } else {
                                    quiet.push(task.slots[i]);
                                }
                            }
                            if quiet.len() != task.quiet.len() {
                                // Silence can survive lease expiry. Confirm the physical source again
                                // before recording omissions, even if there is no vector to submit.
                                check(cancel)?;
                                verified_file(db, task.id, &task.stamp, Some(task.mtime), &open)?;
                                self.mark_quiet(&token, task, quiet)?;
                                quiet_count += (task.quota - parts[slot].len()) as u32;
                            }
                        }
                        Err(Error::Cancelled) => return Err(Error::Cancelled),
                        Err(_) => {
                            let id = tasks[slot].id;
                            self.release(&token, Some(id))?;
                            skipped += 1;
                            next = next.max(id);
                        }
                    }
                    Ok(())
                },
            )
            .and_then(|_| check(cancel));
            if let Err(err) = result {
                self.release(&token, None)?;
                return Err(err);
            }
            // A completely quiet prefix of a split file must not produce an empty batch
            // with an unchanged cursor (invalid for older clients). Its slots are now durable.
            if !done && next == after && parts.iter().all(Vec::is_empty) {
                continue;
            }
            return Ok(api::Batch {
                token,
                next,
                done,
                skipped: skipped + quiet_count,
                quiet: quiet_count,
                prefetch,
                spectra: parts.into_iter().flatten().collect(),
            });
        }
    }
    fn mark_quiet(&self, token: &str, task: &Task, mut slots: Vec<usize>) -> Result<()> {
        let quota = task.quota - (slots.len() - task.quiet.len());
        slots.sort_unstable();
        let bytes: Vec<u8> = slots
            .into_iter()
            .flat_map(|i| (i as u16).to_le_bytes())
            .collect();
        let updated = self
            .style_connection()?
            .execute(
                "UPDATE embeddings SET quiet=?1,quota=?2,
                token=CASE WHEN ?2=0 THEN NULL ELSE token END,
                expires=CASE WHEN ?2=0 THEN 0 ELSE expires END
             WHERE id=?3 AND token=?4 AND expires>?5 AND quota=?6 AND stamp=?7 AND mtime=?8
             AND EXISTS(SELECT 1 FROM dsp.sounds s WHERE s.id=?3 AND s.stamp=?7 AND s.mtime=?8
                AND length(s.heads)=embeddings.expected*?9)",
                params![
                    bytes,
                    quota as i64,
                    task.id,
                    token,
                    now(),
                    task.quota as i64,
                    task.stamp,
                    task.mtime,
                    codec::FULL as i64
                ],
            )
            .map_err(db_error)?;
        if updated != 1 {
            return Err(stale());
        }
        Ok(())
    }
    fn release(&self, token: &str, id: Option<i64>) -> Result<()> {
        self.style_connection()?.execute("UPDATE embeddings SET token=NULL,expires=0,quota=0 WHERE token=?1 AND (?2 IS NULL OR id=?2)",params![token,id]).map_err(db_error)?;
        Ok(())
    }
    /// Commit the entire inference batch or none. Tokens, ownership and source versions are rechecked.
    pub fn style_submit(
        &self,
        db: &dyn DataProvider,
        input: &api::Submit,
        open: impl Fn(&Source) -> Result<File> + Sync,
    ) -> Result<usize> {
        api::check_model(&input.model)?;
        if uuid::Uuid::parse_str(&input.token).is_err() || input.vectors.len() > api::MAX_WIRE_BATCH
        {
            return Err(invalid());
        }
        if input.vectors.is_empty() {
            self.release(&input.token, None)?;
            return Ok(0);
        }
        input.vectors.iter().try_for_each(Vector::validate)?;
        let mut c = self.style_connection()?;
        let tasks:Vec<(i64,String,i64,usize)>=c.prepare("SELECT id,stamp,mtime,quota FROM embeddings WHERE token=?1 AND expires>?2 ORDER BY id").map_err(db_error)?
            .query_map(params![input.token,now()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,u32>(3)? as usize))).map_err(db_error)?
            .collect::<rusqlite::Result<_>>().map_err(db_error)?;
        if tasks.iter().map(|v| v.3).sum::<usize>() != input.vectors.len() {
            return Err(stale());
        }
        pipeline::parallel(
            "timbre-verify",
            &tasks,
            |(id, key, mtime, _)| verified_file(db, *id, key, Some(*mtime), &open).map(drop),
            |_, ()| Ok(()),
        )?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut offset = 0;
        for (id, key, mtime, quota) in tasks {
            let bytes: Vec<_> = input.vectors[offset..offset + quota]
                .iter()
                .flat_map(|v| v.0.iter().map(|&b| b as u8))
                .collect();
            let inserted=tx.execute("UPDATE embeddings SET data=CAST(data || ?1 AS BLOB),token=NULL,expires=0,quota=0
                WHERE id=?2 AND token=?3 AND expires>?4 AND quota=?5 AND stamp=?6 AND mtime=?7 AND length(data)+length(?1)<=(expected-length(quiet)/2)*?8
                AND EXISTS (SELECT 1 FROM dsp.sounds s WHERE s.id=?2 AND s.stamp=?6 AND s.mtime=?7 AND length(s.heads)=embeddings.expected*?9)",
                params![bytes,id,input.token,now(),quota as i64,key,mtime,WIDTH as i64,codec::FULL as i64]).map_err(db_error)?;
            if inserted != 1 {
                return Err(stale());
            }
            offset += quota;
        }
        tx.execute("UPDATE info SET epoch=epoch+1", [])
            .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(offset)
    }
}
pub(super) fn verified_file(
    db: &dyn DataProvider,
    id: i64,
    key: &str,
    mtime: Option<i64>,
    open: &impl Fn(&Source) -> Result<File>,
) -> Result<File> {
    let file = db.get_audio(id)?;
    let source = Source::from(&file);
    if file.missing || stamp(&source) != key {
        return Err(stale());
    }
    let fd = open(&source)?;
    let current = version(&fd, &source)?;
    if mtime.is_some_and(|m| m != current) {
        return Err(stale());
    }
    Ok(fd)
}

struct Row {
    id: i64,
    values: [i8; WIDTH],
    inv: f32,
}
pub(super) struct Bank {
    stamp: (i64, i64),
    rows: Arc<Vec<Row>>,
}
impl Bank {
    pub(super) fn allocated_bytes(&self) -> u64 {
        (self.rows.capacity() * std::mem::size_of::<Row>()) as u64
    }
}
fn inv(v: &[i8]) -> f32 {
    1. / (v.iter().map(|&x| i32::from(x) * i32::from(x)).sum::<i32>() as f32)
        .sqrt()
        .max(1.)
}
fn dot(a: &[i8], b: &[i8]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| i32::from(x) * i32::from(y))
        .sum::<i32>() as f32
}
fn best_files(
    rows: &[Row],
    vectors: &[Vector],
    n: usize,
    cancel: &AtomicBool,
    candidates: &search::Candidates<'_>,
) -> Result<Vec<usize>> {
    let refs: Vec<_> = vectors.iter().map(|v| (&v.0, inv(&v.0))).collect();
    let mut heap = std::collections::BinaryHeap::new();
    let mut i = 0;
    while i < rows.len() {
        check(cancel)?;
        let id = rows[i].id;
        if !candidates.includes(id) {
            while i < rows.len() && rows[i].id == id {
                i += 1;
            }
            continue;
        }
        let mut winner = (0u32, i);
        while i < rows.len() && rows[i].id == id {
            let r = &rows[i];
            for (v, mul) in &refs {
                let value = (1. + dot(&r.values, v) * mul * r.inv)
                    .clamp(0., 2.)
                    .to_bits();
                if value > winner.0 {
                    winner = (value, i);
                }
            }
            i += 1;
        }
        if heap.len() < n {
            heap.push(std::cmp::Reverse(winner));
        } else if heap.peek().is_some_and(|v| v.0 < winner) {
            *heap.peek_mut().unwrap() = std::cmp::Reverse(winner);
        }
    }
    Ok(heap.into_sorted_vec().into_iter().map(|v| v.0.1).collect())
}
pub(super) struct Indexed {
    pub key: String,
    pub mtime: i64,
    pub rate: u32,
    pub events: Vec<codec::Candidate>,
    pub vectors: Vec<Vector>,
    quiet: Vec<usize>,
}
impl Indexed {
    pub fn vector(&self, range: Range) -> Option<&Vector> {
        let rep = self
            .events
            .iter()
            .find(|e| e.event.range == range)?
            .representative;
        self.events
            .iter()
            .filter(|e| e.ordinal == e.representative)
            .position(|e| e.ordinal == rep)
            .and_then(|i| {
                self.quiet
                    .binary_search(&i)
                    .err()
                    .and_then(|prior| self.vectors.get(i - prior))
            })
    }
}
pub(super) fn indexed(c: &Connection, id: i64) -> Result<Option<Indexed>> {
    let record=c.query_row("SELECT d.stamp,d.mtime,d.rate,d.frames,d.heads,d.tails,e.data,e.quiet FROM dsp.sounds d
        JOIN embeddings e ON e.id=d.id AND e.stamp=d.stamp AND e.mtime=d.mtime AND e.expected*?2=length(d.heads)
        WHERE d.id=?1",params![id,codec::FULL as i64],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,i64>(3)?,r.get::<_,Vec<u8>>(4)?,r.get::<_,Vec<u8>>(5)?,r.get::<_,Vec<u8>>(6)?,r.get::<_,Vec<u8>>(7)?))).optional().map_err(db_error)?;
    let Some((key, mtime, rate, frames, h, t, data, holes)) = record else {
        return Ok(None);
    };
    let quiet = quiet_slots(&holes, h.len() / codec::FULL)?;
    if !data.len().is_multiple_of(WIDTH) || data.len() / WIDTH + quiet.len() > h.len() / codec::FULL
    {
        return Err(invalid());
    }
    let events = codec::decode(&h, &t, frames.try_into().map_err(|_| invalid())?)?;
    let vectors = data
        .chunks_exact(WIDTH)
        .map(|chunk| {
            let v = Vector(chunk.iter().map(|&x| x as i8).collect());
            v.validate()?;
            Ok(v)
        })
        .collect::<Result<_>>()?;
    Ok(Some(Indexed {
        key,
        mtime,
        rate,
        events,
        vectors,
        quiet,
    }))
}
impl Index {
    fn bank128(&self, c: &Connection, cancel: &AtomicBool) -> Result<Arc<Vec<Row>>> {
        let rev = c
            .query_row(
                "SELECT epoch,(SELECT epoch FROM dsp.timbre_meta) FROM info",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db_error)?;
        let mut cache = self.style_bank.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bank) = &*cache
            && bank.stamp == rev
        {
            return Ok(bank.rows.clone());
        }
        *cache = None;
        let mut stmt = c
            .prepare(
                "SELECT e.id,e.expected,e.data,e.quiet FROM embeddings e JOIN dsp.sounds d
            ON e.id=d.id AND e.stamp=d.stamp AND e.mtime=d.mtime AND e.expected*?1=length(d.heads)
            WHERE length(data)>0 ORDER BY e.id",
            )
            .map_err(db_error)?;
        let mut result = stmt.query([codec::FULL as i64]).map_err(db_error)?;
        let mut rows = Vec::new();
        while let Some(r) = result.next().map_err(db_error)? {
            check(cancel)?;
            let id = r.get(0).map_err(db_error)?;
            let expected = r.get::<_, u32>(1).map_err(db_error)? as usize;
            let data = r
                .get_ref(2)
                .map_err(db_error)?
                .as_blob()
                .map_err(|_| invalid())?;
            let omitted = quiet_slots(
                r.get_ref(3)
                    .map_err(db_error)?
                    .as_blob()
                    .map_err(|_| invalid())?,
                expected,
            )?;
            if !data.len().is_multiple_of(WIDTH) || data.len() / WIDTH + omitted.len() > expected {
                return Err(invalid());
            }
            rows.try_reserve(data.len() / WIDTH)
                .map_err(|_| invalid())?;
            for chunk in data.chunks_exact(WIDTH) {
                let values = std::array::from_fn(|i| chunk[i] as i8);
                if !values.contains(&127) && !values.contains(&-127) || values.contains(&i8::MIN) {
                    return Err(invalid());
                }
                rows.push(Row {
                    id,
                    inv: inv(&values),
                    values,
                });
            }
        }
        let rows = Arc::new(rows);
        *cache = Some(Bank {
            stamp: rev,
            rows: rows.clone(),
        });
        Ok(rows)
    }
    /// An indexed library seed needs no model, including on a CPU-only browsing client.
    pub fn style_seed(
        &self,
        db: &dyn DataProvider,
        item: &Reference,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<api::Seed> {
        let row = if self.style_path().try_exists()? {
            indexed(&self.style_reader()?, item.id)?
        } else {
            None
        };
        let fd = verified_file(
            db,
            item.id,
            &item.stamp,
            row.as_ref().map(|r| r.mtime),
            &open,
        )?;
        if let Some(row) = row
            && row.key == item.stamp
            && !row.vectors.is_empty()
        {
            if item.range == Range::default() {
                return Ok(api::Seed::Indexed(
                    row.vectors.into_iter().take(16).collect(),
                ));
            }
            if let Some(v) = row.vector(item.range) {
                return Ok(api::Seed::Indexed(vec![v.clone()]));
            }
        }
        Ok(api::Seed::Spectra(audiolib_audio::timbre::style::inputs(
            fd, item.range, 16, cancel,
        )?))
    }
    /// Independent cosine retrieval, with a bounded second hop and no DSP score mixing.
    pub fn style_search(
        &self,
        db: &dyn DataProvider,
        q: &api::Search,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<Vec<Hit>> {
        self.style_within(db, q, open, cancel, search::Candidates::default())
    }
    pub(super) fn style_within(
        &self,
        db: &dyn DataProvider,
        q: &api::Search,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
        mut candidates: search::Candidates<'_>,
    ) -> Result<Vec<Hit>> {
        q.validate()?;
        check(cancel)?;
        if !self.style_path().try_exists()? {
            return Err(fail_index());
        }
        for item in &q.exclude {
            verified_file(db, item.id, &item.stamp, None, &open)?;
            candidates.omit.push(item.id);
        }
        let mut c = self.style_reader()?;
        let tx = c.transaction().map_err(db_error)?;
        let rows = self.bank128(&tx, cancel)?;
        if rows.is_empty() {
            return Err(fail_index());
        }
        let n = (q.limit * 2).max(50);
        let mut features = q.vectors.clone();
        let mut selected = best_files(&rows, &features, n, cancel, &candidates)?;
        if q.explore && !selected.is_empty() {
            features.clear();
            for &i in selected.iter().take(q.limit.max(3)) {
                candidates.seen.push(rows[i].id);
            }
            // Count usable files, not just vector rows. Reserve a fourth valid file
            // (or the last available one in a small library) for the second hop.
            let mut usable = Vec::with_capacity(4);
            for &i in &selected {
                check(cancel)?;
                let r = &rows[i];
                let Some(record) = indexed(&tx, r.id)? else {
                    continue;
                };
                if verified_file(db, r.id, &record.key, Some(record.mtime), &open).is_err() {
                    continue;
                }
                usable.push(r);
                if usable.len() == 4 {
                    break;
                }
            }
            if usable.len() < 2 {
                return Ok(vec![]);
            }
            usable.pop();
            for r in usable {
                features.push(Vector(r.values.to_vec()));
                candidates.omit.push(r.id);
            }
            selected = best_files(&rows, &features, n, cancel, &candidates)?;
            selected.sort_by_key(|&i| candidates.seen.contains(&rows[i].id));
        }
        let mut hits = vec![];
        for i in selected {
            check(cancel)?;
            let id = rows[i].id;
            let Some(indexed) = indexed(&tx, id)? else {
                continue;
            };
            if q.group_files
                && verified_file(db, id, &indexed.key, Some(indexed.mtime), &open).is_err()
            {
                continue;
            }
            let mut matches = vec![];
            let mut scores = std::collections::HashMap::new();
            let reps = indexed
                .events
                .iter()
                .filter(|e| e.ordinal == e.representative);
            let representatives = reps.clone().count() as u32;
            let available = reps
                .enumerate()
                .filter_map(|(i, rep)| indexed.quiet.binary_search(&i).is_err().then_some(rep));
            for (rep, v) in available.zip(&indexed.vectors) {
                let best = features
                    .iter()
                    .map(|q| dot(&q.0, &v.0) * inv(&q.0) * inv(&v.0))
                    .fold(-1f32, f32::max);
                scores.insert(rep.ordinal, ((1. + best) * 0.5).clamp(0., 1.));
            }
            for item in &indexed.events {
                if let Some(&score) = scores.get(&item.representative) {
                    matches.push(Match {
                        ordinal: item.ordinal,
                        representative: item.representative,
                        range: item.event.range,
                        score,
                        semitones: 0,
                        tone: item.event.feature.tone,
                    });
                }
            }
            matches.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| {
                        (a.ordinal != a.representative).cmp(&(b.ordinal != b.representative))
                    })
                    .then(a.ordinal.cmp(&b.ordinal))
            });
            matches.truncate(timbre::MAX_HITS);
            if matches.is_empty() {
                continue;
            }
            let hit = Hit {
                id,
                stamp: indexed.key,
                rate: indexed.rate,
                events: indexed.events.len() as u32,
                representatives,
                matches,
            };
            hits.push((hit, indexed.mtime));
            if q.group_files && hits.len() == q.limit {
                break;
            }
        }
        drop(tx);
        search::verified_top(
            hits,
            q.group_files,
            q.limit,
            &candidates.seen,
            cancel,
            |hit, mtime| {
                Ok(q.group_files
                    || verified_file(db, hit.id, &hit.stamp, Some(mtime), &open).is_ok())
            },
        )
    }
}
fn fail_index() -> Error {
    Error::Validation("Build the Style 128 index first / 请先建立 Style 128 索引".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "opt-in million-vector ranking benchmark"]
    fn style_million() {
        let mut seed = 42u64;
        let rows: Vec<_> = (1..=1_000_000)
            .map(|id| {
                let values = std::array::from_fn(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (seed >> 56) as i8
                });
                Row {
                    id,
                    inv: inv(&values),
                    values,
                }
            })
            .collect();
        for count in [1, 3, 16] {
            let mut timings = vec![];
            for i in 0..30 {
                let vectors: Vec<_> = (0..count)
                    .map(|k| Vector(rows[i * 100 + k].values.to_vec()))
                    .collect();
                let start = std::time::Instant::now();
                let winners = best_files(
                    &rows,
                    &vectors,
                    60,
                    &false.into(),
                    &search::Candidates::default(),
                )
                .unwrap();
                timings.push(start.elapsed().as_micros());
                assert!(winners.contains(&(i * 100)));
            }
            timings.sort_unstable();
            println!(
                "Style 128 | 1000000 rows | {} bytes/row | {count} seeds | n=30 | P50 {} us P95 {} us",
                std::mem::size_of::<Row>(),
                timings[14],
                timings[28]
            );
        }
    }
    #[test]
    fn v2_partial_upgrade_preserves_data_and_rejects_malformed_quiet_positions() {
        let root = tempfile::tempdir().unwrap();
        let db = SqliteProvider::open(&root.path().join("library.db")).unwrap();
        let idx = db.timbre(None).unwrap();
        let old = Connection::open(idx.style_path()).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        old.execute_batch(UPGRADE).unwrap();
        old.pragma_update(None, "application_id", APP).unwrap();
        old.pragma_update(None, "user_version", 2).unwrap();
        old.execute(
            "INSERT INTO info VALUES(?1,?2,?3,11)",
            params![idx.owner, api::active_model(), timbre::VERSION],
        )
        .unwrap();
        old.execute(
            "INSERT INTO embeddings (id,stamp,mtime,expected,data) VALUES(1,'before',44,4,?1)",
            [vec![127u8; WIDTH]],
        )
        .unwrap();
        drop(old);
        let before = std::fs::read(idx.style_path()).unwrap();
        assert!(
            matches!(idx.style_status(),Err(Error::Validation(ref message)) if message.starts_with("INDEX_UPGRADE_REQUIRED"))
        );
        assert_eq!(std::fs::read(idx.style_path()).unwrap(), before);
        let conn = idx.style_connection().unwrap();
        let (raw, quiet, epoch): (Vec<u8>, Vec<u8>, i64) = conn
            .query_row(
                "SELECT data,quiet,epoch FROM embeddings,info WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(raw, vec![127u8; WIDTH]);
        assert!(quiet.is_empty());
        assert_eq!(epoch, 11);
        for bad in [&[1u8][..], &[4, 0], &[1, 0, 1, 0], &[2, 0, 1, 0]] {
            assert!(quiet_slots(bad, 4).is_err());
        }
    }
    #[test]
    fn schema_upgrade_preserves_vectors_and_rejects_unknown_versions() {
        let root = tempfile::tempdir().unwrap();
        let db = SqliteProvider::open(&root.path().join("library.db")).unwrap();
        let index = db.timbre(None).unwrap();
        let old = Connection::open(index.style_path()).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        old.pragma_update(None, "application_id", APP).unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        old.execute(
            "INSERT INTO info VALUES(?1,?2,?3,7)",
            params![index.owner, api::active_model(), timbre::VERSION],
        )
        .unwrap();
        old.execute(
            "INSERT INTO embeddings VALUES(5,'id',55,1,?1)",
            [vec![127u8; 128]],
        )
        .unwrap();
        drop(old);
        index.upgrade_style().unwrap();
        let c = index.style_connection().unwrap();
        let saved: Vec<u8> = c
            .query_row(
                "SELECT data FROM embeddings WHERE id=5 AND token IS NULL AND quota=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(saved, vec![127; 128]);
        c.pragma_update(None, "user_version", 99).unwrap();
        drop(c);
        assert!(index.style_status().is_err());
        assert!(index.control(timbre::Action::Status).is_ok());
        assert_eq!(
            Connection::open(index.style_path())
                .unwrap()
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            99
        );
    }
}
