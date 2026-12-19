// app/audiolib-desktop/src/timbre/sidebar.rs
//! User-selected indexing scopes belong to a library, independently of the open text search.
use super::*;
use audiolib_core::config::{TimbreSelections, TimbreSidebar};
use std::collections::BTreeSet;
#[path = "picker.rs"]
mod picker;
use picker::{Picker, PickerModel};

#[derive(Default)]
pub(super) struct Sidebar {
    prefs: TimbreSidebar,
    library: String,
    prompt: Option<Choice>,
    plan: Option<Vec<Choice>>,
    picker_cancel: Arc<AtomicBool>,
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
            state.plan = None;
            state.picker_cancel.store(true, Ordering::Release);
        }
        ui.set_sidebar_index_prompt("".into());
        ui.set_index_picker(0);
        ui.set_index_candidates(Default::default());
        ui.set_index_all_warning(false);
        ui.set_index_style_warning(false);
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
        let marks = Arc::new(Marks::new(selected));
        if let Some(model) = ui
            .get_index_candidates()
            .as_any()
            .downcast_ref::<PickerModel>()
        {
            ui.set_index_candidates(ModelRc::new(PickerModel {
                data: model.data.clone(),
                marks: marks.clone(),
            }));
        }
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
        self.set_sidebar_choices(ui, vec![choice], active);
    }

    fn set_sidebar_choices(&self, ui: &AppWindow, choices: Vec<Choice>, active: bool) {
        let mut state = self.timbre.sidebar.lock().unwrap();
        if choices.is_empty()
            || state.library.is_empty()
            || choices.iter().any(|c| c.library != state.library)
        {
            return;
        }
        let library = state.library.clone();
        let selections = state.prefs.libraries.entry(library.clone()).or_default();
        for choice in choices {
            let entries = if choice.album {
                &mut selections.albums
            } else {
                &mut selections.folders
            };
            if active {
                entries.insert(choice.id, choice.identity);
            } else {
                entries.remove(&choice.id);
            }
        }
        if selections.folders.is_empty() && selections.albums.is_empty() {
            state.prefs.libraries.remove(&library);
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
        ui.on_index_scope_action(move |kind, query| {
            let Some(ui) = c.ui.upgrade() else { return };
            c.scope_action(&ui, kind, query.to_string());
        });
        let c = self.clone();
        ui.on_toggle_index_folder(move |row| {
            let Some(ui) = c.ui.upgrade() else { return };
            if ui.get_index_picker() != 1 || !ui.get_timbre_visible() || !c.available() {
                return;
            }
            let candidates = ui.get_index_candidates();
            let Some(model) = candidates.as_any().downcast_ref::<PickerModel>() else {
                return;
            };
            if let Some(data) = usize::try_from(row).ok().and_then(|i| model.data.toggle(i)) {
                ui.set_index_candidates(ModelRc::new(PickerModel {
                    data: Arc::new(data),
                    marks: model.marks.clone(),
                }));
            }
        });
        let c = self.clone();
        ui.on_add_index_scope(move |row| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available()
                || !ui.get_timbre_visible()
                || !ui.get_sidebar_index_allowed()
                || !ui.get_sidebar_index_enabled()
                || ui.get_index_picker() == 0
            {
                return;
            }
            let candidates = ui.get_index_candidates();
            let Some(model) = candidates.as_any().downcast_ref::<PickerModel>() else {
                return;
            };
            let Ok(row) = usize::try_from(row) else {
                return;
            };
            let library = c.timbre.sidebar.lock().unwrap().library.clone();
            c.set_sidebar_choices(&ui, model.choices(row, &library), true);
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
            let (prompt, plan) = {
                let mut state = c.timbre.sidebar.lock().unwrap();
                (state.prompt.take(), state.plan.take())
            };
            ui.set_sidebar_index_prompt("".into());
            ui.set_index_all_warning(false);
            let style_only = ui.get_index_style_warning();
            ui.set_index_style_warning(false);
            if let Some(choices) = plan {
                if !matches!(answer, 1 | 2)
                    || !c.available()
                    || !ui.get_timbre_visible()
                    || !ui.get_sidebar_index_allowed()
                    || ui.get_timbre_busy()
                {
                    return;
                }
                if !choices.is_empty()
                    && (!ui.get_sidebar_index_enabled() || choices != c.enabled_choices(&ui))
                {
                    return;
                }
                if style_only {
                    if answer == 2 {
                        c.style_control(&ui, 11);
                    }
                    return;
                }
                let scope = choices.first().map(Choice::scope).unwrap_or_default();
                ui.set_index_command_pending(true);
                ui.set_timbre_coverage(c.localized("正在统计素材…", "Planning files…"));
                ui.set_timbre_fraction(0.);
                c.index_choices(Action::Build, scope, None, answer == 2, choices);
                return;
            }
            let Some(choice) = prompt else { return };
            if !matches!(answer, 1 | 2)
                || !c.available()
                || !ui.get_sidebar_index_enabled()
                || !ui.get_sidebar_index_allowed()
                || choice.library != c.timbre.sidebar.lock().unwrap().library
            {
                return;
            }
            if !c.timbre_open(&ui) {
                return;
            }
            ui.set_match_scope_changed(false);
            // Bind retries to the confirmed row across tab switches. A new explicit
            // right-click search replaces this scope without changing running jobs.
            ui.set_timbre_scoped(!choice.album);
            ui.set_timbre_album_scope(choice.album);
            ui.set_sidebar_index_target(choice.identity.clone().into());
            c.timbre.state.lock().unwrap().pinned = Some(choice);
            ui.invoke_timbre_action(if answer == 2 { 32 } else { 11 }, 0);
        });
    }

    fn enabled_choices(&self, ui: &AppWindow) -> Vec<Choice> {
        let library = self.timbre.sidebar.lock().unwrap().library.clone();
        ui.get_timbre_scopes()
            .iter()
            .filter(|item| !item.inherited)
            .filter_map(|item| {
                Some(Choice {
                    album: !item.folder,
                    id: item.scope_id.parse().ok()?,
                    identity: item.identity.to_string(),
                    library: library.clone(),
                })
            })
            .collect()
    }

    // 1/2 browse the current library snapshot, 3 confirms the union, 4 confirms all, 5 confirms all missing Style.
    fn scope_action(self: &Arc<Self>, ui: &AppWindow, kind: i32, query: String) {
        if kind != 0
            && (!self.available()
                || !ui.get_timbre_visible()
                || ui.get_timbre_busy()
                || !ui.get_sidebar_index_allowed()
                || (kind < 4 && !ui.get_sidebar_index_enabled())
                || ui.get_sidebar_index_prompt() != "")
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut state = self.timbre.sidebar.lock().unwrap();
            state.picker_cancel.store(true, Ordering::Release);
            state.picker_cancel = cancel.clone();
        }
        if !matches!(kind, 1 | 2) {
            ui.set_index_picker(0);
        }
        ui.set_index_candidates(Default::default());
        if matches!(kind, 3..=5) {
            let choices = if kind == 3 {
                self.enabled_choices(ui)
            } else {
                vec![]
            };
            if kind == 3 && (choices.is_empty() || choices.len() > 256) {
                ui.set_timbre_message(
                    self.localized("请选择 1–256 个有效范围", "Select 1–256 valid scopes"),
                );
                return;
            }
            let n = choices.len();
            let mut state = self.timbre.sidebar.lock().unwrap();
            state.prompt = None;
            state.plan = Some(choices);
            drop(state);
            ui.set_index_all_warning(kind >= 4);
            ui.set_index_style_warning(kind == 5);
            ui.set_sidebar_index_prompt(if kind == 5 {
                self.localized(
                    "全库 · 补建已有 DSP 的全部缺失 Style 片段",
                    "Entire library · Missing Style clips in the DSP index",
                )
            } else if kind == 4 {
                self.localized(
                    "全库 · 所有可访问的目录和专辑",
                    "Entire library · All accessible folders and albums",
                )
            } else {
                self.localized(
                    &format!("已启用的 {n} 个范围 · 重叠文件只处理一次"),
                    &format!("{n} enabled scopes · Overlapping files processed once"),
                )
            });
            return;
        }
        if !matches!(kind, 1 | 2) {
            return;
        }
        ui.set_index_picker(kind);
        ui.set_index_picker_note(self.localized("读取音效库…", "Reading library…"));
        let db = self.provider();
        let app = self.clone();
        let server = self.remote_read_only();
        std::thread::spawn(move || {
            let request = audiolib_core::SearchRequest::default();
            let data = if kind == 1 {
                db.search_folders_cancellable(&request, cancel.clone())
                    .map(|mut rows| {
                        app.hide_removed_folders(&mut rows);
                        Picker::folders(rows, server, &query)
                    })
            } else {
                db.album_facets_cancellable(&request, cancel.clone())
                    .map(|rows| Picker::albums(rows, &query))
            };
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if !c.available()
                    || !Arc::ptr_eq(&db, &c.provider())
                    || cancel.load(Ordering::Acquire)
                    || ui.get_index_picker() != kind
                {
                    return;
                }
                match data {
                    Ok(data) => {
                        let state = c.timbre.sidebar.lock().unwrap();
                        let selected = state
                            .prefs
                            .libraries
                            .get(&state.library)
                            .cloned()
                            .unwrap_or_default();
                        drop(state);
                        let model = PickerModel {
                            data: Arc::new(data),
                            marks: Arc::new(Marks::new(selected)),
                        };
                        ui.set_index_picker_note(if model.row_count() == 0 {
                            if kind == 2 {
                                c.localized(
                                    "未找到有效的音效库专辑标签，可改用路径添加。",
                                    "No matching album tags. Try adding a folder.",
                                )
                            } else {
                                c.localized("未找到匹配的目录", "No matching folders")
                            }
                        } else {
                            Default::default()
                        });
                        ui.set_index_candidates(ModelRc::new(model));
                    }
                    Err(e) => ui.set_index_picker_note(e.to_string().into()),
                }
            });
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
        if ui.get_background_blocked() || ui.get_timbre_busy() {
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
        if !self.timbre_open(ui) {
            return;
        }
        {
            let mut state = self.timbre.state.lock().unwrap();
            if state.pinned.take().is_some() {
                ui.set_sidebar_index_target("".into());
            }
            if state.seeds.len() > 0 {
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
        ui.set_match_scope_changed(false);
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
