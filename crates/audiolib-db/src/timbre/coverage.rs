// crates/audiolib-db/src/timbre/coverage.rs
//! On-demand coverage joins compact DSP identities to catalog records. Never opens a WAV.
use super::*;
use crate::{normalize_source_path_identity as identity, timbre_plan::within};
use std::collections::HashSet;
use timbre::IndexCoverage;

pub(super) struct Cached {
    epoch: i64,
    revision: u64,
    roots: Vec<PathBuf>,
    value: IndexCoverage,
}

impl SqliteProvider {
    /// Count actual coverage independently of the client's preferred scopes. A missing
    /// index is empty. The memo belongs to this provider's identity-checked sidecar.
    pub fn timbre_coverage(
        &self,
        server_id: Option<&str>,
        roots: &[PathBuf],
    ) -> Result<IndexCoverage> {
        let Some(index) = self.migrate_timbre(server_id)? else {
            return Ok(IndexCoverage::default());
        };
        // Serialize only other overview readers, never DSP queries, builds or progress polls.
        let mut cache = index.coverage.lock().unwrap_or_else(|err| err.into_inner());
        let revision = self.search_revision()?;
        let mut dsp = index.connection()?;
        let tx = dsp.transaction().map_err(db_error)?;
        let epoch = tx
            .query_row("SELECT epoch FROM timbre_meta", [], |r| r.get::<_, i64>(0))
            .map_err(db_error)?;
        if let Some(saved) = cache.as_ref()
            && Some(saved.revision) == revision
            && saved.epoch == epoch
            && saved.roots == roots
        {
            return Ok(saved.value);
        }
        let catalog = self.reader()?;
        let read = catalog.unchecked_transaction().map_err(db_error)?;
        let value = count(&tx, &read, roots)?;
        if let Some(revision) = revision {
            *cache = Some(Cached {
                epoch,
                revision,
                roots: roots.to_vec(),
                value,
            });
        }
        Ok(value)
    }
}

fn count(dsp: &Connection, catalog: &Connection, roots: &[PathBuf]) -> Result<IndexCoverage> {
    let allowed = roots
        .iter()
        .map(|r| identity(&r.to_string_lossy()))
        .collect::<Vec<_>>();
    let mut folders = HashSet::new();
    let mut albums = HashSet::new();
    let mut files = 0;
    let mut query = dsp
        .prepare("SELECT id,stamp FROM sounds WHERE length(heads)>0 ORDER BY id")
        .map_err(db_error)?;
    let mut rows = query.query([]).map_err(db_error)?;
    let mut lookup = catalog
        .prepare(
            "SELECT file_path,COALESCE(file_size,0),source_mtime_ns,COALESCE(sample_rate,0),
         COALESCE(channels,0),folder_id,album_id FROM audio_files WHERE id=?1 AND missing=0",
        )
        .map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let id = row.get::<_, i64>(0).map_err(db_error)?;
        let mut matches = lookup.query([id]).map_err(db_error)?;
        let Some(f) = matches.next().map_err(db_error)? else {
            continue;
        };
        let src = Source {
            id,
            path: f.get(0).map_err(db_error)?,
            size: f.get::<_, i64>(1).map_err(db_error)?.max(0) as u64,
            mtime: f.get(2).map_err(db_error)?,
            rate: f.get(3).map_err(db_error)?,
            channels: f.get(4).map_err(db_error)?,
        };
        if !allowed.is_empty() {
            let path = identity(&src.path);
            if !allowed.iter().any(|root| within(&path, root)) {
                continue;
            }
        }
        if stamp(&src) != row.get::<_, String>(1).map_err(db_error)? {
            continue;
        }
        files += 1;
        if let Some(folder) = f.get::<_, Option<i64>>(5).map_err(db_error)? {
            folders.insert(folder);
        }
        if let Some(album) = f.get::<_, Option<i64>>(6).map_err(db_error)? {
            albums.insert(album);
        }
    }

    // Follow parent IDs only for the folders actually represented. Bound malformed cycles.
    let mut parents = catalog
        .prepare("SELECT parent_id FROM folders WHERE id=?1")
        .map_err(db_error)?;
    let mut visited = HashSet::new();
    let mut root_folders = 0;
    for mut id in folders {
        while visited.insert(id) {
            let parent = parents
                .query_row([id], |row| row.get::<_, Option<i64>>(0))
                .optional()
                .map_err(db_error)?;
            match parent {
                Some(Some(next)) => id = next,
                Some(None) => {
                    root_folders += 1;
                    break;
                }
                None => break,
            }
        }
    }
    Ok(IndexCoverage {
        files,
        root_folders,
        albums: albums.len() as u64,
    })
}
