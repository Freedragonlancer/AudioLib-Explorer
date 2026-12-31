// crates/audiolib-db/src/timbre/coverage.rs
//! On-demand coverage joins compact DSP identities to catalog records. Never opens a WAV.
use super::*;
use crate::{normalize_source_path_identity as identity, timbre_plan::within};
use std::collections::{BTreeMap, HashMap, HashSet};
use timbre::{IndexCoverage, IndexInventory, IndexStorage};

pub(super) struct Cached {
    epoch: i64,
    revision: u64,
    roots: Vec<PathBuf>,
    value: Arc<IndexInventory>,
}

impl SqliteProvider {
    /// Count actual coverage independently of the client's preferred scopes. A missing
    /// index is empty. The memo belongs to this provider's identity-checked sidecar.
    pub fn timbre_coverage(
        &self,
        server_id: Option<&str>,
        roots: &[PathBuf],
    ) -> Result<IndexCoverage> {
        Ok(self.covered_members(server_id, roots)?.coverage)
    }

    /// Look up covered folders (including ancestors) and albums without exposing filesystem paths.
    pub fn timbre_inventory(
        &self,
        server_id: Option<&str>,
        roots: &[PathBuf],
    ) -> Result<IndexInventory> {
        let mut inventory = (*self.covered_members(server_id, roots)?).clone();
        if let Some(index) = self.inspect_timbre(server_id)? {
            inventory.storage = index.storage()?;
        }
        Ok(inventory)
    }

    fn covered_members(
        &self,
        server_id: Option<&str>,
        roots: &[PathBuf],
    ) -> Result<Arc<IndexInventory>> {
        let Some(index) = self.inspect_timbre(server_id)? else {
            return Ok(Arc::default());
        };
        // Serialize only other overview readers, never DSP queries, builds or progress polls.
        let mut cache = index.coverage.lock().unwrap_or_else(|err| err.into_inner());
        let revision = self.search_revision()?;
        let mut dsp = index.read_connection()?;
        let tx = dsp.transaction().map_err(db_error)?;
        let epoch = tx
            .query_row("SELECT epoch FROM timbre_meta", [], |r| r.get::<_, i64>(0))
            .map_err(db_error)?;
        if let Some(saved) = cache.as_ref()
            && Some(saved.revision) == revision
            && saved.epoch == epoch
            && saved.roots == roots
        {
            return Ok(saved.value.clone());
        }
        let catalog = self.reader()?;
        let read = catalog.unchecked_transaction().map_err(db_error)?;
        let value = Arc::new(count(&tx, &read, roots)?);
        if let Some(revision) = revision {
            *cache = Some(Cached {
                epoch,
                revision,
                roots: roots.to_vec(),
                value: value.clone(),
            });
        }
        Ok(value)
    }
}

fn count(dsp: &Connection, catalog: &Connection, roots: &[PathBuf]) -> Result<IndexInventory> {
    let allowed = roots
        .iter()
        .map(|r| identity(&r.to_string_lossy()))
        .collect::<Vec<_>>();
    let mut folders = BTreeMap::new();
    let mut albums = BTreeMap::new();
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
            *folders.entry(folder).or_insert(0u64) += 1;
        }
        if let Some(album) = f.get::<_, Option<i64>>(6).map_err(db_error)? {
            *albums.entry(album).or_insert(0u64) += 1;
        }
    }

    // Follow parent IDs only for the folders actually represented. Bound malformed cycles.
    let mut parents = catalog
        .prepare("SELECT parent_id FROM folders WHERE id=?1")
        .map_err(db_error)?;
    let mut ancestry = HashMap::new();
    let mut totals = BTreeMap::new();
    let mut roots_seen = HashSet::new();
    for (mut id, n) in folders {
        let mut visited = HashSet::new();
        while visited.insert(id) {
            let parent = match ancestry.entry(id) {
                std::collections::hash_map::Entry::Occupied(v) => *v.get(),
                std::collections::hash_map::Entry::Vacant(v) => *v.insert(
                    parents
                        .query_row([id], |row| row.get::<_, Option<i64>>(0))
                        .optional()
                        .map_err(db_error)?,
                ),
            };
            if parent.is_some() {
                *totals.entry(id).or_insert(0u64) += n;
            }
            match parent {
                Some(Some(next)) => id = next,
                Some(None) => {
                    roots_seen.insert(id);
                    break;
                }
                None => break,
            }
        }
    }
    Ok(IndexInventory {
        coverage: IndexCoverage {
            files,
            root_folders: roots_seen.len() as u64,
            albums: albums.len() as u64,
        },
        folders: totals.into_iter().collect(),
        albums: albums.into_iter().collect(),
        storage: Default::default(),
    })
}

impl Index {
    /// Evict the process-local vectors only. Readers already using an Arc finish normally.
    pub fn release_memory(&self) -> Result<IndexStorage> {
        if self
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
        {
            return Err(Error::Busy("Index build is still active".into()));
        }
        self.bank.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.style_bank
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.storage()
    }

    fn storage(&self) -> Result<IndexStorage> {
        fn disk(path: &Path) -> Result<u64> {
            let mut wal = path.as_os_str().to_owned();
            wal.push("-wal");
            let mut bytes = 0;
            for p in [path, Path::new(&wal)] {
                match std::fs::metadata(p) {
                    Ok(m) => bytes += m.len(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(bytes)
        }
        let dsp_memory = self
            .bank
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or(0, |(_, rows)| {
                (rows.capacity() * std::mem::size_of::<search::Row>()) as u64
            });
        let style_memory = self
            .style_bank
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or(0, style::Bank::allocated_bytes);
        Ok(IndexStorage {
            dsp_disk: disk(&self.path)?,
            style_disk: disk(&self.style_path())?,
            dsp_memory,
            style_memory,
        })
    }
}
