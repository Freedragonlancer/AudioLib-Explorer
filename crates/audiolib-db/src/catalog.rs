// crates/audiolib-db/src/catalog.rs
//! Group the full matching set before traversing the directory closure.
use super::*;
use audiolib_core::catalog::{CatalogHit, CatalogPage, CatalogQuery};

// SQLite can only prove a partial index applies when this constant predicate
// is visible while preparing the query. User-supplied values stay bound.
const WAV: &str = "substr(af.filename,-4) COLLATE NOCASE IN ('.wav','.bwf')";

const INDEX: &str = "idx_audiolib_catalog_wav";

fn index_sql(if_missing: bool) -> String {
    let guard = if if_missing { "IF NOT EXISTS " } else { "" };
    let extensions = WAV.replace("af.filename", "filename");
    format!(
        "CREATE INDEX {guard}{INDEX}
         ON audio_files(folder_id,album_id)
         WHERE missing=0 AND folder_id IS NOT NULL AND album_id IS NOT NULL AND {extensions}"
    )
}

/// Build once on an admitted writer. Older, read-only snapshots need no repair.
pub(super) fn ensure_index(conn: &Connection) -> Result<()> {
    conn.execute_batch(&index_sql(true)).map_err(db_error)
}

pub(super) fn groups(
    provider: &SqliteProvider,
    query: &CatalogQuery,
    cancel: Arc<AtomicBool>,
) -> Result<CatalogPage> {
    query.validate()?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let c = provider.search_reader(Some(cancel.clone()))?;
    let mut request = query.search.clone();
    let wav = std::mem::take(&mut request.filters.wav_only);
    // A count needs no BM25 order. Let SQLite intersect the FTS row IDs with
    // the catalog index instead of forcing a wide audio lookup per match.
    let text = if !request.query.trim().is_empty()
        && matches!(request.scope, SearchScope::Main | SearchScope::Filename)
    {
        let text = compile_request_query(&provider.tokenizer, &request)?;
        request.query.clear();
        Some(text)
    } else {
        None
    };
    let SearchSql {
        mut from,
        mut conditions,
        mut values,
    } = search_sql(
        &c,
        &provider.tokenizer,
        &request,
        true,
        provider.derived_tags.load(Ordering::Acquire),
    )?;
    if wav {
        conditions.push(WAV.into());
    }
    if let Some(text) = text {
        // For one folder and album the implicit rowid is the third index key.
        // Avoid a wide Metadata lookup per FTS hit, without forcing every
        // directory of a large subtree to repeat the same ID scan.
        if wav && request.filters.visibility == FileVisibility::Present
            && request.filters.album_id.is_some()
            && let Some(folder) = request.folder_id
            && (!request.include_subfolders || !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM folder_closure WHERE ancestor_id=? AND depth>0)",
                [folder], |r| r.get::<_,bool>(0),
            ).map_err(db_error)?)
            && schema::definition::matches_sql(&c,INDEX,"index","audio_files",&index_sql(false))?
        {
            from.push_str(&format!(" INDEXED BY {INDEX}"));
        }
        conditions
            .push("af.id IN (SELECT rowid FROM audio_search WHERE audio_search MATCH ?)".into());
        values.push(Value::Text(text));
    }
    if let Some(name) = &query.album_name {
        conditions.push(
            "af.album_id IN (SELECT id FROM albums WHERE instr(audiolib_casefold(name),?)>0)"
                .into(),
        );
        values.push(Value::Text(schema::fold_case(name.trim())));
    }
    if let Some(kind) = query.album_kind {
        conditions.push("af.album_id IN (SELECT id FROM albums WHERE kind=?)".into());
        values.push(Value::Text(
            match kind {
                audiolib_core::AlbumKind::Metadata => "metadata",
                audiolib_core::AlbumKind::Folder => "folder",
            }
            .into(),
        ));
    }
    let path_filter = "instr(audiolib_casefold(replace(folder_path,char(92),'/')),?)>0";
    let path = query
        .path
        .as_ref()
        .map(|p| Value::Text(schema::fold_case(&p.trim().replace('\\', "/"))));
    // Only apply a partial path to the displayed directory. This keeps each
    // returned scope reproducible with a plain folder ID and album ID.
    if query.depth.is_none()
        && let Some(value) = &path
    {
        conditions.push(format!(
            "af.folder_id IN (SELECT id FROM folders WHERE {path_filter})"
        ));
        values.push(value.clone());
    }
    let level = if let Some(parent) = request.folder_id {
        values.push(Value::Integer(parent));
        "(SELECT depth FROM folder_closure WHERE ancestor_id=? AND descendant_id=m.folder_id)"
    } else {
        "(SELECT count(*) FROM folder_closure WHERE descendant_id=m.folder_id)"
    };
    values.push(
        query
            .depth
            .map_or(Value::Null, |d| Value::Integer(i64::from(d))),
    );
    let visible = if query.depth.is_some()
        && let Some(value) = path
    {
        values.push(value);
        format!("WHERE {path_filter}")
    } else {
        String::new()
    };
    values.push(Value::Integer(request.limit as i64));
    values.push(Value::Integer(request.offset as i64));
    // A directory above the requested depth contributes direct files only.
    // At the cut, include its entire subtree. These groups never overlap.
    let sql = format!(
        "WITH members AS MATERIALIZED (
           SELECT af.folder_id,af.album_id,count(*) AS n FROM {from}
           WHERE {} AND af.folder_id IS NOT NULL AND af.album_id IS NOT NULL
           GROUP BY af.folder_id,af.album_id
         ), levels AS MATERIALIZED (
           SELECT m.*,{level} AS d,? AS cut FROM members m
         ), rollup AS (
           SELECT CASE WHEN d>cut THEN (SELECT ancestor_id FROM folder_closure
               WHERE descendant_id=l.folder_id AND depth=d-cut) ELSE l.folder_id END AS target,
             album_id,CASE WHEN d>=cut THEN cut ELSE d END AS lvl,
             cut IS NULL OR d<cut AS direct,sum(n) AS n
           FROM levels l GROUP BY target,album_id,lvl,direct
         ), hits AS MATERIALIZED (
           SELECT f.id,f.parent_id,f.folder_path,r.lvl,r.direct,a.id AS album_id,
                  a.name,a.kind,r.n FROM rollup r JOIN folders f ON f.id=r.target
                  JOIN albums a ON a.id=r.album_id {visible}
         ), page AS (
           SELECT * FROM hits ORDER BY n DESC,id,album_id LIMIT ? OFFSET ?
         )
         SELECT totals.*,p.* FROM (SELECT count(*),coalesce(sum(n),0) FROM hits) totals
         LEFT JOIN page p ON 1 ORDER BY p.n DESC,p.id,p.album_id",
        conditions.join(" AND ")
    );
    let mut stmt = c.prepare(&sql).map_err(db_error)?;
    let mut rows = stmt.query(params_from_iter(values)).map_err(db_error)?;
    let mut page = CatalogPage::default();
    while let Some(row) = rows.next().map_err(db_error)? {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        page.total_groups = unsigned(row, 0).map_err(db_error)?;
        page.total_matches = unsigned(row, 1).map_err(db_error)?;
        let Some(folder_id) = row.get(2).map_err(db_error)? else {
            break;
        };
        page.groups.push(CatalogHit {
            folder_id,
            parent_id: row.get(3).map_err(db_error)?,
            path: row.get(4).map_err(db_error)?,
            depth: row.get(5).map_err(db_error)?,
            direct_only: row.get(6).map_err(db_error)?,
            album_id: row.get(7).map_err(db_error)?,
            album_name: row.get(8).map_err(db_error)?,
            album_kind: match row.get::<_, String>(9).map_err(db_error)?.as_str() {
                "metadata" => audiolib_core::AlbumKind::Metadata,
                "folder" => audiolib_core::AlbumKind::Folder,
                _ => return Err(Error::Database("Unknown album kind".into())),
            },
            matching_count: unsigned(row, 10).map_err(db_error)?,
        });
    }
    Ok(page)
}
