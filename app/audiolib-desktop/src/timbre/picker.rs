// app/audiolib-desktop/src/timbre/picker.rs
//! Snapshot-backed picker. Paths are labels only. Selection uses original database identities.
use super::*;
use audiolib_core::AlbumFacet;

pub(super) struct PickerModel {
    pub(super) data: Arc<Picker>,
    pub(super) marks: Arc<Marks>,
}

pub(super) enum Picker {
    Tree {
        index: Arc<FolderIndex>,
        expanded: HashSet<i64>,
        rows: Vec<VisibleFolder>,
        paths: Arc<HashMap<i64, String>>,
    },
    Albums(Vec<Tag>),
}

pub(super) struct Tag {
    name: String,
    members: Vec<(i64, String)>,
    count: u64,
}

fn fold(s: &str) -> String {
    s.replace(['\u{feff}', '\u{200b}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

// Reject damaged or binary fields only in the chooser. Do not guess a legacy code page,
// change metadata on disk, or constrain valid names to a particular script.
fn tag_name(value: &str) -> Option<String> {
    let normalized = value.replace(['\u{feff}', '\u{200b}'], "");
    let text = normalized.trim();
    if text.is_empty()
        || text
            .chars()
            .any(|c| (c.is_control() && !c.is_ascii_whitespace()) || c == '\u{fffd}')
        || !text.chars().any(char::is_alphanumeric)
        // A binary block decoded as Latin-1 often has a currency marker and
        // isolated high bytes between ASCII punctuation, as in damaged IPRD tags.
        || (text.contains('¤') && text.chars().filter(|c| ('\u{80}'..='\u{ff}').contains(c)).count() >= 3)
        || text.contains("â€")
        || text.contains("ï¿½")
    {
        return None;
    }
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Picker {
    pub(super) fn albums(facets: Vec<AlbumFacet>, query: &str) -> Self {
        let mut tags = std::collections::BTreeMap::new();
        let q = fold(query);
        for AlbumFacet {
            album,
            matching_count,
        } in facets
        {
            if album.kind != AlbumKind::Metadata || album.id <= 0 || matching_count == 0 {
                continue;
            }
            let Some(name) = album.metadata_key.as_deref().and_then(tag_name) else {
                continue;
            };
            let key = fold(&name);
            if !key.contains(&q) || tag_name(&album.name).is_none() {
                continue;
            }
            let tag = tags.entry(key).or_insert_with(|| Tag {
                name,
                members: vec![],
                count: 0,
            });
            tag.members.push((album.id, album.name));
            tag.count += matching_count;
        }
        let mut rows: Vec<_> = tags.into_values().collect();
        rows.sort_by_key(|tag| std::cmp::Reverse(tag.count));
        Self::Albums(rows)
    }

    pub(super) fn folders(folders: Vec<Folder>, server: bool, query: &str) -> Self {
        let mut index = FolderIndex::default();
        let mut expanded = HashSet::new();
        let mut paths = HashMap::new();
        let mut keep = HashSet::new();
        let q = query
            .trim()
            .replace('\\', "/")
            .trim_matches('/')
            .to_lowercase();
        let by_id = folders.iter().map(|f| (f.id, f)).collect::<HashMap<_, _>>();
        for f in &folders {
            let mut chain = vec![f];
            let mut parent = f.parent_id;
            while let Some(ancestor) = parent.and_then(|id| by_id.get(&id)) {
                if chain.len() > 64 {
                    break;
                }
                chain.push(ancestor);
                parent = ancestor.parent_id;
            }
            let relative = chain
                .iter()
                .rev()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join("/");
            if !q.is_empty() {
                let path = if server || !q.contains('/') {
                    relative.to_lowercase()
                } else {
                    f.path.replace('\\', "/").to_lowercase()
                };
                // Reveal matches and ancestors. Children remain browsable without
                // expanding a whole subtree just because its prefix matched.
                if let Some(at) = path.rfind(&q) {
                    keep.insert(f.id);
                    if !path[at + q.len()..].contains('/') {
                        for ancestor in &chain[1..] {
                            keep.insert(ancestor.id);
                            expanded.insert(ancestor.id);
                        }
                    }
                }
            }
            if server {
                paths.insert(f.id, relative);
            }
        }
        let ids = by_id.into_keys().collect::<HashSet<_>>();
        for f in folders {
            if !q.is_empty() && !keep.contains(&f.id) {
                continue;
            }
            let parent = f.parent_id.filter(|id| ids.contains(id));
            index.children.entry(parent).or_default().push(Arc::new(f));
        }
        let rows = index.visible(&expanded);
        Self::Tree {
            index: Arc::new(index),
            expanded,
            rows,
            paths: Arc::new(paths),
        }
    }

    pub(super) fn toggle(&self, row: usize) -> Option<Self> {
        let Self::Tree {
            index,
            expanded,
            rows,
            paths,
        } = self
        else {
            return None;
        };
        let (folder, _, true) = rows.get(row)? else {
            return None;
        };
        let mut expanded = expanded.clone();
        if !expanded.remove(&folder.id) {
            expanded.insert(folder.id);
        }
        Some(Self::Tree {
            index: index.clone(),
            rows: index.visible(&expanded),
            expanded,
            paths: paths.clone(),
        })
    }
}

impl PickerModel {
    pub(super) fn choices(&self, row: usize, library: &str) -> Vec<Choice> {
        let album = matches!(&*self.data, Picker::Albums(_));
        let choice = |id, name: &String| Choice {
            library: library.to_owned(),
            album,
            id,
            identity: name.clone(),
        };
        match &*self.data {
            Picker::Tree { rows, .. } => rows
                .get(row)
                .filter(|(f, _, _)| self.marks.state(false, f.id, &f.path) == 0)
                .map(|(f, _, _)| choice(f.id, &f.path))
                .into_iter()
                .collect(),
            Picker::Albums(tags) => tags
                .get(row)
                .into_iter()
                .flat_map(|t| &t.members)
                .filter(|(id, name)| self.marks.state(true, *id, name) == 0)
                .map(|(id, name)| choice(*id, name))
                .collect(),
        }
    }
}

impl Model for PickerModel {
    type Data = crate::IndexCandidate;

    fn row_count(&self) -> usize {
        match &*self.data {
            Picker::Tree { rows, .. } => rows.len(),
            Picker::Albums(tags) => tags.len(),
        }
    }

    fn row_data(&self, row: usize) -> Option<Self::Data> {
        Some(match &*self.data {
            Picker::Tree {
                rows,
                expanded,
                paths,
                ..
            } => {
                let (f, depth, children) = rows.get(row)?;
                crate::IndexCandidate {
                    name: f.name.as_str().into(),
                    detail: paths.get(&f.id).unwrap_or(&f.path).as_str().into(),
                    count: f.file_count.to_string().into(),
                    depth: *depth as i32,
                    expanded: expanded.contains(&f.id),
                    has_children: *children,
                    covered: self.marks.state(false, f.id, &f.path) != 0,
                }
            }
            Picker::Albums(tags) => {
                let t = tags.get(row)?;
                crate::IndexCandidate {
                    name: t.name.as_str().into(),
                    detail: t.name.as_str().into(),
                    count: t.count.to_string().into(),
                    covered: t
                        .members
                        .iter()
                        .all(|(id, name)| self.marks.state(true, *id, name) != 0),
                    ..Default::default()
                }
            }
        })
    }

    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(query: &str) -> PickerModel {
        let rows = [
            (1, None, "Boom", "/srv/archive/Boom"),
            (2, Some(1), "Animals", "/srv/archive/Boom/Animals"),
            (3, Some(2), "Dogs", "/srv/archive/Boom/Animals/Dogs"),
            (4, None, "Boom2", "/srv/archive/Boom2"),
            (5, Some(4), "Dogs", "/srv/archive/Boom2/Dogs"),
        ]
        .map(|(id, parent_id, name, path)| Folder {
            id,
            parent_id,
            name: name.into(),
            path: path.into(),
            file_count: 8,
        });
        PickerModel {
            data: Arc::new(Picker::folders(rows.into(), true, query)),
            marks: Default::default(),
        }
    }

    #[test]
    fn timbre_remote_folder_picker_keeps_absolute_identity_and_expands_ancestors() {
        let mut model = folders("");
        assert_eq!(model.row_count(), 2);
        model.data = Arc::new(model.data.toggle(0).unwrap());
        assert_eq!(model.row_count(), 3);
        model.data = Arc::new(model.data.toggle(1).unwrap());
        let child = model.row_data(2).unwrap();
        assert_eq!(child.depth, 2);
        assert_eq!(child.detail.as_str(), "Boom/Animals/Dogs");
        assert_eq!(
            model.choices(2, "a")[0].identity,
            "/srv/archive/Boom/Animals/Dogs"
        );
        let mut selected = TimbreSelections::default();
        selected.folders.insert(1, "/srv/archive/Boom".to_owned());
        model.marks = Arc::new(Marks::new(selected));
        assert!(model.row_data(2).unwrap().covered);
        assert!(model.choices(2, "a").is_empty());
        assert!(!model.row_data(3).unwrap().covered);
        model.data = Arc::new(model.data.toggle(0).unwrap());
        assert_eq!(model.row_count(), 2);
        let filtered = folders(r"ANIMALS\Dogs");
        assert_eq!(filtered.row_count(), 3);
        assert!(filtered.row_data(0).unwrap().expanded);
        assert_eq!(filtered.choices(2, "a")[0].id, 3);
        let mut parent = folders("Boom/Animals");
        assert_eq!(parent.row_count(), 2);
        parent.data = Arc::new(parent.data.toggle(1).unwrap());
        assert_eq!(parent.row_count(), 3);
        assert_eq!(folders("Dogs").row_count(), 5);
        assert_eq!(folders("srv").row_count(), 0);
    }

    #[test]
    fn timbre_album_picker_requires_valid_tags_and_groups_without_losing_ids() {
        let facet = |id, name: &str, kind| AlbumFacet {
            album: Album {
                id,
                name: name.into(),
                kind,
                metadata_key: Some(name.into()),
                folder_id: None,
                folder_path: None,
                representative_audio_id: None,
            },
            matching_count: 4,
        };
        let rows = vec![
            facet(1, "Field  FX", AlbumKind::Metadata),
            facet(2, "field fx", AlbumKind::Metadata),
            facet(3, "Folder", AlbumKind::Folder),
            facet(4, "¤ÑJ $ ! 6 4 À Ï", AlbumKind::Metadata),
            facet(5, "Été · 风声", AlbumKind::Metadata),
            facet(6, "IP\u{1}RD", AlbumKind::Metadata),
            facet(7, "\u{fffd}bad", AlbumKind::Metadata),
        ];
        let mut model = PickerModel {
            data: Arc::new(Picker::albums(rows.clone(), "")),
            marks: Default::default(),
        };
        assert_eq!(model.row_count(), 2);
        assert_eq!(model.row_data(0).unwrap().count.as_str(), "8");
        assert_eq!(model.row_data(1).unwrap().name.as_str(), "Été · 风声");
        assert_eq!(
            model
                .choices(0, "a")
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        let mut selected = TimbreSelections::default();
        selected.albums.insert(1, "Field  FX".into());
        model.marks = Arc::new(Marks::new(selected));
        model.data = Arc::new(Picker::albums(rows, "FIELD fx"));
        assert_eq!(model.row_count(), 1);
        assert_eq!(model.choices(0, "a")[0].id, 2);
    }
}
