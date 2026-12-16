// app/audiolib-desktop/src/timbre/stars.rs
//! Optional client inference and a lightweight, depth-sorted 3D scene for both channels.
use super::*;
use crate::{TimbreLink, TimbreStar};
use audiolib_core::style::Coverage;

fn coverage(c: &Coverage, backend: &str, skipped: u64, cn: bool) -> String {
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
                    return target.status().map(|c| coverage(&c, "", 0, cn));
                }
                let work = target.build(&cancel, &pause, |work| {
                    let text = coverage(&work.coverage, work.backend, work.skipped, cn);
                    let c = app.clone();
                    let id = cancel.clone();
                    post(app.ui.clone(), move |ui| {
                        if !id.load(Ordering::Acquire)
                            && Arc::ptr_eq(&c.timbre.state.lock().unwrap().worker, &id)
                        {
                            ui.set_style_coverage(text.into());
                        }
                    });
                })?;
                Ok(coverage(&work.coverage, work.backend, work.skipped, cn))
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
                if cancel.load(Ordering::Acquire) {
                    ui.set_style_coverage(c.localized(
                        "已停止，已提交的片段可继续使用",
                        "Stopped. Committed clips remain searchable.",
                    ));
                } else {
                    ui.set_style_coverage(result.unwrap_or_else(|e| e).into());
                }
            });
        });
    }
    pub(super) fn show_stars(self: &Arc<Self>, ui: &AppWindow) {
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
                if !c.available()
                    || cancel.load(Ordering::Acquire)
                    || !Arc::ptr_eq(&db, &c.provider())
                    || !ui.get_timbre_visible()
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
                if stars.iter().all(|s| (s.px - px).hypot(s.py - py) > 0.092) {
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
        let mut links = vec![];
        for (i, node) in map.nodes.iter().enumerate() {
            let a = &stars[i];
            for (k, &j) in node.neighbors.iter().enumerate() {
                let b = &stars[j];
                links.push(TimbreLink {
                    a: a.row,
                    b: b.row,
                    x1: a.px,
                    y1: a.py,
                    x2: b.px,
                    y2: b.py,
                    near: k == 0,
                });
            }
        }
        drop(session);
        stars.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        ui.set_timbre_links(ModelRc::new(VecModel::from(links)));
        ui.set_timbre_stars(ModelRc::new(VecModel::from(stars)));
    }
}
