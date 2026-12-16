// app/audiolib-desktop/src/timbre.rs
//! Acoustic search owns a transient results panel, never rewriting a text-search tab.
use super::*;
use audiolib_core::timbre::{
    Action, Bias, Feature, Hit, MAX_REFERENCES, Mode, Options, Query, Range, Reference, Source,
    Weights,
};
use audiolib_db::timbre::{local_file, resolve, stamp};
use audiolib_remote::style::Target;
#[path = "timbre/stars.rs"]
mod stars;

#[derive(Default)]
pub(super) struct Runtime {
    state: Mutex<Session>,
    control: Mutex<()>,
    sequence: AtomicU64,
}
#[derive(Default)]
struct Session {
    provider: Weak<SqliteProvider>,
    cancel: Arc<AtomicBool>,
    worker: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    projection: Option<audiolib_core::style::Map>,
    angles: [f32; 2],
    seeds: Seeds,
    previous: Vec<Seeds>,
    results: Vec<Hit>,
    current: usize,
    pending: Option<(u64, i64, String, Range, i8)>,
    job: Option<Weak<audiolib_db::timbre::Index>>,
}
#[derive(Default, Clone)]
struct Seeds {
    paths: Vec<PathBuf>,
    refs: Vec<(Reference, String)>,
    imported: Vec<Feature>,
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
    }
    fn clear_results(&mut self, ui: &AppWindow) {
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
    pub(super) fn maintain_timbre(self: &Arc<Self>) {
        if self.remote_read_only() {
            return;
        }
        let db = self.provider();
        let c = self.clone();
        std::thread::spawn(move || {
            let index = match db.migrate_timbre(None) {
                Ok(Some(index)) => index,
                Ok(None) => return,
                Err(_) => {
                    tracing::warn!("Local audio index requires attention");
                    return;
                }
            };
            if index.enabled().unwrap_or(false)
                && Arc::ptr_eq(&db, &c.provider())
                && c.available()
                && !c.remote_read_only()
            {
                let roots = c.config.lock().unwrap().allowed_scan_roots.clone();
                let mut state = c.timbre.state.lock().unwrap();
                if !c.available() || !Arc::ptr_eq(&db, &c.provider()) {
                    return;
                }
                state.provider = Arc::downgrade(&db);
                state.job = Some(Arc::downgrade(&index));
                drop(state);
                let _ = index.follow_scan(db, move |s| local_file(s, &roots));
            }
        });
    }
    pub(super) fn reset_timbre(&self) {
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
            ui.set_timbre_busy(false);
            ui.set_timbre_indexing(false);
            ui.set_timbre_paused(false);
            ui.set_timbre_coverage("".into());
            ui.set_timbre_style(false);
            ui.set_timbre_map(false);
            ui.set_style_indexing(false);
            ui.set_style_paused(false);
            ui.set_style_coverage("".into());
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
        ui.set_timbre_visible(true);
        if ui.get_timbre_style() {
            self.style_control(ui, 10)
        } else {
            self.timbre_control(Action::Status);
        }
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
        let c = self.clone();
        ui.on_timbre_drop(move |path| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available()
                || ui.get_ai_visible()
                || (!ui.get_timbre_visible() && ui.get_background_blocked())
            {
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
            if action == 1 {
                c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                let mut session = c.timbre.state.lock().unwrap();
                session.cancel.store(true, Ordering::Release);
                session.pending = None;
                drop(session);
                ui.set_timbre_busy(false);
                ui.set_timbre_visible(false);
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
                30 if !ui.get_timbre_busy() && ui.get_timbre_style() != (row == 1) => {
                    c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                    c.timbre.state.lock().unwrap().clear_results(&ui);
                    ui.set_timbre_style(row == 1);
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
                10..=14 if ui.get_timbre_style() => c.style_control(&ui, action),
                10..=14 => c.timbre_control(
                    [
                        Action::Status,
                        Action::Build,
                        Action::Pause,
                        Action::Resume,
                        Action::Cancel,
                    ][(action - 10) as usize],
                ),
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
                    if action == 25 {
                        ui.set_timbre_visible(false);
                    }
                    c.preview_timbre(&ui, i, next, serial, action == 23);
                }
                _ => {}
            }
        });
    }

    fn timbre_control(self: &Arc<Self>, action: Action) {
        let db = self.provider();
        let remote = self.remote_read_only();
        let app = self.clone();
        let cn = self.chinese.load(Ordering::Acquire);
        std::thread::spawn(move || {
            // Suppress redundant polls, but never discard a user command during a slow poll.
            let _control = if action == Action::Status {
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
                if remote {
                    let ctx = app.remote_drag_source()?;
                    if !Arc::ptr_eq(&db, &app.provider()) {
                        return Err("Source changed".to_string());
                    }
                    return ctx
                        .client
                        .timbre_control(action)
                        .map_err(|e| e.localized(cn));
                }
                let index = db.timbre(None).map_err(|e| e.to_string())?;
                if action == Action::Build {
                    let roots = app.config.lock().unwrap().allowed_scan_roots.clone();
                    let mut state = app.timbre.state.lock().unwrap();
                    if !state.provider.ptr_eq(&Arc::downgrade(&db)) || !app.available() {
                        return Err("Source changed".into());
                    }
                    state.job = Some(Arc::downgrade(&index));
                    drop(state);
                    index
                        .start(db.clone(), move |s| local_file(s, &roots))
                        .map_err(|e| e.to_string())
                } else {
                    index.control(action).map_err(|e| e.to_string())
                }
            })();
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if !Arc::ptr_eq(&db, &c.provider()) || !c.available() {
                    return;
                }
                match update {
                    Ok(p) => {
                        ui.set_timbre_indexing(p.running);
                        ui.set_timbre_paused(p.paused);
                        let label = if ui.get_chinese() {
                            format!(
                                "已索引 {} 个文件 · {} 段 · {} 个代表 · 已检查 {} · 失败 {}",
                                p.indexed, p.events, p.representatives, p.checked, p.failed
                            )
                        } else {
                            format!(
                                "Files {} · Events {} · Representatives {} · Checked {} · Failed {}",
                                p.indexed, p.events, p.representatives, p.checked, p.failed
                            )
                        };
                        ui.set_timbre_coverage(label.into());
                        if ui.get_timbre_style() {
                            return;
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
                        ui.set_timbre_indexing(false);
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
        if ui.get_timbre_busy()
            || ui.get_ai_visible()
            || (!ui.get_timbre_visible() && ui.get_background_blocked())
        {
            return Err("BUSY: finish the current desktop action".into());
        }
        ui.set_timbre_style(false);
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
        let paths = {
            let mut state = self.timbre.state.lock().unwrap();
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
            let mut run = || -> Result<Vec<(Hit, String)>, String> {
                let hits = if style {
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
                        db.timbre(None)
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
                        Ok((hit, file.filename.clone()))
                    })
                    .collect()
            };
            let result = run();
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if cancel.load(Ordering::Acquire)
                    || !Arc::ptr_eq(&db, &c.provider())
                    || !c.available()
                {
                    return;
                }
                ui.set_timbre_busy(false);
                let pairs = match result {
                    Ok(v) => v,
                    Err(e) => {
                        ui.set_timbre_message(e.into());
                        return;
                    }
                };
                let mut rows = vec![];
                let mut hits = vec![];
                for (hit, name) in pairs {
                    let first = &hit.matches[0];
                    let text = if cn {
                        format!("{} 段 · {} 个代表", hit.events, hit.representatives)
                    } else {
                        format!(
                            "Events {} · Representatives {}",
                            hit.events, hit.representatives
                        )
                    };
                    rows.push(crate::TimbreRow {
                        name: name.into(),
                        score: format!("{:.1}%", first.score * 100.).into(),
                        ordinal: format!("#{}", first.ordinal).into(),
                        detail: format!("{}  ·  {text}", describe(first, hit.rate, cn)).into(),
                    });
                    hits.push(hit);
                }
                ui.set_timbre_message(if explore && !hits.is_empty() {
                    c.localized(
                        "二次探索 · 从前三个匹配片段继续搜索，优先显示新文件。",
                        "Explore · Searched from up to three top matches. New files first.",
                    )
                } else if hits.is_empty() {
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
                c.timbre.state.lock().unwrap().results = hits;
                ui.set_timbre_rows(ModelRc::new(VecModel::from(rows)));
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
        continuous: bool,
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
            let shift = if ui.get_timbre_preview_shift() && ui.get_timbre_visible() {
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
        if continuous && more {
            Playlist {
                app: Arc::downgrade(self),
                row,
                next: index + 1,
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
                    c.preview_timbre(&ui, self.row, self.next, self.serial, true);
                }
            } else if self.started.elapsed() < Duration::from_secs(30) {
                self.poll();
            }
        });
    }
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
