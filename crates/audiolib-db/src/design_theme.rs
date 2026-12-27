// crates/audiolib-db/src/design_theme.rs
//! Additive library extension. Built-in SQL keeps legacy Metadata writers safe.
use super::*;
use audiolib_core::design_theme::*;
use rusqlite::TransactionBehavior;
use sha2::{Digest, Sha256};

const OBJECTS:&[(&str,&str,&str,&str)]=&[
 ("design_themes","table","design_themes","CREATE TABLE design_themes(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL COLLATE NOCASE UNIQUE)"),
 ("design_theme_members","table","design_theme_members","CREATE TABLE design_theme_members(theme_id TEXT NOT NULL REFERENCES design_themes(id) ON DELETE CASCADE,audio_id INTEGER NOT NULL REFERENCES audio_files(id) ON DELETE CASCADE,added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,PRIMARY KEY(theme_id,audio_id)) WITHOUT ROWID"),
 ("design_theme_by_audio","index","design_theme_members","CREATE INDEX design_theme_by_audio ON design_theme_members(audio_id,theme_id)"),
 ("design_theme_star","trigger","design_theme_members","CREATE TRIGGER design_theme_star AFTER INSERT ON design_theme_members BEGIN
 UPDATE audio_files SET favorite=1 WHERE id=NEW.audio_id AND favorite IS NOT 1; END"),
 ("design_theme_unstar","trigger","design_theme_members","CREATE TRIGGER design_theme_unstar AFTER DELETE ON design_theme_members WHEN NOT EXISTS(SELECT 1 FROM design_theme_members WHERE audio_id=OLD.audio_id) BEGIN
 UPDATE audio_files SET favorite=0 WHERE id=OLD.audio_id AND favorite IS NOT 0; END"),
 ("design_theme_legacy_add","trigger","audio_files","CREATE TRIGGER design_theme_legacy_add AFTER UPDATE OF favorite ON audio_files WHEN NEW.favorite=1 AND NOT EXISTS(SELECT 1 FROM design_theme_members WHERE audio_id=NEW.id) BEGIN
 INSERT INTO design_theme_members(theme_id,audio_id) VALUES('00000000-0000-0000-0000-000000000001',NEW.id); END"),
 ("design_theme_legacy_insert","trigger","audio_files","CREATE TRIGGER design_theme_legacy_insert AFTER INSERT ON audio_files WHEN NEW.favorite=1 BEGIN
 INSERT INTO design_theme_members(theme_id,audio_id) VALUES('00000000-0000-0000-0000-000000000001',NEW.id); END"),
 ("design_theme_legacy_remove","trigger","audio_files","CREATE TRIGGER design_theme_legacy_remove AFTER UPDATE OF favorite ON audio_files WHEN NEW.favorite=0 AND OLD.favorite=1 BEGIN
 SELECT RAISE(ABORT,'Use the design theme menu or agent theme remove to remove custom favorites') WHERE EXISTS(SELECT 1 FROM design_theme_members WHERE audio_id=NEW.id AND theme_id<>'00000000-0000-0000-0000-000000000001');
 DELETE FROM design_theme_members WHERE audio_id=NEW.id; END"),
];

fn installed(c: &Connection) -> Result<bool> {
    let mut count = 0;
    for &(name, kind, table, sql) in OBJECTS {
        if schema::definition::matches_sql(c, name, kind, table, sql)? {
            count += 1;
        } else if c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=? COLLATE NOCASE)",
                [name],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
        {
            return Err(Error::Validation(format!(
                "Unknown design theme object: {name}"
            )));
        }
    }
    if count == 0 {
        return Ok(false);
    }
    if count != OBJECTS.len()
        || !c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM design_themes WHERE id=?)",
                [DEFAULT_THEME],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(Error::Validation(
            "Incomplete design theme extension".into(),
        ));
    }
    Ok(true)
}

/// Compression is compatible only with the exact built-in triggers, never a
/// same-named extension that could inspect raw Metadata storage.
pub(super) fn owns_trigger(name: &str, table: &str, sql: &str) -> bool {
    OBJECTS.iter().any(|&(n, kind, t, definition)| {
        kind == "trigger"
            && name == n
            && table == t
            && schema::definition::equivalent(sql, definition)
    })
}

pub(super) fn ensure(c: &Connection) -> Result<()> {
    if installed(c)? {
        return Ok(());
    }
    let tx = rusqlite::Transaction::new_unchecked(c, TransactionBehavior::Immediate)
        .map_err(db_error)?;
    install_in_transaction(&tx)?;
    tx.commit().map_err(db_error)
}

/// Called on the owned migration candidate before its final schema and data digests.
pub(super) fn install_in_transaction(tx: &Connection) -> Result<()> {
    if !installed(tx)? {
        for &(_, _, _, sql) in OBJECTS {
            tx.execute_batch(sql).map_err(db_error)?;
        }
        tx.execute(
            "INSERT INTO design_themes VALUES(?,?)",
            [DEFAULT_THEME, DEFAULT_THEME_NAME],
        )
        .map_err(db_error)?;
        tx.execute("INSERT INTO design_theme_members(theme_id,audio_id) SELECT ?,id FROM audio_files WHERE favorite=1",[DEFAULT_THEME]).map_err(db_error)?;
    }
    Ok(())
}

/// A source without labels can gain only Default and its exact original stars.
pub(super) fn pristine_backfill(conn: &Connection) -> Result<bool> {
    if !installed(conn)? {
        return Ok(false);
    }
    conn.query_row(
        "SELECT (SELECT count(*) FROM design_themes)=1
         AND EXISTS(SELECT 1 FROM design_themes WHERE id=?1 AND name=?2 COLLATE BINARY)
         AND NOT EXISTS(SELECT 1 FROM design_theme_members m LEFT JOIN audio_files a ON a.id=m.audio_id
            WHERE m.theme_id<>?1 OR a.favorite IS NOT 1)
         AND NOT EXISTS(SELECT 1 FROM audio_files a WHERE a.favorite=1
            AND NOT EXISTS(SELECT 1 FROM design_theme_members m WHERE m.audio_id=a.id AND m.theme_id=?1))",
        [DEFAULT_THEME,DEFAULT_THEME_NAME], |row| row.get(0),
    ).map_err(db_error)
}

fn label(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String)> {
    let id: String = row.get(0)?;
    // Old libraries and read-only snapshots retain the same reserved UUID.
    let name = if id == DEFAULT_THEME {
        DEFAULT_THEME_NAME.to_owned()
    } else {
        row.get(1)?
    };
    Ok((id, name))
}

pub(super) fn favorite_labels(
    provider: &SqliteProvider,
    audio: i64,
) -> Result<Vec<(String, String)>> {
    // The audio-first index avoids computing counts for the entire picker on hover.
    let c = provider.reader()?;
    let mut stmt = c
        .prepare_cached(
            "SELECT t.id,t.name FROM design_theme_members m
             JOIN design_themes t ON t.id=m.theme_id WHERE m.audio_id=?1
             ORDER BY t.id<>?2,t.name COLLATE NOCASE",
        )
        .map_err(db_error)?;
    stmt.query_map(params![audio, DEFAULT_THEME], label)
        .map_err(db_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)
}

pub(super) fn members_in(provider: &SqliteProvider, label: &str, ids: &[i64]) -> Result<Vec<i64>> {
    validate_id(label)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // Probe only the supplied identities against the membership index. One
    // statement keeps the read consistent even across SQLite's parameter limit.
    let ids = serde_json::to_string(ids).map_err(|e| Error::Validation(e.to_string()))?;
    let c = provider.reader()?;
    let mut stmt = c
        .prepare_cached(
            "SELECT item.value FROM json_each(?1) item
         WHERE EXISTS (SELECT 1 FROM design_theme_members
                       WHERE theme_id=?2 AND audio_id=item.value)
         ORDER BY item.key",
        )
        .map_err(db_error)?;
    stmt.query_map(params![ids, label], |row| row.get(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)
}

pub(super) fn list(provider: &SqliteProvider, audio: Option<i64>) -> Result<Vec<DesignTheme>> {
    let c = provider.reader()?;
    if !installed(&c)? {
        return Err(Error::Validation(
            "Design themes require an upgraded library or server".into(),
        ));
    }
    let mut stmt = c
        .prepare(
            "SELECT t.id,t.name,(SELECT COUNT(*) FROM design_theme_members WHERE theme_id=t.id),
 EXISTS(SELECT 1 FROM design_theme_members WHERE theme_id=t.id AND audio_id=?1)
 FROM design_themes t ORDER BY t.id<>?2,t.name COLLATE NOCASE",
        )
        .map_err(db_error)?;
    stmt.query_map(params![audio, DEFAULT_THEME], |r| {
        let (id, name) = label(r)?;
        Ok(DesignTheme {
            id,
            name,
            count: r.get::<_, i64>(2)? as u64,
            contains: r.get(3)?,
        })
    })
    .map_err(db_error)?
    .collect::<rusqlite::Result<_>>()
    .map_err(db_error)
}

fn require_theme(c: &Connection, id: &str) -> Result<()> {
    validate_id(id)?;
    if !c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM design_themes WHERE id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?
    {
        return Err(Error::NotFound(format!("Design theme {id}")));
    }
    Ok(())
}

// No limit, offset or cursor. The same parameterized predicate drives the visible
// page and this ID-only pass, including folder, FTS5, album and path scopes.
fn selection(
    c: &Connection,
    tokenizer: &Jieba,
    derived: bool,
    target: &ThemeTarget,
    request: &SearchRequest,
) -> Result<(String, Vec<Value>, ThemePreview)> {
    request.validate()?;
    validate_id(&target.id)?;
    if target.create_name.is_none() {
        require_theme(c, &target.id)?;
    }
    let SearchSql {
        from,
        conditions,
        mut values,
    } = search_sql(c, tokenizer, request, true, derived)?;
    let sql = format!(
        "SELECT DISTINCT af.id FROM {from} WHERE {}",
        conditions.join(" AND ")
    );
    let mut stmt=c.prepare(&format!("WITH matches AS ({sql}) SELECT id,EXISTS(SELECT 1 FROM design_theme_members WHERE theme_id=? AND audio_id=matches.id) FROM matches ORDER BY id")).map_err(db_error)?;
    values.push(Value::Text(target.id.clone()));
    let mut rows = stmt.query(params_from_iter(&values)).map_err(db_error)?;
    let mut total = 0;
    let mut existing = 0;
    let mut digest = Sha256::new();
    digest.update(target.id.as_bytes());
    while let Some(row) = rows.next().map_err(db_error)? {
        let id: i64 = row.get(0).map_err(db_error)?;
        let member: u8 = row.get(1).map_err(db_error)?;
        digest.update(id.to_le_bytes());
        digest.update([member]);
        total += 1;
        existing += u64::from(member);
    }
    drop(rows);
    values.pop();
    Ok((
        sql,
        values,
        ThemePreview {
            total,
            existing,
            fingerprint: format!("{:x}", digest.finalize()),
        },
    ))
}

pub(super) fn preview(
    provider: &SqliteProvider,
    target: &ThemeTarget,
    request: &SearchRequest,
    cancel: Arc<AtomicBool>,
) -> Result<ThemePreview> {
    let mut conn = provider.search_reader(Some(cancel.clone()))?;
    let tx = conn.transaction().map_err(db_error)?;
    let (_, _, preview) = selection(
        &tx,
        &provider.tokenizer,
        provider.derived_tags.load(Ordering::Acquire),
        target,
        request,
    )?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    Ok(preview)
}

fn create(c: &Connection, id: &str, name: &str) -> Result<()> {
    c.execute(
        "INSERT INTO design_themes(id,name) VALUES(?,?)",
        params![id, name.trim()],
    )
    .map_err(db_error)?;
    Ok(())
}

fn change(
    c: &mut Connection,
    tokenizer: &Jieba,
    derived: bool,
    action: &ThemeChange,
    expected_report: Option<&ThemeReport>,
) -> Result<ThemeReport> {
    action.validate()?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if !installed(&tx)? {
        return Err(Error::Validation("Design themes unavailable".into()));
    }
    let id = action.id();
    let mut report = ThemeReport {
        id: id.into(),
        ..Default::default()
    };
    match action {
        ThemeChange::Create { name, .. } => {
            create(&tx, id, name)?;
            report.changed = 1;
        }
        ThemeChange::Rename { name, .. } => {
            require_theme(&tx, id)?;
            report.changed = tx
                .execute(
                    "UPDATE design_themes SET name=? WHERE id=? AND name<>? COLLATE BINARY",
                    params![name.trim(), id, name.trim()],
                )
                .map_err(db_error)? as u64;
        }
        ThemeChange::Delete { .. } => {
            require_theme(&tx, id)?;
            tx.execute("INSERT INTO design_theme_members(theme_id,audio_id) SELECT ?1,m.audio_id FROM design_theme_members m WHERE m.theme_id=?2 AND NOT EXISTS(SELECT 1 FROM design_theme_members other WHERE other.audio_id=m.audio_id AND other.theme_id<>?2)",params![DEFAULT_THEME,id]).map_err(db_error)?;
            tx.execute("DELETE FROM design_theme_members WHERE theme_id=?", [id])
                .map_err(db_error)?;
            report.changed = tx
                .execute("DELETE FROM design_themes WHERE id=?", [id])
                .map_err(db_error)? as u64;
        }
        ThemeChange::Add { .. } | ThemeChange::Remove { .. } => {
            if let ThemeChange::Add { target, .. } = action
                && let Some(name) = &target.create_name
            {
                create(&tx, id, name)?;
            }
            require_theme(&tx, id)?;
            let add = matches!(action, ThemeChange::Add { .. });
            let mut exists = tx
                .prepare("SELECT EXISTS(SELECT 1 FROM audio_files WHERE id=?)")
                .map_err(db_error)?;
            let mut edit=tx.prepare(if add{"INSERT INTO design_theme_members(theme_id,audio_id) VALUES(?,?) ON CONFLICT DO NOTHING"}else{"DELETE FROM design_theme_members WHERE theme_id=? AND audio_id=?"}).map_err(db_error)?;
            for audio in action.ids() {
                if !exists
                    .query_row([audio], |r| r.get::<_, bool>(0))
                    .map_err(db_error)?
                {
                    return Err(Error::NotFound(format!("Audio {audio}")));
                }
                report.changed += edit.execute(params![id, audio]).map_err(db_error)? as u64;
            }
            report.skipped = action.ids().len() as u64 - report.changed;
        }
        ThemeChange::AddSearch {
            target,
            request,
            expected,
        } => {
            let (sql, mut values, preview) = selection(&tx, tokenizer, derived, target, request)?;
            if &preview != expected {
                return Err(Error::Validation(
                    "Search results changed. Refresh and confirm again.".into(),
                ));
            }
            if let Some(name) = &target.create_name {
                create(&tx, id, name)?;
            }
            values.push(Value::Text(id.into()));
            // Materialize before triggers update the favorite projection.
            let statement = format!(
                "WITH matched AS MATERIALIZED ({sql}) INSERT INTO design_theme_members(theme_id,audio_id) SELECT ?{},id FROM matched WHERE 1 ON CONFLICT DO NOTHING",
                values.len()
            );
            report.changed = tx
                .execute(&statement, params_from_iter(values))
                .map_err(db_error)? as u64;
            report.skipped = preview.existing;
            if report.changed + report.skipped != preview.total {
                return Err(Error::Validation("Inconsistent theme membership".into()));
            }
        }
    }
    if expected_report.is_some_and(|expected| expected != &report) {
        return Err(Error::Validation("Theme cache diverged".into()));
    }
    tx.commit().map_err(db_error)?;
    Ok(report)
}

pub(super) fn apply(provider: &SqliteProvider, action: &ThemeChange) -> Result<ThemeReport> {
    let mut writer = provider.writer()?;
    change(
        &mut writer,
        &provider.tokenizer,
        provider.derived_tags.load(Ordering::Acquire),
        action,
        None,
    )
}

impl SqliteProvider {
    /// Replay a validated, revision-matched server operation only on the owned cache.
    pub fn apply_snapshot_theme(
        path: &Path,
        action: &ThemeChange,
        report: &ThemeReport,
    ) -> Result<()> {
        Self::with_snapshot_annotation(path, |conn| {
            let tokenizer = load_tokenizer();
            schema::register_tokenizer(conn, tokenizer.clone())?;
            let derived = schema::source_tags_ready(conn)?;
            change(conn, &tokenizer, derived, action, Some(report))?;
            Ok(())
        })
    }

    pub(super) fn with_snapshot_annotation(
        path: &Path,
        apply: impl FnOnce(&mut Connection) -> Result<()>,
    ) -> Result<()> {
        let _administration = management::AdministrationLease::shared(path)?;
        let _upgrade = management::SearchUpgradeLease::acquire(path, false)?;
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(db_error)?;
        schema::ensure_ready(&conn)?;
        schema::validate_library_identity(&conn)?;
        match conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map_err(db_error)?
        {
            9 => snapshot_schema9::validate_read(&conn)?,
            8 if schema::readable_format_ready(&conn)? => {}
            _ => return Err(Error::Validation("Unsupported annotation cache".into())),
        }
        conn.execute_batch("PRAGMA foreign_keys=ON;")
            .map_err(db_error)?;
        apply(&mut conn)
    }
}
