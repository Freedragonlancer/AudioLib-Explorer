// crates/audiolib-db/src/timbre/store.rs
//! Transactional, identity-checked migrations for disposable client and server indexes.
use super::*;
use rusqlite::{OpenFlags, TransactionBehavior};
pub(super) type Update = (i64, String, u32, Option<(i64, u64, codec::Encoded)>);
const APP: i64 = 0x414c544d;
const SCHEMA: i64 = 3;
const BASE:&str="CREATE TABLE timbre_meta(owner TEXT PRIMARY KEY, feature INTEGER NOT NULL,epoch INTEGER NOT NULL) WITHOUT ROWID;
    CREATE TABLE sounds(id INTEGER PRIMARY KEY,stamp TEXT NOT NULL,mtime INTEGER NOT NULL,
      rate INTEGER NOT NULL,frames INTEGER NOT NULL,heads BLOB NOT NULL);";
fn reject() -> Error {
    Error::Database("Unexpected acoustic index identity or schema".into())
}
fn check(conn: &Connection, owner: &str, version: i64) -> Result<u32> {
    if version > SCHEMA {
        return Err(Error::NewerDatabase {
            what: "audio index".into(),
            found: version,
            supported: SCHEMA,
        });
    }
    if !(1..=SCHEMA).contains(&version)
        || conn
            .pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))
            .map_err(db_error)?
            != APP
    {
        return Err(reject());
    }
    let extra:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') OR (type='table' AND name NOT IN ('timbre_meta','sounds') AND name NOT LIKE 'sqlite_%'))",[],|r|r.get(0)).map_err(db_error)?;
    if extra {
        return Err(reject());
    }
    let (id, feature, count): (String, u32, i64) = conn
        .query_row("SELECT owner,feature,count(*) FROM timbre_meta", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(db_error)?;
    if id != owner || count != 1 {
        return Err(reject());
    }
    if feature > timbre::VERSION {
        return Err(Error::NewerDatabase {
            what: "audio features".into(),
            found: feature as i64,
            supported: timbre::VERSION as i64,
        });
    }
    let meta = conn
        .prepare("SELECT * FROM timbre_meta LIMIT 0")
        .map_err(db_error)?;
    let names = [
        "owner",
        "feature",
        "epoch",
        "enabled",
        "files",
        "head_bytes",
        "tail_bytes",
    ];
    if meta.column_names() != names[..if version < 3 { 3 } else { 7 }] {
        return Err(reject());
    }
    if version == 3 && feature == timbre::VERSION {
        let valid: bool = conn.query_row(
            "SELECT epoch >= 0 AND enabled IN (0,1) AND files >= 0 AND head_bytes >= 0 AND tail_bytes >= 0
             AND head_bytes % ?1 = 0 AND tail_bytes % ?2 = 0 FROM timbre_meta",
            params![codec::FULL as i64, codec::DELTA as i64], |r| r.get(0)).map_err(db_error)?;
        if !valid {
            return Err(reject());
        }
    }
    let fields = conn
        .prepare("SELECT * FROM sounds LIMIT 0")
        .map_err(db_error)?;
    let names = ["id", "stamp", "mtime", "rate", "frames", "heads", "tails"];
    if fields.column_names() != names[..if version == 1 { 6 } else { 7 }] {
        return Err(reject());
    }
    Ok(feature)
}
fn schema(conn: &Connection) -> Result<i64> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(db_error)
}
pub(super) fn bump(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE timbre_meta SET epoch=epoch+1", [])
        .map_err(db_error)?;
    Ok(())
}
impl Index {
    fn connect(&self, create: bool) -> Result<Connection> {
        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        if create {
            flags |= OpenFlags::SQLITE_OPEN_CREATE
        }
        let conn = Connection::open_with_flags(&self.path, flags).map_err(db_error)?;
        conn.busy_timeout(Duration::from_secs(3))
            .map_err(db_error)?;
        conn.pragma_update(None, "trusted_schema", false)
            .map_err(db_error)?;
        Ok(conn)
    }
    pub(super) fn prepare(&self) -> Result<()> {
        let new = !self.path.try_exists()?;
        let mut conn = self.connect(new)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut v = schema(&tx)?;
        if v == 0 && new {
            if tx
                .query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(db_error)?
                != 0
                || tx
                    .pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))
                    .map_err(db_error)?
                    != 0
            {
                return Err(reject());
            }
            tx.execute_batch(BASE).map_err(db_error)?;
            tx.pragma_update(None, "application_id", APP)
                .map_err(db_error)?;
            tx.execute(
                "INSERT INTO timbre_meta VALUES(?1,?2,0)",
                params![self.owner, timbre::VERSION],
            )
            .map_err(db_error)?;
            v = 1;
        }
        let feature = check(&tx, &self.owner, v)?;
        if v == 1 {
            tx.execute_batch("ALTER TABLE sounds ADD COLUMN tails BLOB NOT NULL DEFAULT X'';")
                .map_err(db_error)?;
        }
        if v < 3 {
            tx.execute_batch("ALTER TABLE timbre_meta ADD COLUMN enabled INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE timbre_meta ADD COLUMN files INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE timbre_meta ADD COLUMN head_bytes INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE timbre_meta ADD COLUMN tail_bytes INTEGER NOT NULL DEFAULT 0;
                UPDATE timbre_meta SET enabled=EXISTS(SELECT 1 FROM sounds), files=(SELECT count(*) FROM sounds),
                head_bytes=(SELECT coalesce(sum(length(heads)),0) FROM sounds),
                tail_bytes=(SELECT coalesce(sum(length(tails)),0) FROM sounds);").map_err(db_error)?;
            tx.pragma_update(None, "user_version", SCHEMA)
                .map_err(db_error)?;
        }
        // v1 has no residuals: retaining its sparse ordinals would silently drop variants.
        // An older build may treat enabled as permanent consent. A new job always needs a fresh opt-in.
        tx.execute("UPDATE timbre_meta SET enabled=0 WHERE enabled<>0", [])
            .map_err(db_error)?;
        if v == 1 || feature != timbre::VERSION {
            tx.execute("DELETE FROM sounds", []).map_err(db_error)?;
            tx.execute(
                "UPDATE timbre_meta SET feature=?1,epoch=epoch+1,files=0,head_bytes=0,tail_bytes=0",
                [timbre::VERSION],
            )
            .map_err(db_error)?;
        }
        check(&tx, &self.owner, schema(&tx)?)?;
        tx.commit().map_err(db_error)?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")
            .map_err(db_error)?;
        Ok(())
    }
    pub(super) fn read_connection(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db_error)?;
        conn.busy_timeout(Duration::from_secs(3))
            .map_err(db_error)?;
        conn.pragma_update(None, "trusted_schema", false)
            .map_err(db_error)?;
        let version = schema(&conn)?;
        if check(&conn, &self.owner, version)? != timbre::VERSION || version != SCHEMA {
            return Err(Error::Validation(
                "INDEX_UPGRADE_REQUIRED: DSP index needs an explicit build".into(),
            ));
        }
        Ok(conn)
    }
    pub(super) fn connection(&self) -> Result<Connection> {
        let conn = self.connect(false)?;
        if schema(&conn)? != SCHEMA || check(&conn, &self.owner, SCHEMA)? != timbre::VERSION {
            return Err(reject());
        }
        Ok(conn)
    }
    /// Legacy bit retained for format compatibility. It no longer authorizes background scans.
    pub fn enabled(&self) -> Result<bool> {
        self.read_connection()?
            .query_row("SELECT enabled FROM timbre_meta", [], |r| r.get(0))
            .map_err(db_error)
    }
    pub(super) fn counts(&self, p: &mut Progress) -> Result<()> {
        let conn = self.read_connection()?;
        let (n, h, t): (i64, i64, i64) = conn
            .query_row(
                "SELECT files,head_bytes,tail_bytes FROM timbre_meta",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(db_error)?;
        p.indexed = n as u64;
        p.representatives = h as u64 / codec::FULL as u64;
        p.events = p.representatives + t as u64 / codec::DELTA as u64;
        Ok(())
    }
}

/// Maintain counters in the same transaction, without reading audio blobs for status polling.
pub(super) fn remove(conn: &Connection, id: i64) -> Result<usize> {
    let old = conn
        .query_row(
            "DELETE FROM sounds WHERE id=?1 RETURNING length(heads),length(tails)",
            [id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    if let Some((h, t)) = old {
        conn.execute("UPDATE timbre_meta SET files=files-1,head_bytes=head_bytes-?1,tail_bytes=tail_bytes-?2",params![h,t]).map_err(db_error)?;
    }
    Ok(usize::from(old.is_some()))
}
