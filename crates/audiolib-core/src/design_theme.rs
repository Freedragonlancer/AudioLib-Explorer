// crates/audiolib-core/src/design_theme.rs
//! Library-owned favorite collections shared by the desktop, CLI and server.
use crate::{Error, Result, SearchRequest};
use serde::{Deserialize, Serialize};

/// Stable across upgrades and display-name changes.
pub const DEFAULT_THEME: &str = "00000000-0000-0000-0000-000000000001";

/// Shared name of the built-in list in both desktop languages and the Agent API.
pub const DEFAULT_THEME_NAME: &str = "Default";

/// Summary and optional membership for the sound under the pointer.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesignTheme {
    pub id: String,
    pub name: String,
    pub count: u64,
    pub contains: bool,
}

/// Exact preview binds confirmation to both the matches and existing membership.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThemePreview {
    pub total: u64,
    pub existing: u64,
    pub fingerprint: String,
}

/// A fresh UUID and a name allow creation and addition to commit atomically.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeTarget {
    pub id: String,
    #[serde(default)]
    pub create_name: Option<String>,
}

/// One atomic mutation. Search membership is evaluated in the write transaction.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ThemeChange {
    Create {
        id: String,
        name: String,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete {
        id: String,
    },
    Add {
        target: ThemeTarget,
        ids: Vec<i64>,
    },
    Remove {
        id: String,
        ids: Vec<i64>,
    },
    AddSearch {
        target: ThemeTarget,
        request: Box<SearchRequest>,
        expected: ThemePreview,
    },
}

/// Count of records affected by an operation, including duplicates skipped.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThemeReport {
    pub id: String,
    pub changed: u64,
    pub skipped: u64,
}

/// Mutations are bound to the snapshot used to resolve sound references.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeWrite {
    pub revision: u64,
    pub change: ThemeChange,
}

/// Acknowledgement for a single server transaction.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeReply {
    pub revision_before: u64,
    pub revision: u64,
    pub report: ThemeReport,
}

/// Only accept canonical, bounded identifiers from persisted filters and clients.
pub fn validate_id(id: &str) -> Result<()> {
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
            }
        })
    {
        return Err(Error::Validation("Invalid design theme ID".into()));
    }
    Ok(())
}

impl ThemeChange {
    /// Stable target even when renamed.
    pub fn id(&self) -> &str {
        match self {
            Self::Create { id, .. }
            | Self::Rename { id, .. }
            | Self::Delete { id }
            | Self::Remove { id, .. } => id,
            Self::Add { target, .. } | Self::AddSearch { target, .. } => &target.id,
        }
    }
    /// Selected records requiring validation against Agent references.
    pub fn ids(&self) -> &[i64] {
        match self {
            Self::Add { ids, .. } | Self::Remove { ids, .. } => ids,
            _ => &[],
        }
    }
    /// Validate before opening the write transaction or accepting an IPC job.
    pub fn validate(&self) -> Result<()> {
        validate_id(self.id())?;
        let name = match self {
            Self::Create { name, .. } | Self::Rename { name, .. } => Some(name),
            Self::Add { target, .. } | Self::AddSearch { target, .. } => {
                target.create_name.as_ref()
            }
            _ => None,
        };
        if self.id() == DEFAULT_THEME && (name.is_some() || matches!(self, Self::Delete { .. })) {
            return Err(Error::Validation("The Default theme is protected".into()));
        }
        if let Some(name) = name
            && (name.trim().is_empty()
                || name.chars().count() > 100
                || name.chars().any(char::is_control)
                || name.trim().eq_ignore_ascii_case(DEFAULT_THEME_NAME)
                || name.trim().eq_ignore_ascii_case("Default favorites")
                || name.trim() == "默认收藏")
        {
            return Err(Error::Validation(
                "Enter a non-reserved theme name (1–100 characters)".into(),
            ));
        }
        if matches!(self, Self::Add { .. } | Self::Remove { .. })
            && (self.ids().is_empty()
                || self.ids().len() > 10000
                || self.ids().iter().any(|id| *id <= 0))
        {
            return Err(Error::Validation("Select 1–10000 sounds".into()));
        }
        if let Self::AddSearch { request, .. } = self {
            request.validate()?;
        }
        Ok(())
    }
}
