// app/audiolib-desktop/src/timbre/manager.rs
//! Library Manager uses the same provider, build job and inference pack as the search tab.
use super::*;
use crate::{IndexInventoryView, IndexedLocation, StylePack};
use audiolib_core::timbre::IndexInventory;
use audiolib_remote::style::{
    Encoder,
    device::{self, Mode},
    install,
};

fn device_note(backend: &str, warning: Option<&str>, cn: bool) -> String {
    let mut result = if cn {
        format!("校验通过 · 实际推理 {backend}")
    } else {
        format!("Verified · Inference on {backend}")
    };
    if let Some(reason) = warning {
        let short = reason
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(120)
            .collect::<String>();
        result.push_str(if cn {
            " · CUDA 不可用，已回退 CPU · "
        } else {
            " · CUDA unavailable, using CPU · "
        });
        result.push_str(&short);
    }
    result
}

fn size(bytes: u64) -> String {
    if bytes == 0 {
        return "0 MiB".into();
    }
    if bytes < 1024 * 1024 {
        return format!("{} KiB", bytes.div_ceil(1024));
    }
    format!("{:.1} MiB", bytes as f64 / 1048576.)
}

type Locations = Vec<(String, String, u64)>;

fn resolve_locations(
    rows: &[(i64, u64)],
    current: impl Fn() -> bool,
    lookup: impl Fn(i64) -> Option<(String, String)>,
) -> Locations {
    let mut result: Locations = rows
        .iter()
        .take_while(|_| current())
        .map(|&(id, count)| {
            let (name, path) = lookup(id).unwrap_or_else(|| (format!("#{id}"), String::new()));
            (name, path, count)
        })
        .collect();
    result.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    result
}

fn model(rows: Locations) -> ModelRc<IndexedLocation> {
    ModelRc::new(VecModel::from(
        rows.into_iter()
            .map(|(name, path, count)| IndexedLocation {
                name: name.into(),
                path: path.into(),
                files: count.to_string().into(),
            })
            .collect::<Vec<_>>(),
    ))
}

fn describe(
    inv: IndexInventory,
    style: audiolib_core::style::Coverage,
    cn: bool,
) -> IndexInventoryView {
    let c = inv.coverage;
    let s = inv.storage;
    let summary = if cn {
        format!(
            "{} 个根目录 · {} 个专辑 · {} 个有效文件",
            c.root_folders, c.albums, c.files
        )
    } else {
        format!(
            "{} root folders · {} albums · {} valid files",
            c.root_folders, c.albums, c.files
        )
    };
    let bytes = |disk, mem| {
        if cn {
            format!("磁盘 {}  ·  向量内存 {}", size(disk), size(mem))
        } else {
            format!("Disk {}  ·  Vectors in memory {}", size(disk), size(mem))
        }
    };
    let clips = if cn {
        format!(
            "代表片段 {} / {} · 近静音 {}",
            style.indexed, style.total, style.quiet
        )
    } else {
        format!(
            "Representatives {} / {} · Quiet {}",
            style.indexed, style.total, style.quiet
        )
    };
    IndexInventoryView {
        summary: summary.into(),
        dsp: format!(
            "DSP 384    {}  ·  {}",
            bytes(s.dsp_disk, s.dsp_memory),
            if cn {
                format!("{} 个文件", c.files)
            } else {
                format!("{} files", c.files)
            }
        )
        .into(),
        style: format!(
            "Style 128    {}  ·  {}",
            bytes(s.style_disk, s.style_memory),
            clips
        )
        .into(),
        cached: s.dsp_memory > 0 || s.style_memory > 0,
        ..Default::default()
    }
}

