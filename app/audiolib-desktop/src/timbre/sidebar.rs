// app/audiolib-desktop/src/timbre/sidebar.rs
//! User-selected indexing scopes belong to a library, independently of the open text search.
use super::*;
use audiolib_core::config::{TimbreSelections, TimbreSidebar};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Sidebar {
    prefs: TimbreSidebar,
    library: String,
    prompt: Option<Choice>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Choice {
    library: String,
    album: bool,
    id: i64,
    identity: String,
}

enum ScopeAction {
    Toggle,
    Resume,
    Disable,
}

impl Choice {
    pub(super) fn scope(&self) -> Scope {
        Scope {
            folder_id: (!self.album).then_some(self.id),
            album_id: self.album.then_some(self.id),
        }
    }

    // Run on the index worker. Never silently turn an unavailable scope into a full build.
    pub(super) fn validate(&self, db: &SqliteProvider, cn: bool) -> Result<(), String> {
        let matches = if self.album {
            db.get_album(self.id).is_ok_and(|a| a.name == self.identity)
        } else {
            db.get_folder(self.id)
                .is_ok_and(|f| f.path == self.identity)
        };
        if !matches {
            return Err(if cn {
                "索引范围已变化，请重新选择"
            } else {
                "Index scope changed. Select it again."
            }
            .into());
        }
        Ok(())
    }
}

// Immutable snapshot for visible rows. Look up only ancestors at component boundaries.
// A server can use POSIX paths even when this client runs on Windows.
#[derive(Default)]
struct Marks {
    selected: TimbreSelections,
    parents: BTreeSet<String>,
}

impl Marks {
    fn new(selected: TimbreSelections) -> Self {
        let parents = selected
            .folders
            .values()
            .map(|p| audiolib_db::normalize_source_path_identity(p))
            .collect();
        Self { selected, parents }
    }

    fn state(&self, album: bool, id: i64, identity: &str) -> i32 {
        if !album && !self.parents.is_empty() {
            let path = audiolib_db::normalize_source_path_identity(identity);
            for (pos, _) in path.rmatch_indices('/') {
                let parent = if pos == 0 { "/" } else { &path[..pos] };
                if parent != path && self.parents.contains(parent) {
                    return 2;
                }
            }
        }
        i32::from(if album {
            self.selected
                .albums
                .get(&id)
                .is_some_and(|name| name == identity)
        } else {
            self.selected
                .folders
                .get(&id)
                .is_some_and(|path| audiolib_db::indexed_paths_equal(path, identity))
        })
    }
}

impl Controller {
    pub(in crate::controller) fn timbre_sidebar_preferences(&self) -> TimbreSidebar {
        self.timbre.sidebar.lock().unwrap().prefs.clone()
    }

    pub(in crate::controller) fn set_sidebar_library(&self, ui: &AppWindow, library: String) {
        {
            let mut state = self.timbre.sidebar.lock().unwrap();
            state.library = library;
            state.prompt = None;
        }
        ui.set_sidebar_index_prompt("".into());
        self.refresh_index_marks(ui);
    }

    fn refresh_index_marks(&self, ui: &AppWindow) {
        let state = self.timbre.sidebar.lock().unwrap();
        let ready = !state.library.is_empty();
        let selected = state
            .prefs
            .libraries
            .get(&state.library)
            .cloned()
            .unwrap_or_default();
        drop(state);
        let marks = Marks::new(selected);
        let scopes = [
            (false, &marks.selected.folders),
            (true, &marks.selected.albums),
        ]
        .into_iter()
        .flat_map(|(album, items)| items.iter().map(move |(&id, name)| (album, id, name)))
        .map(|(album, id, name)| crate::TimbreScope {
            folder: !album,
            scope_id: id.to_string().into(),
            identity: name.as_str().into(),
            inherited: marks.state(album, id, name) == 2,
        })
        .collect::<Vec<_>>();
        ui.set_timbre_scopes(ModelRc::new(VecModel::from(scopes)));
        ui.on_sidebar_index_state(move |album, id, identity, _| {
            id.parse().map_or(0, |id| marks.state(album, id, &identity))
        });
        ui.set_sidebar_index_ready(ready);
        ui.set_sidebar_index_epoch(ui.get_sidebar_index_epoch().wrapping_add(1));
    }

    fn save_sidebar(&self) {
        *self.single_click_play_pending.lock().unwrap() = true;
        self.single_click_play_wake.notify_one();
    }

    pub(super) fn set_sidebar_choice(&self, ui: &AppWindow, choice: Choice, active: bool) {
        let mut state = self.timbre.sidebar.lock().unwrap();
        if state.library != choice.library || state.library.is_empty() {
            return;
        }
        let selections = state
            .prefs
            .libraries
            .entry(choice.library.clone())
            .or_default();
        let entries = if choice.album {
            &mut selections.albums
        } else {
            &mut selections.folders
        };
        if active {
            entries.insert(choice.id, choice.identity);
        } else {
            entries.remove(&choice.id);
            if selections.albums.is_empty() && selections.folders.is_empty() {
                state.prefs.libraries.remove(&choice.library);
            }
        }
        drop(state);
        self.refresh_index_marks(ui);
        self.save_sidebar();
    }

    pub(super) fn bind_index_sidebar(self: &Arc<Self>, ui: &AppWindow) {
        let prefs = self.config.lock().unwrap().timbre_sidebar.clone();
        ui.set_sidebar_index_enabled(prefs.enabled);
        self.timbre.sidebar.lock().unwrap().prefs = prefs;
        let c = self.clone();
        ui.on_sidebar_index_setting(move |enabled| {
            c.timbre.sidebar.lock().unwrap().prefs.enabled = enabled;
            c.save_sidebar();
        });
        let c = self.clone();
        ui.on_manage_timbre_scope(move |scope, resume| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !ui.get_timbre_visible() || ui.get_timbre_busy() {
                return;
            }
            c.request_sidebar_choice(
                &ui,
                !scope.folder,
                scope.scope_id,
                scope.identity,
                if resume {
                    ScopeAction::Resume
                } else {
                    ScopeAction::Disable
                },
            );
        });
        let c = self.clone();
        ui.on_sidebar_index_request(move |album, id, identity| {
            let Some(ui) = c.ui.upgrade() else { return };
            c.request_sidebar_choice(&ui, album, id, identity, ScopeAction::Toggle);
        });
        let c = self.clone();
        ui.on_sidebar_index_answer(move |answer| {
            let Some(ui) = c.ui.upgrade() else { return };
            let prompt = c.timbre.sidebar.lock().unwrap().prompt.take();
            ui.set_sidebar_index_prompt("".into());
            let Some(choice) = prompt else { return };
            if !matches!(answer, 1 | 2)
                || !c.available()
                || !ui.get_sidebar_index_enabled()
                || !ui.get_sidebar_index_allowed()
                || choice.library != c.timbre.sidebar.lock().unwrap().library
            {
                return;
            }
            c.timbre_open(&ui);
            // Bind retries to the confirmed row across tab switches. A new explicit
            // right-click search replaces this scope without changing running jobs.
            ui.set_timbre_scoped(!choice.album);
            ui.set_timbre_album_scope(choice.album);
            ui.set_sidebar_index_target(choice.identity.clone().into());
            c.timbre.state.lock().unwrap().pinned = Some(choice);
            ui.invoke_timbre_action(if answer == 2 { 32 } else { 11 }, 0);
        });
    }

    // The context menu toggles a scope. Actions from the overview must still refer
    // to an explicit choice in this library when the event is delivered.
    fn request_sidebar_choice(
        &self,
        ui: &AppWindow,
        album: bool,
        id: slint::SharedString,
        identity: slint::SharedString,
        action: ScopeAction,
    ) {
        if !self.available()
            || !ui.get_sidebar_index_enabled()
            || !ui.get_sidebar_index_allowed()
            || identity.is_empty()
        {
            return;
        }
        let mark = ui.invoke_sidebar_index_state(
            album,
            id.clone(),
            identity.clone(),
            ui.get_sidebar_index_epoch(),
        );
        let Ok(id) = id.parse::<i64>() else { return };
        if id <= 0 || mark == 2 || (!matches!(action, ScopeAction::Toggle) && mark != 1) {
            return;
        }
        let choice = Choice {
            library: self.timbre.sidebar.lock().unwrap().library.clone(),
            album,
            id,
            identity: identity.to_string(),
        };
        if mark == 1 && !matches!(action, ScopeAction::Resume) {
            let mut session = self.timbre.state.lock().unwrap();
            if session.pinned.as_ref() == Some(&choice) {
                session.pinned = None;
                ui.set_sidebar_index_target("".into());
                ui.set_timbre_scoped(false);
                ui.set_timbre_album_scope(false);
                ui.set_timbre_only(false);
            }
            drop(session);
            self.set_sidebar_choice(ui, choice, false);
            ui.set_status(self.localized(
                "已关闭此范围，保留已有索引",
                "Scope disabled. Existing vectors kept.",
            ));
            return;
        }
        self.timbre.sidebar.lock().unwrap().prompt = Some(choice);
        ui.set_sidebar_index_prompt(identity);
    }

    // A context click does not necessarily change the audition selection. Use the row's
    // cached, stamped record so a late selection callback cannot replace the reference.
    pub(in crate::controller) fn find_similar_row(self: &Arc<Self>, ui: &AppWindow, id: i64) {
        if ui.get_background_blocked() || ui.get_ai_visible() || ui.get_timbre_busy() {
            return;
        }
        let Some(file) = self
            .result_row_index(id)
            .and_then(|i| self.records.lock().unwrap().get(i).cloned())
            .filter(|f| f.id == id && !f.missing && id > 0)
        else {
            ui.set_status(self.localized(
                "素材不可用，请重新选择",
                "Audio unavailable. Select it again.",
            ));
            return;
        };
        self.timbre_open(ui);
        {
            let mut state = self.timbre.state.lock().unwrap();
            if state.pinned.take().is_some() {
                ui.set_sidebar_index_target("".into());
            }
            if !state.seeds.refs.is_empty()
                || !state.seeds.paths.is_empty()
                || !state.seeds.imported.is_empty()
            {
                state.remember();
            }
            state.seeds = Seeds::default();
        }
        // Prefer the active checked scope without excluding other candidates.
        let enabled = ui.get_sidebar_index_enabled() && ui.get_sidebar_index_ready();
        let epoch = ui.get_sidebar_index_epoch();
        let album = enabled
            && !ui.get_album_filter_unavailable()
            && ui.invoke_sidebar_index_state(
                true,
                ui.get_album_filter_id(),
                ui.get_album_filter(),
                epoch,
            ) != 0;
        let folder = enabled
            && !album
            && ui.invoke_sidebar_index_state(
                false,
                ui.get_selected_folder_id(),
                ui.get_selected_folder_path(),
                epoch,
            ) != 0;
        ui.set_timbre_album_scope(album);
        ui.set_timbre_scoped(folder);
        ui.set_timbre_only(false);
        ui.set_timbre_keyword("".into());
        self.timbre_add(ui, None, Some((file, Range::default())));
        self.timbre_search(ui, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timbre_inheritance_is_component_bound_and_preserves_explicit_children() {
        for (parent, child) in [
            ("/shared/Foley", "/shared/Foley/Steps"),
            (r"D:\Foley", r"D:\Foley\Steps"),
            ("D:/Foley", r"d:\Foley\Steps"),
            (r"\\server\share\Foley", r"\\server\share\Foley\Steps"),
        ] {
            let mut items = TimbreSelections::default();
            items.folders.insert(1, parent.into());
            items.folders.insert(2, child.into());
            items.albums.insert(1, "Foley".into());
            let marks = Marks::new(items.clone());
            assert_eq!(marks.state(false, 1, parent), 1);
            assert_eq!(marks.state(false, 2, child), 2);
            assert_eq!(marks.state(false, 3, &format!("{parent}2/Steps")), 0);
            assert_eq!(marks.state(true, 1, "Foley"), 1);
            assert_eq!(marks.state(true, 1, "Renamed"), 0);
            items.folders.remove(&1);
            assert_eq!(Marks::new(items).state(false, 2, child), 1);
        }
    }
}
