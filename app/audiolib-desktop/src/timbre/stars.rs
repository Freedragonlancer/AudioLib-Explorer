// app/audiolib-desktop/src/timbre/stars.rs
//! Optional client inference and a lightweight, depth-sorted 3D scene for both channels.
use super::*;
use crate::{TimbreLink, TimbreStar};
use audiolib_core::style::Coverage;

fn quiet_note(c: &Coverage, cn: bool) -> String {
    match (c.quiet, cn) {
        (0, _) => String::new(),
        (n, true) => format!(" · 近静音 {n}"),
        (n, false) => format!(" · Quiet {n}"),
    }
}

fn coverage(c: &Coverage, backend: &str, skipped: u64, cn: bool) -> String {
    if c.total == 0 && c.quiet > 0 {
        return if cn {
            "没有可编码的代表片段"
        } else {
            "No eligible clips"
        }
        .into();
    }
    if c.total == 0 {
        return if cn {
            "请先建立 DSP 384 索引"
        } else {
            "Build DSP 384 first"
        }
        .into();
    }
    if cn {
        format!(
            "代表片段 {} / {}  ·  分配中 {}  ·  跳过 {}  {}",
            c.indexed, c.total, c.leased, skipped, backend
        )
    } else {
        format!(
            "Clips {} / {}  ·  Leased {}  ·  Skipped {}  {}",
            c.indexed, c.total, c.leased, skipped, backend
        )
    }
}

fn ratio(c: &Coverage) -> f32 {
    if c.total == 0 && c.quiet > 0 {
        return 1.;
    }
    (c.indexed as f32 / c.total.max(1) as f32).min(1.)
}
fn device_metrics(work: &audiolib_remote::style::Work, cn: bool) -> String {
    if work.backend == "idle" {
        return String::new();
    }
    let speed = work.clips_per_second;
    let mut text = if cn {
        format!(
            "{} · 本机已处理 {} 段 · {speed:.1} 段/秒",
            work.backend, work.processed
        )
    } else {
        format!(
            "{} · {} local clips · {speed:.1} clips/s",
            work.backend, work.processed
        )
    };
    if let Some(g) = &work.gpu {
        let label = if cn { "整卡显存" } else { "Board VRAM" };
        text.push_str(&format!(
            " · {label} {} / {} MiB · {}",
            g.used_mib, g.total_mib, g.name
        ));
    } else if work.backend == "CUDA" {
        text.push_str(if cn {
            " · 显存读数不可用"
        } else {
            " · VRAM unavailable"
        });
    } else if work.fallback.is_some() {
        text.push_str(if cn {
            " · CUDA 不可用，自动回退"
        } else {
            " · CUDA unavailable, automatic fallback"
        });
    }
    text
}

