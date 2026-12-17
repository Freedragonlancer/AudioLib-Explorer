// crates/audiolib-db/src/timbre_plan.rs
//! Resolve the build scope once, using folder IDs instead of visiting every WAV on the server.
use crate::{SqliteProvider, db_error, normalize_source_path_identity as identity};
use audiolib_core::{DataProvider, Error, Result, timbre::Source};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) fn within(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| root == "/" || rest.starts_with('/'))
}

pub(super) fn select(
    db: &SqliteProvider,
    roots: &[PathBuf],
    scope: audiolib_core::similarity::Scope,
    cancel: &AtomicBool,
) -> Result<Vec<i64>> {
    scope.validate()?;
    if let Some(id) = scope.album_id {
        db.get_album(id)?;
    }
    let folder = scope
        .folder_id
        .map(|id| db.get_folder(id).map(|f| identity(&f.path)))
        .transpose()?;
    let roots = roots
        .iter()
        .map(|r| identity(&r.to_string_lossy()))
        .collect::<Vec<_>>();
    let include = |p: &str| {
        let path = identity(p);
        (roots.is_empty() || roots.iter().any(|r| within(&path, r)))
            && folder.as_ref().is_none_or(|f| within(&path, f))
    };
    let conn = db.reader()?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    let mut ids = Vec::new();
    let checkpoint = || {
        if cancel.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    };
    if let Some(album) = scope.album_id {
        let mut stmt = tx
            .prepare("SELECT id,file_path FROM audio_files WHERE missing=0 AND album_id=?1")
            .map_err(db_error)?;
        let mut rows = stmt.query([album]).map_err(db_error)?;
        while let Some(r) = rows.next().map_err(db_error)? {
            checkpoint()?;
            if roots.is_empty() || include(&r.get::<_, String>(1).map_err(db_error)?) {
                ids.push(r.get(0).map_err(db_error)?);
            }
        }
    } else if roots.is_empty() && folder.is_none() {
        let mut stmt = tx
            .prepare("SELECT id FROM audio_files WHERE missing=0")
            .map_err(db_error)?;
        let mut rows = stmt.query([]).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            checkpoint()?;
            ids.push(row.get(0).map_err(db_error)?);
        }
    } else {
        let mut dirs = tx
            .prepare("SELECT id,folder_path FROM folders")
            .map_err(db_error)?;
        let mut rows = dirs.query([]).map_err(db_error)?;
        let mut files = tx
            .prepare("SELECT id FROM audio_files WHERE missing=0 AND folder_id=?1")
            .map_err(db_error)?;
        while let Some(r) = rows.next().map_err(db_error)? {
            checkpoint()?;
            if !include(&r.get::<_, String>(1).map_err(db_error)?) {
                continue;
            }
            let mut members = files
                .query([r.get::<_, i64>(0).map_err(db_error)?])
                .map_err(db_error)?;
            while let Some(file) = members.next().map_err(db_error)? {
                checkpoint()?;
                ids.push(file.get(0).map_err(db_error)?);
            }
        }
        // Imported libraries can contain unassigned files.
        let mut unassigned = tx
            .prepare("SELECT id,file_path FROM audio_files WHERE missing=0 AND folder_id IS NULL")
            .map_err(db_error)?;
        let mut rows = unassigned.query([]).map_err(db_error)?;
        while let Some(r) = rows.next().map_err(db_error)? {
            checkpoint()?;
            if include(&r.get::<_, String>(1).map_err(db_error)?) {
                ids.push(r.get(0).map_err(db_error)?);
            }
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

pub(super) fn page(db: &SqliteProvider, ids: &[i64]) -> Result<Vec<Source>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    if ids.len() > 512 {
        return Err(Error::Validation("Timbre page exceeds 512 rows".into()));
    }
    let reader = db.reader()?;
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let mut stmt=reader.prepare_cached(&format!("SELECT id,file_path,COALESCE(file_size,0),source_mtime_ns,COALESCE(sample_rate,0),COALESCE(channels,0)
        FROM audio_files WHERE missing=0 AND id IN ({placeholders}) ORDER BY id")).map_err(db_error)?;
    stmt.query_map(rusqlite::params_from_iter(ids), |r| {
        Ok(Source {
            id: r.get(0)?,
            path: r.get(1)?,
            size: r.get::<_, i64>(2)?.max(0) as u64,
            mtime: r.get(3)?,
            rate: r.get(4)?,
            channels: r.get(5)?,
        })
    })
    .map_err(db_error)?
    .collect::<rusqlite::Result<_>>()
    .map_err(db_error)
}
