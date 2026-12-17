// app/audiolib-desktop/src/timbre.rs
//! Acoustic search owns a transient results panel, never rewriting a text-search tab.
use super::*;
use audiolib_core::similarity::{Channel, Hints, Scope};
use audiolib_core::timbre::{
    Action, Bias, Feature, Hit, MAX_REFERENCES, Mode, Options, Query, Range, Reference, Source,
    Weights,
};
use audiolib_db::timbre::{local_file, resolve, stamp};
use audiolib_remote::style::Target;
#[path = "timbre/sidebar.rs"]
mod sidebar;
#[path = "timbre/stars.rs"]
mod stars;
#[path = "timbre/tab.rs"]
mod tab;

#[derive(Default)]
pub(super) struct Runtime {
    pub(super) scan: Mutex<Option<(u64, bool)>>,
    state: Mutex<Session>,
    sidebar: Mutex<sidebar::Sidebar>,
    control: Mutex<()>,
    sequence: AtomicU64,
    overview_generation: AtomicU64,
}
#[derive(Default)]
struct Session {
    provider: Weak<SqliteProvider>,
    pinned: Option<sidebar::Choice>,
    cancel: Arc<AtomicBool>,
    worker: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    projection: Option<audiolib_core::style::Map>,
    angles: [f32; 2],
    seeds: Seeds,
    previous: Vec<Seeds>,
    results: Vec<Hit>,
    browser: tab::Matches,
    current: usize,
    pending: Option<(u64, i64, String, Range, i8)>,
    job: Option<Weak<audiolib_db::timbre::Index>>,
}
#[derive(Default, Clone)]
struct Seeds {
    paths: Vec<PathBuf>,
    refs: Vec<(Reference, String)>,
    imported: Vec<Feature>,
    positive: Vec<Reference>,
    negative: Vec<Reference>,
    explore: bool,
}
impl Session {
    fn remember(&mut self) {
        if self.previous.len() >= 8 {
            self.previous.remove(0);
        }
        self.previous.push(self.seeds.clone());
    }
    fn summary(&self, ui: &AppWindow) {
        ui.set_timbre_back(!self.previous.is_empty());
        let mut names = self
            .seeds
            .refs
            .iter()
            .map(|r| r.1.clone())
            .chain(self.seeds.paths.iter().map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }))
            .collect::<Vec<_>>();
        if !self.seeds.imported.is_empty() {
            names.push(format!(
                "REAPER · {} {}",
                self.seeds.imported.len(),
                if ui.get_chinese() { "段" } else { "clips" }
            ));
        }
        let text = if names.is_empty() {
            String::new()
        } else {
            format!(
                "{} / {MAX_REFERENCES}   ·   {}",
                self.seeds.refs.len() + self.seeds.paths.len() + self.seeds.imported.len(),
                names.join("  ·  ")
            )
        };
        ui.set_timbre_references(text.into());
        ui.set_timbre_feedback(
            if self.seeds.positive.is_empty() && self.seeds.negative.is_empty() {
                "".into()
            } else {
                format!(
                    "+{} / −{}",
                    self.seeds.positive.len(),
                    self.seeds.negative.len()
                )
                .into()
            },
        );
    }
    fn clear_results(&mut self, ui: &AppWindow) {
        self.browser = tab::Matches::default();
        ui.set_timbre_total(0);
        ui.set_timbre_folders(ModelRc::default());
        ui.set_timbre_albums(ModelRc::default());
        ui.set_timbre_folder_index(-1);
        ui.set_timbre_album_id("".into());
        ui.set_timbre_filter("".into());
        self.results.clear();
        self.projection = None;
        self.angles = [0.; 2];
        ui.set_timbre_stars(ModelRc::default());
        ui.set_timbre_links(ModelRc::default());
        self.current = 0;
        self.pending = None;
        ui.set_timbre_rows(ModelRc::default());
        ui.set_timbre_selected(-1);
        ui.set_timbre_variants(0);
        ui.set_timbre_variant("".into());
        ui.set_timbre_message("".into());
    }
}
impl Controller {
    /// Consume an explicit choice for exactly one successful scan. A missing folder is an error.
    pub(super) fn index_scanned(self: &Arc<Self>, ui: &AppWindow, session: i64, style: bool) {
        if !self.available()
            || session <= 0
            || ui.get_index_command_pending()
            || ui.get_style_indexing()
            || ui.get_timbre_indexing()
        {
            ui.set_status(self.localized(
                "未开始音色建库，请稍后在以声搜声中选择目录",
                "Index not started. Choose the folder in Find similar sounds later.",
            ));
            return;
        }
        self.timbre_open(ui);
        ui.set_index_command_pending(true);
        self.index_command(Action::Build, Scope::default(), Some(session), style, None);
    }
    pub(super) fn reset_timbre(&self) {
        self.timbre
            .overview_generation
            .fetch_add(1, Ordering::AcqRel);
        let mut state = self.timbre.state.lock().unwrap();
        state.cancel.store(true, Ordering::Release);
        state.worker.store(true, Ordering::Release);
        self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
        if let Some(index) = state.job.take().and_then(|w| w.upgrade()) {
            index.cancel_background();
        }
        *state = Session::default();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_timbre_visible(false);
            ui.set_timbre_tab_open(false);
            ui.set_sidebar_index_target("".into());
            ui.set_timbre_busy(false);
            ui.set_timbre_indexing(false);
            ui.set_timbre_paused(false);
            ui.set_timbre_coverage("".into());
            ui.set_timbre_overview(Default::default());
            ui.set_timbre_style(false);
            ui.set_timbre_map(false);
            ui.set_style_indexing(false);
            ui.set_style_paused(false);
            ui.set_style_coverage("".into());
            ui.set_timbre_scoped(false);
            ui.set_timbre_album_scope(false);
            ui.set_timbre_hybrid(false);
            ui.set_timbre_keyword("".into());
            ui.set_timbre_only(false);
            ui.set_timbre_fraction(0.);
            ui.set_style_fraction(0.);
            ui.set_index_command_pending(false);
            ui.set_index_speed("".into());
            ui.set_timbre_job_scope("".into());
            state.clear_results(&ui);
            state.summary(&ui);
        }
    }
    fn timbre_open(self: &Arc<Self>, ui: &AppWindow) {
        if !self.available() {
            return;
        }
        let db = self.provider();
        if !self
            .timbre
            .state
            .lock()
            .unwrap()
            .provider
            .ptr_eq(&Arc::downgrade(&db))
        {
            self.reset_timbre();
            self.timbre.state.lock().unwrap().provider = Arc::downgrade(&db);
        }
        if !ui.get_timbre_visible() {
            self.timbre
                .overview_generation
                .fetch_add(1, Ordering::AcqRel);
            ui.set_timbre_overview(Default::default());
        }
        ui.set_timbre_tab_open(true);
        ui.set_timbre_visible(true);
        if ui.get_sidebar_index_target().is_empty() && ui.get_selected_folder_id().is_empty() {
            ui.set_timbre_scoped(false);
        }
        if ui.get_sidebar_index_target().is_empty()
            && (ui.get_album_filter_id().is_empty() || ui.get_album_filter_unavailable())
        {
            ui.set_timbre_album_scope(false);
        }
        self.style_control(ui, 10);
        self.timbre_control(Action::Status);
    }
    fn timbre_add(&self, ui: &AppWindow, path: Option<PathBuf>, file: Option<(AudioFile, Range)>) {
        if !self.available() || ui.get_timbre_busy() {
            return;
        }
        let mut state = self.timbre.state.lock().unwrap();
        if state.seeds.refs.len() + state.seeds.paths.len() + state.seeds.imported.len()
            >= MAX_REFERENCES
        {
            ui.set_timbre_message(self.localized("最多 16 条参考", "At most 16 references"));
            return;
        }
        if let Some(path) = path {
            if !audiolib_core::is_supported_audio_extension(&path)
                || state.seeds.paths.contains(&path)
            {
                return;
            }
            state.seeds.paths.push(path);
        } else if let Some((file, range)) = file {
            if file.missing || file.id <= 0 {
                return;
            }
            let item = Reference {
                id: file.id,
                stamp: stamp(&Source::from(&file)),
                range,
            };
            if !state.seeds.refs.iter().any(|v| v.0 == item) {
                let mut text = file.filename.clone();
                if range.end != 0 {
                    text.push_str(&format!(
                        " [{:.3}–{:.3}s]",
                        range.start as f64 / file.sample_rate as f64,
                        range.end as f64 / file.sample_rate as f64
                    ));
                }
                state.seeds.refs.push((item, text));
            }
        } else {
            ui.set_timbre_message(self.localized(
                "请先选中库内素材或波形范围",
                "Select a library file or Waveform range first",
            ));
            return;
        }
        state.clear_results(ui);
        state.summary(ui);
    }
    pub(super) fn bind_timbre(self: &Arc<Self>, ui: &AppWindow) {
        self.bind_index_sidebar(ui);
        self.bind_match_tab(ui);
        let c = self.clone();
        ui.on_timbre_drop(move |path| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available() || ui.get_ai_visible() || ui.get_background_blocked() {
                return;
            }
            let path = PathBuf::from(path.as_str());
            if !audiolib_core::is_supported_audio_extension(&path) {
                return;
            }
            if !ui.get_timbre_visible() {
                c.timbre_open(&ui)
            }
            c.timbre_add(&ui, Some(path), None)
        });
        let c = self.clone();
        ui.on_timbre_rotate(move |x, y| {
            if let Some(ui) = c.ui.upgrade() {
                c.rotate_stars(&ui, x, y);
            }
        });
        let c = self.clone();
        ui.on_timbre_action(move |action, row| {
            let Some(ui) = c.ui.upgrade() else { return };
            if action == 39 {
                c.leave_match_tab(&ui);
                return;
            }
            if action == 1 {
                c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                let mut session = c.timbre.state.lock().unwrap();
                session.cancel.store(true, Ordering::Release);
                session.pending = None;
                if session.pinned.take().is_some() {
                    ui.set_sidebar_index_target("".into());
                    ui.set_timbre_scoped(false);
                    ui.set_timbre_album_scope(false);
                }
                session.seeds = Seeds::default();
                session.previous.clear();
                session.summary(&ui);
                session.clear_results(&ui);
                drop(session);
                ui.set_timbre_busy(false);
                ui.set_timbre_visible(false);
                ui.set_timbre_tab_open(false);
                return;
            }
            if !c.available() {
                return;
            }
            if action == 0 {
                c.timbre_open(&ui);
                return;
            }
            let db = c.provider();
            if !c
                .timbre
                .state
                .lock()
                .unwrap()
                .provider
                .ptr_eq(&Arc::downgrade(&db))
            {
                c.timbre_open(&ui);
                return;
            }
            match action {
                2 => {
                    let dialog = c.begin_native_dialog();
                    let cn = ui.get_chinese();
                    let owner = crate::dialogs::owner_handle(ui.window());
                    let app = c.clone();
                    std::thread::spawn(move || {
                        let result = crate::dialogs::choose(
                            false,
                            crate::dialogs::FileKind::Audio,
                            cn,
                            owner,
                        );
                        drop(dialog);
                        let control = app.clone();
                        post(app.ui.clone(), move |ui| {
                            if !ui.get_timbre_visible() || !Arc::ptr_eq(&db, &control.provider()) {
                                return;
                            }
                            match result {
                                Ok(Some(path)) => control.timbre_add(&ui, Some(path), None),
                                Ok(None) => {}
                                Err(e) => ui.set_timbre_message(e.into()),
                            }
                        });
                    });
                }
                3 => {
                    let selected = c.selected.lock().unwrap().clone();
                    c.timbre_add(&ui, None, selected.map(|f| (f, Range::default())));
                }
                4 => c.timbre_add(&ui, None, c.timbre_wave_reference()),
                5 => {
                    c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                    let mut state = c.timbre.state.lock().unwrap();
                    state.seeds = Seeds::default();
                    state.previous.clear();
                    state.summary(&ui);
                    state.clear_results(&ui);
                }
                6 => c.timbre_search(&ui, false),
                26..=28 if !ui.get_timbre_busy() => {
                    let mut s = c.timbre.state.lock().unwrap();
                    match action {
                        26 => {
                            let idx = ui.get_timbre_selected();
                            let Some(hit) = s.results.get(idx as usize) else {
                                return;
                            };
                            let m = &hit.matches[s.current];
                            let item = Reference {
                                id: hit.id,
                                stamp: hit.stamp.clone(),
                                range: m.range,
                            };
                            let Some(row) = ui.get_timbre_rows().row_data(idx as usize) else {
                                return;
                            };
                            let label = format!("{} · #{}", row.name, m.ordinal);
                            s.remember();
                            s.seeds = Seeds {
                                refs: vec![(item, label)],
                                ..Default::default()
                            };
                        }
                        27 => {
                            let Some(previous) = s.previous.pop() else {
                                return;
                            };
                            s.seeds = previous;
                        }
                        _ => {
                            if !s.seeds.explore {
                                s.remember();
                            }
                            s.seeds.explore = true;
                        }
                    }
                    let explore = s.seeds.explore;
                    s.summary(&ui);
                    drop(s);
                    c.timbre_search(&ui, explore)
                }
                7 => {
                    c.timbre
                        .state
                        .lock()
                        .unwrap()
                        .cancel
                        .store(true, Ordering::Release);
                    ui.set_timbre_busy(false);
                    ui.set_timbre_message(c.localized("已取消", "Cancelled"));
                }
                30 if !ui.get_timbre_busy()
                    && (ui.get_timbre_style() != (row == 1)
                        || ui.get_timbre_hybrid() != (row == 2)) =>
                {
                    c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                    c.timbre.state.lock().unwrap().clear_results(&ui);
                    ui.set_timbre_style(row == 1);
                    ui.set_timbre_hybrid(row == 2);
                    if row == 1 {
                        c.style_control(&ui, 10);
                    } else {
                        c.timbre_control(Action::Status);
                    }
                }
                31 if !ui.get_timbre_busy() => {
                    ui.set_timbre_map(!ui.get_timbre_map());
                    if ui.get_timbre_map() {
                        c.show_stars(&ui);
                    }
                }
                32 | 11
                    if !ui.get_index_command_pending()
                        && !ui.get_timbre_indexing()
                        && !ui.get_style_indexing() =>
                {
                    let shortcut = c.timbre.state.lock().unwrap().pinned.clone();
                    let Some(scope) = selected_scope(&ui, shortcut.as_ref()) else {
                        ui.set_timbre_message(c.localized(
                            "请重新选择有效目录或专辑",
                            "Select a valid folder or album",
                        ));
                        return;
                    };
                    if action == 11 && ui.get_timbre_style() && !scope.selected() {
                        ui.set_timbre_job_scope(
                            c.localized("已建 DSP 的素材", "Indexed DSP files"),
                        );
                        c.style_control(&ui, 11);
                        return;
                    }
                    ui.set_index_command_pending(true);
                    ui.set_timbre_job_scope(if shortcut.is_some() {
                        ui.get_sidebar_index_target()
                    } else if scope.album_id.is_some() {
                        ui.get_album_filter()
                    } else if scope.folder_id.is_some() {
                        ui.get_selected_folder_path()
                    } else {
                        c.localized("可访问目录", "Available folders")
                    });
                    ui.set_timbre_coverage(c.localized("正在统计素材…", "Planning files…"));
                    ui.set_timbre_fraction(0.);
                    c.index_command(Action::Build, scope, None, action == 32, shortcut);
                }
                34 if ui.get_timbre_indexing()
                    && !ui.get_style_indexing()
                    && !ui.get_index_command_pending() =>
                {
                    ui.set_index_command_pending(true);
                    c.index_command(Action::Status, Scope::default(), None, true, None);
                }
                33 => c.timbre_control(Action::Status),
                40 => c.refresh_timbre_overview(&ui),
                10 => {
                    c.refresh_timbre_overview(&ui);
                    c.timbre_control(Action::Status);
                    c.style_control(&ui, 10);
                }
                12..=14 if !ui.get_index_command_pending() => {
                    if ui.get_style_indexing() {
                        c.style_control(&ui, action);
                    }
                    if ui.get_timbre_indexing() {
                        ui.set_index_command_pending(true);
                        c.timbre_control(
                            [Action::Pause, Action::Resume, Action::Cancel][(action - 12) as usize],
                        );
                    }
                }
                35..=37 if !ui.get_timbre_busy() => {
                    let mut state = c.timbre.state.lock().unwrap();
                    if action == 37 {
                        state.seeds.positive.clear();
                        state.seeds.negative.clear();
                    } else {
                        let Some(hit) = state.results.get(ui.get_timbre_selected() as usize) else {
                            return;
                        };
                        let Some(m) = hit.matches.get(state.current) else {
                            return;
                        };
                        let r = Reference {
                            id: hit.id,
                            stamp: hit.stamp.clone(),
                            range: m.range,
                        };
                        state.seeds.positive.retain(|x| x != &r);
                        state.seeds.negative.retain(|x| x != &r);
                        let list = if action == 35 {
                            &mut state.seeds.positive
                        } else {
                            &mut state.seeds.negative
                        };
                        if list.len() >= 8 {
                            ui.set_timbre_message(c.localized(
                                "每组最多 8 条反馈",
                                "Up to 8 clips per feedback group",
                            ));
                            return;
                        }
                        list.push(r);
                    }
                    state.summary(&ui);
                    ui.set_timbre_message(c.localized(
                        "已更新反馈，点查找相似重新排序",
                        "Feedback updated. Search to refine.",
                    ));
                }
                38 if !ui.get_timbre_busy() => {
                    let serial = c.timbre.sequence.fetch_add(1, Ordering::AcqRel) + 1;
                    c.preview_timbre(&ui, 0, 0, serial, 38);
                }
                20..=25 | 29 => {
                    let serial = c.timbre.sequence.fetch_add(1, Ordering::AcqRel) + 1;
                    if action == 24 {
                        c.timbre.state.lock().unwrap().pending = None;
                        let _ = c.enqueue_stop();
                        return;
                    }
                    let i = if action == 20 {
                        row
                    } else {
                        ui.get_timbre_selected()
                    };
                    let old = c.timbre.state.lock().unwrap().current;
                    let next = match action {
                        21 => old.checked_sub(1).unwrap_or(usize::MAX),
                        22 => old + 1,
                        25 | 29 => old,
                        _ => 0,
                    };
                    c.preview_timbre(&ui, i, next, serial, action);
                }
                _ => {}
            }
        });
    }

    // Separate from the progress poll. A slow coverage read must not hold the job
    // control mutex or delay the first similarity query in the tab.
    fn refresh_timbre_overview(self: &Arc<Self>, ui: &AppWindow) {
        if !ui.get_timbre_visible() {
            return;
        }
        let generation = self
            .timbre
            .overview_generation
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        ui.set_timbre_overview(Default::default());
        let db = self.provider();
        let remote = self.remote_read_only();
        let app = self.clone();
        std::thread::spawn(move || {
            let summary = if remote {
                app.remote_drag_source().map_err(|_| 3).and_then(|ctx| {
                    ctx.client.timbre_coverage().map_err(|err| {
                        if matches!(err, audiolib_remote::RemoteError::NotFound(_)) {
                            2
                        } else {
                            3
                        }
                    })
                })
            } else {
                let roots = app.config.lock().unwrap().allowed_scan_roots.clone();
                db.timbre_coverage(None, &roots).map_err(|_| 3)
            };
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if generation != c.timbre.overview_generation.load(Ordering::Acquire)
                    || !ui.get_timbre_visible()
                    || remote != c.remote_read_only()
                    || !Arc::ptr_eq(&db, &c.provider())
                {
                    return;
                }
                ui.set_timbre_overview(match summary {
                    Ok(coverage) => crate::TimbreOverview {
                        state: 1,
                        folders: coverage.root_folders.to_string().into(),
                        albums: coverage.albums.to_string().into(),
                        files: coverage.files.to_string().into(),
                    },
                    Err(state) => crate::TimbreOverview {
                        state,
                        ..Default::default()
                    },
                });
            });
        });
    }

    fn timbre_control(self: &Arc<Self>, action: Action) {
        self.index_command(action, Scope::default(), None, false, None);
    }
    fn index_command(
        self: &Arc<Self>,
        action: Action,
        mut selection: Scope,
        session: Option<i64>,
        joint: bool,
        shortcut: Option<sidebar::Choice>,
    ) {
        let db = self.provider();
        let remote = self.remote_read_only();
        let app = self.clone();
        let cn = self.chinese.load(Ordering::Acquire);
        std::thread::spawn(move || {
            // Suppress redundant polls, but never discard a user command during a slow poll.
            let _control = if action == Action::Status && !joint {
                let Ok(lock) = app.timbre.control.try_lock() else {
                    return;
                };
                lock
            } else {
                app.timbre.control.lock().unwrap()
            };
            let update = (|| {
                if !Arc::ptr_eq(&db, &app.provider()) || !app.available() {
                    return Err("Source changed".to_string());
                }
                if let Some(choice) = &shortcut {
                    choice.validate(&db, cn)?;
                }
                if remote {
                    let ctx = app.remote_drag_source()?;
                    if !Arc::ptr_eq(&db, &app.provider()) {
                        return Err("Source changed".to_string());
                    }
                    return if action == Action::Build {
                        ctx.client.timbre_build_selected(selection, session)
                    } else {
                        ctx.client.timbre_control(action)
                    }
                    .map_err(|e| e.localized(cn));
                }
                if let Some(id) = session {
                    selection.folder_id = Some(
                        audiolib_db::timbre::scanned_folder(db.as_ref(), id)
                            .map_err(|e| e.to_string())?,
                    );
                }
                let index = if action == Action::Build {
                    db.timbre(None).map_err(|e| e.to_string())?
                } else if let Some(index) = db.migrate_timbre(None).map_err(|e| e.to_string())? {
                    index
                } else {
                    return Ok(Default::default());
                };
                if action == Action::Build {
                    let roots = app.config.lock().unwrap().allowed_scan_roots.clone();
                    let mut state = app.timbre.state.lock().unwrap();
                    if !state.provider.ptr_eq(&Arc::downgrade(&db)) || !app.available() {
                        return Err("Source changed".into());
                    }
                    state.job = Some(Arc::downgrade(&index));
                    drop(state);
                    index
                        .start_scoped(db.clone(), roots.clone(), selection, move |s| {
                            local_file(s, &roots)
                        })
                        .map_err(|e| e.to_string())
                } else {
                    index
                        .control(action)
                        .or_else(|err| {
                            let current = index.control(Action::Status)?;
                            if current.running {
                                Err(err)
                            } else {
                                Ok(current)
                            }
                        })
                        .map_err(|e| e.to_string())
                }
            })();
            // A job may have been started by another client. Resolve its scope from this
            // snapshot on the worker, independently of the current browser selection.
            let scope = update
                .as_ref()
                .ok()
                .filter(|p| p.running || joint)
                .map(|p| {
                    if let Some(id) = p.album_id {
                        db.get_album(id)
                            .map(|a| a.name)
                            .unwrap_or_else(|_| format!("#{id}"))
                    } else if let Some(id) = p.folder_id {
                        db.get_folder(id)
                            .map(|f| f.path)
                            .unwrap_or_else(|_| format!("#{id}"))
                    } else if cn {
                        "可访问目录".to_owned()
                    } else {
                        "Available folders".to_owned()
                    }
                });
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if !Arc::ptr_eq(&db, &c.provider()) || !c.available() {
                    return;
                }
                if let Some(name) = scope {
                    ui.set_timbre_job_scope(name.into());
                }
                if action != Action::Status || joint {
                    ui.set_index_command_pending(false);
                }
                match update {
                    Ok(p) => {
                        if let Some(choice) = shortcut
                            && p.folder_id == selection.folder_id
                            && p.album_id == selection.album_id
                            && p.error.is_none()
                            && !p.cancelled
                        {
                            c.set_sidebar_choice(&ui, choice, true);
                        }
                        let finished =
                            !p.running && (ui.get_timbre_indexing() || action == Action::Build);
                        ui.set_timbre_indexing(p.running);
                        if finished && !joint && !ui.get_style_indexing() && ui.get_timbre_visible()
                        {
                            c.style_control(&ui, 10);
                        }
                        ui.set_timbre_paused(p.paused);
                        let fraction = if p.total == 0 {
                            0.
                        } else {
                            (p.checked as f32 / p.total as f32).min(1.)
                        };
                        ui.set_timbre_fraction(fraction);
                        if p.total > 0 {
                            let secs = p.elapsed_ms / 1000;
                            let speed = (p.input_bytes as f64 / 1000.) / p.elapsed_ms.max(1) as f64;
                            ui.set_index_speed(
                                format!(
                                    "{:02}:{:02}:{:02}   ·   {:.1} MB/s",
                                    secs / 3600,
                                    (secs / 60) % 60,
                                    secs % 60,
                                    speed
                                )
                                .into(),
                            );
                        } else {
                            ui.set_index_speed("".into());
                        }
                        let label = if p.total > 0 {
                            let reused = p.checked.saturating_sub(p.updated + p.failed);
                            if cn {
                                format!(
                                    "{} / {} 文件 · {:.1}%   新增 {} · 复用 {} · 失败 {} · {} 路",
                                    p.checked,
                                    p.total,
                                    fraction * 100.,
                                    p.updated,
                                    reused,
                                    p.failed,
                                    p.workers
                                )
                            } else {
                                format!(
                                    "{}/{} files · {:.1}%   New {} · Reused {} · Errors {} · {} workers",
                                    p.checked,
                                    p.total,
                                    fraction * 100.,
                                    p.updated,
                                    reused,
                                    p.failed,
                                    p.workers
                                )
                            }
                        } else if p.running && p.job.is_some() {
                            if cn {
                                "正在统计可用素材…"
                            } else {
                                "Planning eligible files…"
                            }
                            .into()
                        } else if p.job.is_some() && !p.cancelled && p.error.is_none() {
                            if cn {
                                "该范围内没有可处理的文件"
                            } else {
                                "No eligible files in this selection"
                            }
                            .into()
                        } else if cn {
                            format!(
                                "{} 个文件 · {} 段 · {} 个代表 · 已检查 {} · 失败 {}",
                                p.indexed, p.events, p.representatives, p.checked, p.failed
                            )
                        } else {
                            format!(
                                "Files {} · Events {} · Representatives {} · Checked {} · Errors {}",
                                p.indexed, p.events, p.representatives, p.checked, p.failed
                            )
                        };
                        ui.set_timbre_coverage(label.into());
                        if joint {
                            if let Some(job) = p.job {
                                c.style_follow(&ui, job);
                            } else {
                                ui.set_style_coverage(c.localized(
                                    "请升级服务端以使用联合建库",
                                    "Upgrade the server for combined indexing",
                                ));
                            }
                        }
                        if let Some(error) = p.error {
                            ui.set_timbre_message(error.into())
                        }
                        if p.cancelled {
                            ui.set_timbre_message(c.localized(
                                "构建已停止，可继续更新",
                                "Indexing stopped. Update to resume.",
                            ))
                        }
                    }
                    Err(e) => {
                        ui.set_timbre_coverage(e.into());
                        if action == Action::Build {
                            ui.set_timbre_job_scope("".into());
                        }
                        // A failed pause must not leave the encoder stranded.
                        if action == Action::Pause && ui.get_style_indexing() {
                            c.style_control(&ui, 13);
                        }
                    }
                }
            })
        });
    }
    /// Receive a local DAW selection as descriptors. No source path ever crosses the pipe.
    pub(super) fn timbre_import(
        self: &Arc<Self>,
        ui: &AppWindow,
        features: Vec<Feature>,
    ) -> Result<(), String> {
        if ui.get_timbre_busy() || ui.get_ai_visible() || ui.get_background_blocked() {
            return Err("BUSY: finish the current desktop action".into());
        }
        ui.set_timbre_style(false);
        ui.set_timbre_hybrid(false);
        self.timbre_open(ui);
        let mut s = self.timbre.state.lock().unwrap();
        if !s.seeds.paths.is_empty() || !s.seeds.refs.is_empty() || !s.seeds.imported.is_empty() {
            s.remember();
        }
        s.seeds = Seeds {
            imported: features,
            ..Default::default()
        };
        s.summary(ui);
        drop(s);
        self.timbre_search(ui, false);
        Ok(())
    }
    fn timbre_search(self: &Arc<Self>, ui: &AppWindow, explore: bool) {
        let cancel = Arc::new(AtomicBool::new(false));
        let db = self.provider();
        let remote = self.remote_read_only();
        let mut query = Query::new(Options {
            mode: match ui.get_timbre_mode() {
                1 => Mode::Timbre,
                2 => Mode::Envelope,
                3 => Mode::Movement,
                4 => Mode::Pitch,
                5 => Mode::Custom,
                _ => Mode::Overall,
            },
            bias: match ui.get_timbre_bias() {
                1 => Bias::Tonal,
                2 => Bias::Noise,
                _ => Bias::Auto,
            },
            weights: Weights {
                overall: ui.get_timbre_overall_weight().round() as u8,
                timbre: ui.get_timbre_colour_weight().round() as u8,
                movement: ui.get_timbre_movement_weight().round() as u8,
                envelope: ui.get_timbre_envelope_weight().round() as u8,
                pitch: ui.get_timbre_pitch_weight().round() as u8,
            },
            transpose: ui.get_timbre_transpose(),
            dtw: ui.get_timbre_dtw(),
            explore,
            strict_pitch: ui.get_timbre_pitch(),
            strict_duration: ui.get_timbre_duration(),
            group_files: ui.get_timbre_grouped(),
            ..Default::default()
        });
        let style = ui.get_timbre_style();
        if !style && query.options.mode == Mode::Custom && query.options.weights.values() == [0; 5]
        {
            ui.set_timbre_message(self.localized(
                "请将至少一项权重调到 0 以上",
                "Raise at least one weight above zero",
            ));
            return;
        }
        let shortcut = self.timbre.state.lock().unwrap().pinned.clone();
        let Some(scope) = selected_scope(ui, shortcut.as_ref()) else {
            ui.set_timbre_message(
                self.localized("请重新选择检索范围", "Select the search scope again"),
            );
            return;
        };
        let hybrid = ui.get_timbre_hybrid();
        let mut hints = Hints {
            scope,
            prefer: scope.selected() && !ui.get_timbre_only(),
            keyword: ui.get_timbre_keyword().trim().to_string(),
            channel: if hybrid {
                Channel::Auto
            } else if style {
                Channel::Style128
            } else {
                Channel::Dsp384
            },
            ..Default::default()
        };
        let paths = {
            let mut state = self.timbre.state.lock().unwrap();
            hints.positive = state.seeds.positive.clone();
            hints.negative = state.seeds.negative.clone();
            state.cancel.store(true, Ordering::Release);
            state.cancel = cancel.clone();
            state.clear_results(ui);
            state.seeds.explore = explore;
            query.features = state.seeds.imported.clone();
            query.refs = state.seeds.refs.iter().map(|v| v.0.clone()).collect();
            state.seeds.paths.clone()
        };
        self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
        ui.set_timbre_busy(true);
        ui.set_timbre_message(
            self.localized("正在分析参考音并匹配…", "Analysing and matching audio…"),
        );
        let app = self.clone();
        let cn = ui.get_chinese();
        std::thread::spawn(move || {
            let enhanced = hybrid
                || scope.selected()
                || !hints.keyword.is_empty()
                || !hints.positive.is_empty()
                || !hints.negative.is_empty();
            let mut labels = vec![];
            let mut warnings = vec![];
            let mut run = || -> Result<Vec<(Hit, AudioFile)>, String> {
                let hits = if enhanced {
                    let result = app.with_target(&db, remote, |t| {
                        t.assist(&query, &paths, Range::default(), hints.clone(), &cancel)
                    })?;
                    warnings = result.warnings;
                    result
                        .results
                        .into_iter()
                        .map(|ranked| {
                            let e = ranked.evidence;
                            let mut parts = vec![];
                            if let Some(n) = e.dsp_rank {
                                parts.push(format!("DSP #{n}"))
                            }
                            if let Some(n) = e.style_rank {
                                parts.push(format!("Style #{n}"))
                            }
                            if e.in_scope {
                                parts.push(if cn { "选定库" } else { "In scope" }.to_owned());
                            }
                            if e.keyword_fraction > 0. {
                                parts.push(if cn { "关键词" } else { "Keyword" }.to_owned());
                            }
                            if let Some(hz) = e.summary.peak_hz {
                                parts.push(format!("{hz} Hz"))
                            }
                            labels.push(parts.join(" · "));
                            ranked.hit
                        })
                        .collect()
                } else if style {
                    app.with_target(&db, remote, |target| {
                        target.search(&query, &paths, Range::default(), &cancel)
                    })?
                } else {
                    audiolib_audio::timbre::add_references(
                        &mut query,
                        &paths,
                        Range::default(),
                        &cancel,
                    )
                    .map_err(|e| e.to_string())?;
                    if cancel.load(Ordering::Acquire) {
                        return Ok(vec![]);
                    }
                    if remote {
                        let ctx = app.remote_drag_source()?;
                        if !Arc::ptr_eq(&db, &app.provider()) || cancel.load(Ordering::Acquire) {
                            return Ok(vec![]);
                        }
                        ctx.client
                            .timbre_search(&query)
                            .map_err(|e| e.localized(cn))?
                    } else {
                        let roots = app.config.lock().unwrap().allowed_scan_roots.clone();
                        db.existing_timbre(None)
                            .and_then(|index| {
                                index.search(
                                    db.as_ref(),
                                    &query,
                                    |s| local_file(s, &roots),
                                    &cancel,
                                )
                            })
                            .map_err(|e| e.to_string())?
                    }
                };
                hits.into_iter()
                    .map(|hit| {
                        let file = resolve(db.as_ref(), &hit).map_err(|e| e.to_string())?;
                        Ok((hit, file))
                    })
                    .collect()
            };
            let result = run().and_then(|pairs| {
                tab::Matches::collect(db.as_ref(), pairs, &labels, enhanced, cn, &cancel)
            });
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if cancel.load(Ordering::Acquire)
                    || !Arc::ptr_eq(&db, &c.provider())
                    || !ui.get_timbre_tab_open()
                {
                    return;
                }
                ui.set_timbre_busy(false);
                let browser = match result {
                    Ok(v) => v,
                    Err(e) => {
                        ui.set_timbre_message(e.into());
                        return;
                    }
                };
                let empty = browser.total() == 0;
                ui.set_timbre_message(if hybrid && !warnings.is_empty() {
                    c.localized(
                        "Style 未提供候选，本次使用 DSP 结果。",
                        "No Style candidates. Showing DSP results.",
                    )
                } else if explore && !empty {
                    c.localized(
                        "二次探索 · 从前三个匹配片段继续搜索，优先显示新文件。",
                        "Explore · Searched from up to three top matches. New files first.",
                    )
                } else if empty {
                    c.localized(
                        "没有匹配。请检查索引或放宽限制。",
                        "No matches. Check the index or relax the filters.",
                    )
                } else {
                    c.localized(
                        "点击结果试听匹配片段，定位波形后可调整选区并拖出。",
                        "Click to audition. Open Waveform to adjust the range and drag it out.",
                    )
                });
                let mut session = c.timbre.state.lock().unwrap();
                session.browser = browser;
                session.browser.publish_sidebar(&ui);
                session.publish_matches(&ui);
                drop(session);
                if ui.get_timbre_map() {
                    c.show_stars(&ui);
                }
            });
        });
    }

    fn preview_timbre(
        self: &Arc<Self>,
        ui: &AppWindow,
        row: i32,
        index: usize,
        serial: u64,
        action: i32,
    ) {
        if serial != self.timbre.sequence.load(Ordering::Acquire) || !self.available() {
            return;
        }
        let (id, stamp, range, more, shift) = {
            let mut s = self.timbre.state.lock().unwrap();
            if !s.provider.ptr_eq(&Arc::downgrade(&self.provider())) {
                return;
            }
            let Some(hit) = s.results.get(row as usize) else {
                return;
            };
            let n = hit.matches.len();
            let j = if index == usize::MAX {
                n - 1
            } else {
                index % n
            };
            let m = &hit.matches[j];
            ui.set_timbre_selected(row);
            ui.set_timbre_variants(n as i32);
            ui.set_timbre_variant(
                format!(
                    "#{} · {} / {}   {}",
                    m.ordinal,
                    j + 1,
                    n,
                    describe(m, hit.rate, ui.get_chinese())
                )
                .into(),
            );
            let shift = if action != 25 && ui.get_timbre_preview_shift() && ui.get_timbre_visible()
            {
                m.semitones
            } else {
                0
            };
            let value = (hit.id, hit.stamp.clone(), m.range, j + 1 < n, shift);
            s.current = j;
            value
        };
        let previous = self.selection_generation.load(Ordering::Acquire);
        self.select_id(id, false);
        let generation = self.selection_generation.load(Ordering::Acquire);
        if generation != previous + 1 {
            return;
        }
        self.timbre.state.lock().unwrap().pending = Some((generation, id, stamp, range, shift));
        let batch = action == 38 && row + 1 < (ui.get_timbre_rows().row_count().min(12) as i32);
        if (action == 23 && more) || batch {
            Playlist {
                app: Arc::downgrade(self),
                row: if batch { row + 1 } else { row },
                next: if batch { 0 } else { index + 1 },
                action,
                serial,
                generation,
                old_session: self.audio.status().play_session_id,
                range,
                started: Instant::now(),
            }
            .poll();
        }
    }
    pub(super) fn apply_timbre_range(self: &Arc<Self>, ui: &AppWindow, file: &AudioFile) {
        let Some((generation, id, key, range, shift)) =
            self.timbre.state.lock().unwrap().pending.take()
        else {
            return;
        };
        if generation != self.selection_generation.load(Ordering::Acquire) || file.id != id {
            return;
        }
        if stamp(&Source::from(file)) != key || file.sample_rate == 0 {
            ui.set_timbre_message(
                self.localized("文件已变化，请重新搜索", "File changed. Search again."),
            );
            return;
        }
        let rate = file.sample_rate as f64;
        self.commit_range_preview(
            range.start as f64 / rate,
            range.end as f64 / rate,
            Some(shift),
        );
    }
}
/// A single pending callback owns this state. Cancellation never leaves a self-referencing timer.
struct Playlist {
    app: Weak<Controller>,
    row: i32,
    next: usize,
    action: i32,
    serial: u64,
    generation: u64,
    old_session: u64,
    range: Range,
    started: Instant,
}
impl Playlist {
    fn poll(self) {
        slint::Timer::single_shot(Duration::from_millis(80), move || {
            let Some(c) = self.app.upgrade() else { return };
            if self.serial != c.timbre.sequence.load(Ordering::Acquire) || !c.available() {
                return;
            }
            let status = c.audio.status();
            let current = c.selection_generation.load(Ordering::Acquire);
            if !(self.generation..=self.generation + 1).contains(&current) {
                return;
            }
            if status.play_session_id != self.old_session
                && status.state == PlaybackState::Ended
                && status.playback_range.is_some_and(|r| {
                    r.start_frame == self.range.start && r.end_frame == self.range.end
                })
            {
                if let Some(ui) = c.ui.upgrade() {
                    c.preview_timbre(&ui, self.row, self.next, self.serial, self.action);
                }
            } else if self.started.elapsed() < Duration::from_secs(30) {
                self.poll();
            }
        });
    }
}
fn selected_scope(ui: &AppWindow, shortcut: Option<&sidebar::Choice>) -> Option<Scope> {
    if let Some(choice) = shortcut {
        return Some(choice.scope());
    }
    let mut scope = Scope::default();
    if ui.get_timbre_scoped() {
        scope.folder_id = Some(ui.get_selected_folder_id().parse().ok()?);
    }
    if ui.get_timbre_album_scope() {
        if ui.get_album_filter_unavailable() {
            return None;
        }
        scope.album_id = Some(ui.get_album_filter_id().parse().ok()?);
    }
    scope.validate().ok()?;
    Some(scope)
}
fn describe(m: &audiolib_core::timbre::Match, rate: u32, cn: bool) -> String {
    let t = m.tone.iter().any(|&b| b != 255 && b >> 4 >= 9);
    let n = m.tone.iter().any(|&b| b != 255 && b & 15 >= 9);
    let kind = match (t, n, cn) {
        (true, false, true) => "音调",
        (true, false, false) => "Tonal",
        (false, true, true) => "噪声",
        (false, true, false) => "Noise",
        (_, _, true) => "混合",
        _ => "Mixed",
    };
    let transposition = if m.semitones == 0 {
        String::new()
    } else {
        format!("  ·  {:+} {}", m.semitones, if cn { "半音" } else { "st" })
    };
    format!(
        "{:.3} – {:.3} s  ·  {kind}{transposition}",
        m.range.start as f64 / rate as f64,
        m.range.end as f64 / rate as f64
    )
}