fn work_label(work: &audiolib_remote::style::Work, cn: bool, following: bool) -> String {
    let c = &work.coverage;
    if c.total == 0 && c.quiet > 0 {
        return coverage(c, work.backend, work.skipped, cn);
    }
    if c.total == 0 {
        return if cn {
            "正在等待 DSP 代表片段…"
        } else {
            "Waiting for DSP representatives…"
        }
        .into();
    }
    let mb = work.spectrum_bytes as f64 / 1_000_000.;
    if following && c.indexed >= c.total {
        return if cn {
            format!(
                "已编码 {} 个代表 · 跟随 DSP 更新   {} · 频谱 {mb:.1} MB",
                c.indexed, work.backend
            )
        } else {
            format!(
                "{} encoded · Following DSP   {} · {mb:.1} MB spectra",
                c.indexed, work.backend
            )
        };
    }
    let pct = ratio(c) * 100.;
    if cn {
        format!(
            "{} / {} 代表 · {pct:.1}%   {} · 频谱 {mb:.1} MB · 跳过 {}",
            c.indexed, c.total, work.backend, work.skipped
        )
    } else {
        format!(
            "{}/{} clips · {pct:.1}%   {} · {mb:.1} MB spectra · Skipped {}",
            c.indexed, c.total, work.backend, work.skipped
        )
    }
}
impl Controller {
    pub(super) fn with_target<T>(
        &self,
        db: &Arc<SqliteProvider>,
        remote: bool,
        f: impl FnOnce(Target<'_>) -> audiolib_core::Result<T>,
    ) -> Result<T, String> {
        let ctx = remote.then(|| self.remote_drag_source()).transpose()?;
        let roots = self.config.lock().unwrap().allowed_scan_roots.clone();
        if !Arc::ptr_eq(db, &self.provider()) || !self.available() {
            return Err("Source changed".into());
        }
        let target = match &ctx {
            Some(ctx) => Target::Server(&ctx.client),
            None => Target::Local(db, &roots),
        };
        f(target).map_err(|e| e.to_string())
    }
    pub(super) fn style_control(self: &Arc<Self>, ui: &AppWindow, action: i32) {
        self.style_request(ui, action, None);
    }
    pub(super) fn style_follow(self: &Arc<Self>, ui: &AppWindow, job: String) {
        self.style_request(ui, 11, Some(job));
    }
    fn style_request(self: &Arc<Self>, ui: &AppWindow, action: i32, scope: Option<String>) {
        let mut session = self.timbre.state.lock().unwrap();
        if ui.get_style_indexing() {
            match action {
                12 | 13 => {
                    session.pause.store(action == 12, Ordering::Release);
                    ui.set_style_paused(action == 12);
                }
                14 => {
                    session.worker.store(true, Ordering::Release);
                    ui.set_style_coverage(self.localized("正在停止…", "Stopping…"));
                }
                _ => {}
            }
            return;
        }
        let build = action == 11;
        if !matches!(action, 10 | 11) {
            return;
        }
        session.worker.store(true, Ordering::Release);
        session.worker = Arc::default();
        session.pause = Arc::default();
        let cancel = session.worker.clone();
        let pause = session.pause.clone();
        drop(session);
        if build {
            ui.set_style_fraction(0.);
        }
        ui.set_style_metrics(Default::default());
        ui.set_style_indexing(build);
        ui.set_style_paused(false);
        ui.set_style_coverage(if build {
            self.localized("准备本机推理…", "Preparing local inference…")
        } else {
            self.localized("读取索引…", "Reading index…")
        });
        let app = self.clone();
        let db = self.provider();
        let remote = self.remote_read_only();
        let cn = ui.get_chinese();
        std::thread::spawn(move || {
            let result = app.with_target(&db, remote, |target| {
                if !build {
                    return target
                        .status()
                        .map(|c| (coverage(&c, "", 0, cn) + &quiet_note(&c, cn), ratio(&c)));
                }
                let notify = |work: &audiolib_remote::style::Work| {
                    let text =
                        work_label(work, cn, scope.is_some()) + &quiet_note(&work.coverage, cn);
                    let fraction = ratio(&work.coverage);
                    let metrics = device_metrics(work, cn);
                    let c = app.clone();
                    let id = cancel.clone();
                    post(app.ui.clone(), move |ui| {
                        if !id.load(Ordering::Acquire)
                            && Arc::ptr_eq(&c.timbre.state.lock().unwrap().worker, &id)
                        {
                            ui.set_style_coverage(text.into());
                            ui.set_style_fraction(fraction);
                            ui.set_style_metrics(metrics.into());
                        }
                    });
                };
                let work = if let Some(job) = scope.as_deref() {
                    target.follow(job, &cancel, &pause, notify)?
                } else {
                    target.build(&cancel, &pause, notify)?
                };
                let text = if work.coverage.total == 0 && work.coverage.quiet == 0 {
                    if cn {
                        "该范围内没有可编码的代表片段"
                    } else {
                        "No representatives to encode in this selection"
                    }
                    .into()
                } else {
                    work_label(&work, cn, false) + &quiet_note(&work.coverage, cn)
                };
                Ok((text, ratio(&work.coverage)))
            });
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if !c.available()
                    || !Arc::ptr_eq(&db, &c.provider())
                    || !Arc::ptr_eq(&cancel, &c.timbre.state.lock().unwrap().worker)
                {
                    return;
                }
                ui.set_style_indexing(false);
                ui.set_style_paused(false);
                if build {
                    c.inventory(&ui, false);
                }
                if cancel.load(Ordering::Acquire) {
                    ui.set_style_coverage(c.localized(
                        "已停止，已提交的片段可继续使用",
                        "Stopped. Committed clips remain searchable.",
                    ));
                } else {
                    match result {
                        Ok((text, fraction)) => {
                            ui.set_style_coverage(text.into());
                            ui.set_style_fraction(fraction);
                        }
                        Err(e) if e.contains("client model pack not configured") => {
                            ui.set_style_coverage(c.localized(
                                "请先安装本机模型，安装后可接入 Style 或续建",
                                "Install the local model, then join Style or resume indexing",
                            ));
                            c.deploy_style(&ui, 0, String::new());
                        }
                        Err(e) => ui.set_style_coverage(e.into()),
                    }
                }
            });
        });
    }
    pub(super) fn show_stars(self: &Arc<Self>, ui: &AppWindow) {
        if !ui.get_timbre_visible() || ui.get_timbre_busy() {
            return;
        }
        let mut session = self.timbre.state.lock().unwrap();
        if session.results.is_empty() || session.projection.is_some() {
            return;
        }
        let hits = session.results.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        session.cancel = cancel.clone();
        drop(session);
        let style = ui.get_timbre_style();
        let db = self.provider();
        let remote = self.remote_read_only();
        let app = self.clone();
        ui.set_timbre_busy(true);
        std::thread::spawn(move || {
            let result = app.with_target(&db, remote, |target| target.map(&hits, style, &cancel));
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if cancel.load(Ordering::Acquire)
                    || !Arc::ptr_eq(&db, &c.provider())
                    || !ui.get_timbre_tab_open()
                {
                    return;
                }
                ui.set_timbre_busy(false);
                match result {
                    Ok(map) => {
                        c.timbre.state.lock().unwrap().projection = Some(map);
                        c.rotate_stars(&ui, 0., 0.);
                    }
                    Err(err) => {
                        ui.set_timbre_map(false);
                        ui.set_timbre_message(err.into());
                    }
                }
            });
        });
    }
    pub(super) fn rotate_stars(&self, ui: &AppWindow, x: f32, y: f32) {
        let mut session = self.timbre.state.lock().unwrap();
        if x == 0. && y == 0. {
            session.angles = [0.; 2];
        } else {
            session.angles[0] += x;
            session.angles[1] = (session.angles[1] + y).clamp(-1.55, 1.55);
        }
        let Some(map) = &session.projection else {
            return;
        };
        let (sx, cx) = session.angles[0].sin_cos();
        let (sy, cy) = session.angles[1].sin_cos();
        let mut stars: Vec<TimbreStar> = vec![];
        for (row, node) in map.nodes.iter().enumerate() {
            let [x, y, z] = node.xyz;
            let u = x * cx + z * sx;
            let w = z * cx - x * sx;
            let v = y * cy - w * sy;
            let depth = w * cy + y * sy;
            let scale = 1. / (1. - 0.22 * depth);
            let tone = &session.results[row].matches[0].tone;
            let kind = match (
                tone.iter().any(|&a| a != 255 && a >> 4 >= 9),
                tone.iter().any(|&a| a != 255 && a & 15 >= 9),
            ) {
                (true, false) => 0,
                (false, true) => 1,
                _ => 2,
            };
            // Separate coincident markers on screen only. Neighbors use the original vectors.
            let mut px = u * scale;
            let mut py = v * scale;
            for k in 1..=120 {
                if stars.iter().all(|s| {
                    let (dx, dy) = (s.px - px, s.py - py);
                    dx * dx + dy * dy > 0.092 * 0.092
                }) {
                    break;
                }
                let (sin, cos) = (k as f32 * 2.39996).sin_cos();
                let r = (k as f32).sqrt() * 0.066;
                px = u * scale + cos * r;
                py = v * scale + sin * r;
            }
            stars.push(TimbreStar {
                row: row as i32,
                px,
                py,
                depth,
                kind,
            });
        }
        // Group by result row before the depth sort. Hover and selection use
        // the original row identity even when stars cross on screen.
        let mut links = Vec::with_capacity(map.nodes.len());
        for (i, node) in map.nodes.iter().enumerate() {
            let a = &stars[i];
            let mut edges = Vec::with_capacity(node.neighbors.len());
            for &j in &node.neighbors {
                let b = &stars[j];
                edges.push(TimbreLink {
                    x1: a.px,
                    y1: a.py,
                    x2: b.px,
                    y2: b.py,
                });
            }
            links.push(ModelRc::new(VecModel::from(edges)));
        }
        drop(session);
        stars.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        if let Some(new) = replace_rows(&ui.get_timbre_links(), links) {
            ui.set_timbre_links(new);
        }
        if let Some(new) = replace_rows(&ui.get_timbre_stars(), stars) {
            ui.set_timbre_stars(new);
        }
    }
}

// Keep Slint delegates alive while rotating a fixed projection.
fn replace_rows<T: Clone + 'static>(current: &ModelRc<T>, next: Vec<T>) -> Option<ModelRc<T>> {
    if let Some(model) = current.as_any().downcast_ref::<VecModel<T>>()
        && model.row_count() == next.len()
    {
        for (i, row) in next.into_iter().enumerate() {
            model.set_row_data(i, row);
        }
        None
    } else {
        Some(ModelRc::new(VecModel::from(next)))
    }
}
