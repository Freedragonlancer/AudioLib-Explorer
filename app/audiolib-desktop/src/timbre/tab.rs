// app/audiolib-desktop/src/timbre/tab.rs
//! A transient result set. Its facets and filters never replace a text task's models.
use super::*;
use std::collections::{HashMap, HashSet};

struct Entry {
    hit: Hit,
    file: AudioFile,
    score: String,
    detail: String,
}

/// All counts are distinct file counts, even when ungrouped intervals duplicate a file.
#[derive(Default)]
pub(super) struct Matches {
    entries: Vec<Entry>,
    folders: HashMap<i64, Folder>,
    albums: HashMap<i64, (String, usize)>,
    collapsed: HashSet<i64>,
    pub(super) filter: Scope,
    total: usize,
}

impl Matches {
    pub(super) fn total(&self) -> usize {
        self.total
    }

    /// Resolve on the search worker. Read each folder in the ancestry at most once.
    pub(super) fn collect(
        db: &dyn audiolib_core::DataProvider,
        pairs: Vec<(Hit, AudioFile)>,
        labels: &[String],
        enhanced: bool,
        cn: bool,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        let mut counted = HashSet::new();
        for (idx, (hit, file)) in pairs.into_iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            if counted.insert(file.id) {
                let mut current = file.folder_id;
                let mut visited = HashSet::new();
                while let Some(id) = current {
                    if !visited.insert(id) || cancel.load(Ordering::Acquire) {
                        break;
                    }
                    if let std::collections::hash_map::Entry::Vacant(entry) = out.folders.entry(id)
                    {
                        let Ok(mut folder) = db.get_folder(id) else {
                            break;
                        };
                        folder.file_count = 0;
                        entry.insert(folder);
                    }
                    let folder = out.folders.get_mut(&id).unwrap();
                    folder.file_count += 1;
                    current = folder.parent_id;
                }
                if let Some(id) = file.album_id {
                    let (_, count) = out.albums.entry(id).or_insert_with(|| {
                        let name = file
                            .album_entity
                            .as_ref()
                            .map(|a| a.name.clone())
                            .or_else(|| db.get_album(id).ok().map(|a| a.name))
                            .unwrap_or_else(|| file.album.clone());
                        (name, 0)
                    });
                    *count += 1;
                }
            }
            let first = &hit.matches[0];
            let text = labels.get(idx).cloned().unwrap_or_else(|| {
                if cn {
                    format!("{} 段 · {} 个代表", hit.events, hit.representatives)
                } else {
                    format!(
                        "Events {} · Representatives {}",
                        hit.events, hit.representatives
                    )
                }
            });
            let score = if enhanced {
                format!("#{}", idx + 1)
            } else {
                format!("{:.1}%", first.score * 100.)
            };
            let detail = format!("{}  ·  {text}", describe(first, hit.rate, cn));
            out.entries.push(Entry {
                hit,
                file,
                score,
                detail,
            });
        }
        out.total = counted.len();
        Ok(out)
    }

    fn includes(&self, file: &AudioFile) -> bool {
        if let Some(album) = self.filter.album_id {
            return file.album_id == Some(album);
        }
        let Some(folder) = self.filter.folder_id else {
            return true;
        };
        let mut current = file.folder_id;
        for _ in 0..self.folders.len() {
            let Some(id) = current else { return false };
            if folder == id {
                return true;
            }
            current = self.folders.get(&id).and_then(|f| f.parent_id);
        }
        false
    }

    fn publish_folders(&self, ui: &AppWindow) {
        let mut children = HashMap::<Option<i64>, Vec<&Folder>>::new();
        for folder in self.folders.values() {
            let parent = folder.parent_id.filter(|p| self.folders.contains_key(p));
            children.entry(parent).or_default().push(folder);
        }
        for items in children.values_mut() {
            items.sort_by(|a, b| b.name.cmp(&a.name).then(b.id.cmp(&a.id)));
        }
        let mut stack = children
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .map(|f| (f, 0))
            .collect::<Vec<_>>();
        let mut rows = Vec::new();
        let mut selected = -1;
        while let Some((folder, depth)) = stack.pop() {
            let has_children = children.contains_key(&Some(folder.id));
            let expanded = has_children && !self.collapsed.contains(&folder.id);
            if self.filter.folder_id == Some(folder.id) {
                selected = rows.len() as i32;
            }
            rows.push(FolderRow {
                id: folder.id.to_string().into(),
                name: folder.name.clone().into(),
                path: folder.path.clone().into(),
                count: folder.file_count.to_string().into(),
                depth,
                has_children,
                expanded,
            });
            if expanded {
                stack.extend(
                    children
                        .remove(&Some(folder.id))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|f| (f, depth + 1)),
                );
            }
        }
        ui.set_timbre_folder_index(selected);
        ui.set_timbre_folders(ModelRc::new(VecModel::from(rows)));
    }

    pub(super) fn publish_sidebar(&self, ui: &AppWindow) {
        self.publish_folders(ui);
        let mut albums = self
            .albums
            .iter()
            .map(|(id, (name, count))| AlbumRow {
                id: id.to_string().into(),
                name: name.clone().into(),
                count: count.to_string().into(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        albums.sort_by(|a, b| {
            a.name
                .as_str()
                .cmp(b.name.as_str())
                .then(a.id.as_str().cmp(b.id.as_str()))
        });
        ui.set_timbre_albums(ModelRc::new(VecModel::from(albums)));
        ui.set_timbre_total(self.total as i32);
    }
}

impl Session {
    pub(super) fn publish_matches(&mut self, ui: &AppWindow) {
        ui.set_match_list_y(0.);
        let view = &self.browser;
        let selected = view.filter;
        ui.set_timbre_album_id(
            selected
                .album_id
                .map(|v| v.to_string())
                .unwrap_or_default()
                .into(),
        );
        let caption = selected
            .folder_id
            .and_then(|id| view.folders.get(&id).map(|f| &f.name))
            .or_else(|| {
                selected
                    .album_id
                    .and_then(|id| view.albums.get(&id).map(|p| &p.0))
            });
        ui.set_timbre_filter(caption.cloned().unwrap_or_default().into());
        self.projection = None;
        self.results.clear();
        self.pending = None;
        self.current = 0;
        ui.set_timbre_stars(ModelRc::default());
        ui.set_timbre_links(ModelRc::default());
        ui.set_timbre_selected(-1);
        ui.set_timbre_variant("".into());
        ui.set_timbre_variants(0);
        let mut rows = Vec::new();
        for entry in &view.entries {
            let file = &entry.file;
            if !view.includes(file) || !workspace::matches_file(&self.filters, file) {
                continue;
            }
            rows.push(crate::TimbreRow {
                id: file.id.to_string().into(),
                favorite: file.favorite,
                name: file.filename.clone().into(),
                format: format!(
                    "{:.2} s  ·  {:.1} kHz  ·  {} ch",
                    file.duration,
                    file.sample_rate as f64 / 1000.,
                    file.channels
                )
                .into(),
                score: entry.score.clone().into(),
                ordinal: format!("#{}", entry.hit.matches[0].ordinal).into(),
                detail: entry.detail.clone().into(),
            });
            self.results.push(entry.hit.clone());
        }
        ui.set_timbre_rows(ModelRc::new(VecModel::from(rows)));
        self.result_roles(ui);
    }
}

impl Controller {
    pub(super) fn bind_match_tab(self: &Arc<Self>, ui: &AppWindow) {
        let c = self.clone();
        ui.on_timbre_locate_path(move |id| {
            let Ok(id) = id.parse::<i64>() else { return };
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available()
                || !ui.get_timbre_visible()
                || ui.get_timbre_busy()
                || ui.get_background_blocked()
                || ui.get_search_workspace_loading()
            {
                return;
            }
            let db = c.provider();
            let state = c.timbre.state.lock().unwrap();
            if !state.provider.ptr_eq(&Arc::downgrade(&db))
                || !state.results.iter().any(|hit| hit.id == id)
            {
                return;
            }
            let file = state
                .browser
                .entries
                .iter()
                .find(|e| e.file.id == id && !e.file.missing)
                .map(|e| e.file.clone());
            drop(state);
            if let Some(file) = file {
                c.create_search_task_for_file(file);
            }
        });
        let c = self.clone();
        ui.on_match_filter_applied(move |reset| {
            if let Some(ui) = c.ui.upgrade() {
                c.apply_match_filters(&ui, reset);
            }
        });
        let c = self.clone();
        ui.on_timbre_browse(move |action, value| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !ui.get_timbre_visible()
                || !c.available()
                || ui.get_timbre_busy()
                || ui.get_background_blocked()
            {
                return;
            }
            let id = value.parse::<i64>().ok();
            let mut state = c.timbre.state.lock().unwrap();
            let b = &mut state.browser;
            match (action, id) {
                (0, _) => b.filter = Scope::default(),
                (1, Some(id)) if b.folders.contains_key(&id) => {
                    b.filter = Scope {
                        folder_id: Some(id),
                        album_id: None,
                    };
                }
                (2, Some(id)) if b.folders.contains_key(&id) => {
                    if !b.collapsed.remove(&id) {
                        b.collapsed.insert(id);
                    }
                    b.publish_folders(&ui);
                    return;
                }
                (3, Some(id)) if b.albums.contains_key(&id) => {
                    b.filter = Scope {
                        folder_id: None,
                        album_id: (b.filter.album_id != Some(id)).then_some(id),
                    };
                }
                _ => return,
            }
            c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
            b.publish_folders(&ui);
            state.publish_matches(&ui);
            drop(state);
            if ui.get_timbre_map() {
                c.show_stars(&ui);
            }
        });
    }

    // A label operation can target a match outside the normal search page. Refresh
    // from the committed provider while the library write gate is still held.
    pub(in crate::controller) fn collect_unstarred_matches(&self, ids: &mut HashSet<i64>) {
        let state = self.timbre.state.lock().unwrap();
        let parked = [&state.text_view, &state.sound_view]
            .into_iter()
            .flatten()
            .filter_map(|view| view.file.as_ref());
        ids.extend(
            state
                .browser
                .entries
                .iter()
                .map(|entry| &entry.file)
                .chain(parked)
                .filter(|file| !file.favorite)
                .map(|file| file.id),
        );
    }

    pub(in crate::controller) fn match_favorites(
        &self,
        db: &SqliteProvider,
        change: &audiolib_core::design_theme::ThemeChange,
    ) -> HashMap<i64, bool> {
        use audiolib_core::design_theme::ThemeChange;
        if matches!(
            change,
            ThemeChange::Create { .. } | ThemeChange::Rename { .. }
        ) {
            return HashMap::new();
        }
        let mut ids = self
            .timbre
            .state
            .lock()
            .unwrap()
            .browser
            .entries
            .iter()
            .map(|e| e.file.id)
            .collect::<HashSet<_>>();
        if let ThemeChange::Add { ids: changed, .. } | ThemeChange::Remove { ids: changed, .. } =
            change
        {
            let mut affected = HashSet::new();
            for id in changed {
                if ids.contains(id) {
                    affected.insert(*id);
                }
            }
            ids = affected;
        }
        ids.into_iter()
            .filter_map(|id| db.get_audio(id).ok().map(|f| (id, f.favorite)))
            .collect()
    }

    pub(in crate::controller) fn publish_match_favorite(
        self: &Arc<Self>,
        ui: &AppWindow,
        id: i64,
        favorite: bool,
    ) {
        self.update_match_files(
            ui,
            |file| file.id == id && file.favorite != favorite,
            |file| file.favorite = favorite,
        );
    }

    pub(in crate::controller) fn publish_match_favorites(
        self: &Arc<Self>,
        ui: &AppWindow,
        favorites: &HashMap<i64, bool>,
    ) {
        if !favorites.is_empty() {
            self.update_match_files(
                ui,
                |file| {
                    favorites
                        .get(&file.id)
                        .is_some_and(|&new| new != file.favorite)
                },
                |file| file.favorite = favorites[&file.id],
            );
        }
    }

    // Apply a committed change to every interval and parked inspector before
    // publishing. A batch can invalidate the list and projection at most once.
    pub(in crate::controller) fn update_match_files(
        self: &Arc<Self>,
        ui: &AppWindow,
        affected: impl Fn(&AudioFile) -> bool,
        update: impl Fn(&mut AudioFile),
    ) {
        let mut state = self.timbre.state.lock().unwrap();
        let Session {
            text_view,
            sound_view,
            browser,
            filters,
            ..
        } = &mut *state;
        for view in [text_view, sound_view].into_iter().flatten() {
            if let Some(file) = &mut view.file
                && affected(file)
            {
                update(file);
            }
        }
        let mut changed = false;
        let mut favorites = HashMap::new();
        for entry in browser.entries.iter_mut().filter(|e| affected(&e.file)) {
            let included = workspace::matches_file(filters, &entry.file);
            let favorite = entry.file.favorite;
            update(&mut entry.file);
            changed |= included != workspace::matches_file(filters, &entry.file);
            if favorite != entry.file.favorite {
                favorites.insert(entry.file.id, entry.file.favorite);
            }
        }
        if changed {
            self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
            state.cancel.store(true, Ordering::Release);
            ui.set_timbre_busy(false);
            state.publish_matches(ui);
            drop(state);
            if ui.get_timbre_map() {
                self.show_stars(ui);
            }
            return;
        }
        if favorites.is_empty() {
            return;
        }
        let rows = ui.get_timbre_rows();
        for (index, hit) in state.results.iter().enumerate() {
            if let Some(&favorite) = favorites.get(&hit.id)
                && let Some(mut row) = rows.row_data(index)
                && row.favorite != favorite
            {
                row.favorite = favorite;
                rows.set_row_data(index, row);
            }
        }
    }
}