impl Controller {
    pub(super) fn bind_timbre_manager(self: &Arc<Self>, ui: &AppWindow) {
        let c = self.clone();
        ui.on_style_deploy(move |action, link| {
            let Some(ui) = c.ui.upgrade() else { return };
            if c.available() && (ui.get_timbre_visible() || ui.get_index_manager_open()) {
                c.deploy_style(&ui, action, link.trim().to_owned());
            }
        });
        let c = self.clone();
        ui.on_index_management(move |action| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available()
                || !ui.get_index_manager_open()
                || c.remote_read_only() != ui.get_remote_mode()
            {
                return;
            }
            if !matches!(action, 0 | 33) && !ui.get_index_manageable() {
                return;
            }
            match action {
                0 | 1 => {
                    if action == 1
                        && (ui.get_inventory_loading()
                            || ui.get_style_indexing()
                            || ui.get_timbre_indexing())
                    {
                        return;
                    }
                    c.deploy_style(&ui, 0, String::new());
                    c.timbre_control(Action::Status);
                    c.inventory(&ui, action == 1);
                }
                33 => c.timbre_control(Action::Status),
                12..=14 => c.control_index_job(&ui, action),
                _ => {}
            }
        });
    }
    pub(super) fn control_index_job(self: &Arc<Self>, ui: &AppWindow, action: i32) {
        if ui.get_style_indexing() {
            self.style_control(ui, action);
        }
        if ui.get_timbre_indexing() {
            ui.set_index_command_pending(true);
            self.timbre_control(
                [Action::Pause, Action::Resume, Action::Cancel][(action - 12) as usize],
            );
        }
    }
    pub(super) fn inventory(self: &Arc<Self>, ui: &AppWindow, release: bool) {
        if !ui.get_index_manager_open() {
            return;
        }
        let generation = self
            .timbre
            .inventory_generation
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        let db = self.provider();
        let remote = self.remote_read_only();
        let locations = if remote {
            ui.get_sm_page() == 1
        } else {
            ui.get_sm_local_page() == 0
        };
        let app = self.clone();
        let cn = ui.get_chinese();
        ui.set_inventory_loading(true);
        std::thread::spawn(move || {
            let current = || {
                app.available()
                    && app.timbre.inventory_generation.load(Ordering::Acquire) == generation
                    && Arc::ptr_eq(&db, &app.provider())
            };
            let result = app.with_target(&db, remote, |target| {
                if !current() {
                    return Err(audiolib_core::Error::Cancelled);
                }
                let inv = match target {
                    Target::Server(client) => {
                        if release {
                            client
                                .release_timbre_memory()
                                .map_err(audiolib_core::Error::from)?;
                        }
                        client.timbre_inventory().map_err(|e| match e {
                            audiolib_remote::RemoteError::NotFound(_) => {
                                audiolib_core::Error::Validation(
                                    if cn {
                                        "请升级服务器以查看音色索引明细"
                                    } else {
                                        "Update the server to view timbre index details"
                                    }
                                    .into(),
                                )
                            }
                            other => other.into(),
                        })?
                    }
                    Target::Local(provider, roots) => {
                        if release && let Some(index) = provider.migrate_timbre(None)? {
                            index.release_memory()?;
                        }
                        provider.timbre_inventory(None, roots)?
                    }
                };
                let (folders, albums) = if locations {
                    (
                        resolve_locations(&inv.folders, current, |id| {
                            db.get_folder(id).ok().map(|x| (x.name, x.path))
                        }),
                        resolve_locations(&inv.albums, current, |id| {
                            db.get_album(id)
                                .ok()
                                .map(|x| (x.name, x.folder_path.unwrap_or_default()))
                        }),
                    )
                } else {
                    Default::default()
                };
                let style = if locations {
                    Default::default()
                } else {
                    target.status()?
                };
                Ok((inv, style, folders, albums))
            });
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if generation != c.timbre.inventory_generation.load(Ordering::Acquire)
                    || !Arc::ptr_eq(&db, &c.provider())
                {
                    return;
                }
                ui.set_inventory_loading(false);
                if !ui.get_index_manager_open() || c.remote_read_only() != remote {
                    return;
                }
                ui.set_index_inventory(match result {
                    Ok((inv, style, folders, albums)) => IndexInventoryView {
                        folders: model(folders),
                        albums: model(albums),
                        ..describe(inv, style, cn)
                    },
                    Err(e) => IndexInventoryView {
                        error: e.into(),
                        ..Default::default()
                    },
                });
            });
        });
    }

    // 0 probes the local files only. Downloads require a deliberate click on this device.
    pub(super) fn deploy_style(self: &Arc<Self>, ui: &AppWindow, action: i32, link: String) {
        let mut slot = self.timbre.deployment.lock().unwrap();
        if let Some(id) = slot.as_ref() {
            if action == 3 {
                id.store(true, Ordering::Release);
            }
            return;
        }
        // The units digit selects an operation. The tens digit carries the requested mode.
        let mode = match action / 10 {
            0 => Mode::Auto,
            1 => Mode::Cuda,
            2 => Mode::Cpu,
            _ => return,
        };
        let action = action % 10;
        if !matches!(action, 0..=2 | 4 | 5) || (action != 0 && ui.get_style_indexing()) {
            return;
        }
        let mut needs_source = ui.get_style_pack().needs_source;
        let cancel = Arc::new(AtomicBool::new(false));
        if action != 0 {
            *slot = Some(cancel.clone());
            ui.set_style_pack(StylePack {
                busy: true,
                progress: if action == 4 { 100 } else { 0 },
                ..Default::default()
            });
        }
        drop(slot);
        let revision = self.timbre.pack_revision.fetch_add(1, Ordering::AcqRel) + 1;
        let dialog = (action == 2).then(|| self.begin_native_dialog());
        let owner = crate::dialogs::owner_handle(ui.window());
        let db = self.provider();
        let app = self.clone();
        let remote = self.remote_read_only();
        let cn = ui.get_chinese();
        std::thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                if action == 0 {
                    return Ok(String::new());
                }
                if action == 4 {
                    let encoder = Encoder::verify().map_err(|e| e.to_string())?;
                    return Ok(device_note(encoder.backend(), encoder.fallback(), cn));
                }
                let previous = std::cell::Cell::new(-1);
                let update = |percent: i32| {
                    if previous.replace(percent) == percent {
                        return;
                    }
                    let c = app.clone();
                    post(app.ui.clone(), move |ui| {
                        if revision == c.timbre.pack_revision.load(Ordering::Acquire)
                            && ui.get_style_pack().busy
                        {
                            ui.set_style_pack(StylePack {
                                busy: true,
                                progress: percent,
                                ..Default::default()
                            });
                        }
                    });
                };
                if action != 5 {
                    let file = if let Some(guard) = dialog {
                        let chosen = crate::dialogs::choose(
                            false,
                            crate::dialogs::FileKind::StyleModel,
                            cn,
                            owner,
                        );
                        drop(guard);
                        let Some(file) = chosen? else {
                            return Ok(String::new());
                        };
                        Some(file)
                    } else {
                        None
                    };
                    let url = (action == 1 && !link.is_empty()).then_some(link.as_str());
                    if !Arc::ptr_eq(&db, &app.provider()) || !app.available() {
                        return Ok(String::new());
                    }
                    let setup = install::install_auto(
                        file.as_deref(),
                        url,
                        &cancel,
                        |n, total| update((n * 20 / total) as i32),
                        || {
                            if !remote {
                                return Ok(None);
                            }
                            let ctx = app
                                .remote_drag_source()
                                .map_err(audiolib_core::Error::Validation)?;
                            if !Arc::ptr_eq(&db, &app.provider()) || !app.available() {
                                return Err(audiolib_core::Error::Cancelled);
                            }
                            Ok(Some(ctx.client))
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    if setup == install::Setup::ChooseSource {
                        needs_source = true;
                        return Ok(String::new());
                    }
                }
                update(20);
                let choice = device::apply(mode, &cancel, |n, total| {
                    update(20 + (79 * n / total) as i32)
                })
                .map_err(|e| e.to_string())?;
                update(100);
                if choice.restart {
                    return Ok(if cn {
                        "设备已保存，请重启客户端加载新运行库"
                    } else {
                        "Device saved. Restart the client to load the new runtime."
                    }
                    .into());
                }
                Ok(device_note(
                    choice.backend.unwrap_or("CPU"),
                    choice.warning.as_deref(),
                    cn,
                ))
            })();
            let ready = install::configured();
            let reusable = device::reusable();
            let locked = std::env::var_os("AUDIOLIB_STYLE_DEVICE").is_some();
            let selected = match device::Mode::current() {
                Ok(Mode::Cuda) => 1,
                Ok(Mode::Cpu) => 2,
                _ => 0,
            };
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if revision != c.timbre.pack_revision.load(Ordering::Acquire) {
                    return;
                }
                c.timbre.deployment.lock().unwrap().take();
                let note = if action == 0 && ready == ui.get_style_pack().ready {
                    ui.get_style_pack().note
                } else if cancel.load(Ordering::Acquire) {
                    c.localized("已取消安装", "Installation cancelled")
                } else {
                    result.unwrap_or_else(|e| e).into()
                };
                ui.set_style_pack(StylePack {
                    ready,
                    note,
                    needs_source: needs_source && !ready,
                    device: selected,
                    reusable,
                    locked,
                    no_cuda_download: !cfg!(all(target_os = "windows", target_arch = "x86_64")),
                    ..Default::default()
                });
                if action != 0 && ready && ui.get_timbre_visible() && !ui.get_style_indexing() {
                    c.style_control(&ui, 10);
                }
            });
        });
    }
}
