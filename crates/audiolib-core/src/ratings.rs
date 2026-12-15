// crates/audiolib-core/src/ratings.rs
//! Shared quality ratings. Integer tenths distinguish zero from no score.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Two independent ID spaces, even for albums derived from directory names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    Album,
}

/// Sparse, library-local ratings. Missing entries mean unrated.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Ratings {
    pub folders: BTreeMap<i64, u8>,
    pub albums: BTreeMap<i64, u8>,
}

impl Ratings {
    /// Convert stored tenths to the 0–10 scale, without inheritance.
    pub fn score(&self, kind: Kind, id: i64) -> Option<f64> {
        let values = match kind {
            Kind::Folder => &self.folders,
            Kind::Album => &self.albums,
        };
        values.get(&id).map(|v| f64::from(*v) / 10.)
    }
}

/// Explicit clear avoids accidentally deleting a rating on a missing JSON field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Rating {
    Set(u8),
    Clear,
}

impl Rating {
    /// Parse whole points or exactly one fractional digit without rounding.
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        let (whole, tenth) = input.split_once(['.', ',']).unwrap_or((input, "0"));
        if !(1..=2).contains(&whole.len())
            || tenth.len() != 1
            || !whole
                .bytes()
                .chain(tenth.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let points = whole.parse::<u16>().ok()? * 10 + tenth.parse::<u16>().ok()?;
        (points <= 100).then_some(Self::Set(points as u8))
    }
}

/// Identity includes the visible name or full folder path to guard against stale targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub kind: Kind,
    pub id: i64,
    pub identity: String,
    pub rating: Rating,
}

impl Change {
    /// Validate the typed wire request before taking a writer lease.
    pub fn validate(&self) -> Result<()> {
        if self.id <= 0
            || self.identity.is_empty()
            || self.identity.contains('\0')
            || self.identity.len() > 131072
            || matches!(self.rating, Rating::Set(101..))
        {
            return Err(Error::Validation("Invalid folder or album rating".into()));
        }
        Ok(())
    }
}

/// Mutation bound to the selected server snapshot.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    pub revision: u64,
    pub change: Change,
}

/// Server write proof used for guarded cache replay.
#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub revision_before: u64,
    pub revision: u64,
    pub changed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rating_precision_and_endpoints() {
        for (input, expected) in [
            ("0", 0),
            ("0.0", 0),
            ("8.7", 87),
            ("9,5", 95),
            ("10.0", 100),
        ] {
            assert_eq!(Rating::parse(input), Some(Rating::Set(expected)));
        }
        for invalid in ["", "-1", "1.00", "10.1", "1e0", "NaN", "0.", "99"] {
            assert_eq!(Rating::parse(invalid), None);
        }
    }
}
