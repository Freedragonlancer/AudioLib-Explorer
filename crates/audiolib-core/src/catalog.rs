// crates/audiolib-core/src/catalog.rs
//! Source-local directory and shared album intersections for narrowing a search.
use crate::{Error, Result, SearchRequest};
use serde::Serialize;

/// Depth counts levels below the selected folder, or below the virtual library
/// root. Without a depth each group is one direct directory.
#[derive(Clone, Debug, Default)]
pub struct CatalogQuery {
    pub search: SearchRequest,
    pub depth: Option<u32>,
    pub path: Option<String>,
    pub album_name: Option<String>,
    pub album_kind: Option<crate::AlbumKind>,
}

impl CatalogQuery {
    /// Reject ambiguous or unbounded requests before opening a reader.
    pub fn validate(&self) -> Result<()> {
        self.search.validate()?;
        if self.search.needs_more_search_text()
            || self.search.folder_id.is_some_and(|id| id <= 0)
            || self.depth.is_some_and(|depth| !(1..=64).contains(&depth))
            || self.search.limit > 500
            || self.search.cursor.is_some()
            || self.search.page.is_some()
            || self.search.offset > i64::MAX as usize
        {
            return Err(Error::Validation("Invalid catalog scope or page".into()));
        }
        for value in [&self.path, &self.album_name].into_iter().flatten() {
            if value.trim().is_empty() || value.chars().count() > 500 || value.contains('\0') {
                return Err(Error::Validation("Invalid catalog name or path".into()));
            }
        }
        Ok(())
    }
}

/// Each group is a non-overlapping, reproducible folder × album search.
#[derive(Debug, Serialize)]
pub struct CatalogHit {
    pub folder_id: i64,
    pub parent_id: Option<i64>,
    pub path: String,
    pub depth: u32,
    pub direct_only: bool,
    pub album_id: i64,
    pub album_name: String,
    pub album_kind: crate::AlbumKind,
    pub matching_count: u64,
}

/// Exact totals before pagination and the requested groups.
#[derive(Debug, Default, Serialize)]
pub struct CatalogPage {
    pub total_groups: u64,
    pub total_matches: u64,
    pub groups: Vec<CatalogHit>,
}
