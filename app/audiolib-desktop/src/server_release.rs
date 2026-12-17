// app/audiolib-desktop/src/server_release.rs
//! Desktop owner for a single, explicitly confirmed LAN server deployment.
use super::*;
use audiolib_core::server_release::{ReleasePlan, UpdateState, UpdateStatus};
use audiolib_remote::server_update::{Installed, Stage, UpgradeError};

#[derive(Default)]
pub(super) struct ReleaseSession {
    generation: AtomicU64,
    offer: Mutex<Option<ReleasePlan>>,
}

fn words(cn: bool, zh: &str, en: &str) -> String {
    if cn { zh } else { en }.to_owned()
}

fn describe(stage: &Stage, cn: bool) -> (i32, String, f32) {
    let text = |zh: &str, en: &str| words(cn, zh, en);
    let mut ratio = 0.;
    let (phase, label) = match stage {
        Stage::Preflight => (
            1,
            text(
                "正在确认服务器、音效库和后台任务…",
                "Verifying server, library and running jobs…",
            ),
        ),
        Stage::Downloading => (
            1,
            text(
                "服务器正在下载并校验程序和迁移工具…",
                "Server is downloading and verifying the server and migrator…",
            ),
        ),
        Stage::Restarting => (
            2,
            text(
                "正在等待请求结束、替换程序并重启…",
                "Draining requests, installing and restarting…",
            ),
        ),
        Stage::Reconnecting => (
            2,
            text(
                "正在重新连接服务器，不会重复发送安装请求。",
                "Reconnecting without resending the install request.",
            ),
        ),
        Stage::Starting => (
            3,
            text(
                "新版本已启动，正在打开并升级音效库…",
                "New version is starting and upgrading the library…",
            ),
        ),
        Stage::Verifying => (
            3,
            text("正在验证数据库迁移…", "Verifying the database migration…"),
        ),
        Stage::Migrating { done, total } => {
            let mut label = text("正在迁移服务器数据库…", "Migrating the server database…");
            if *total > 0 {
                ratio = *done as f32 / *total as f32;
                label.push_str(&format!("  {done} / {total}"));
            }
            (3, label)
        }
    };
    (phase, label, ratio)
}

fn failure(err: UpgradeError, cn: bool) -> String {
    let text = |zh: &str, en: &str| words(cn, zh, en);
    match err {
        UpgradeError::Remote(audiolib_remote::RemoteError::Forbidden(_)) => text(
            "请直连局域网服务器，并确认当前客户端有管理权限。",
            "Connect directly over the LAN with management permission.",
        ),
        UpgradeError::Remote(audiolib_remote::RemoteError::NotFound(_)) => text(
            "此服务器没有提供所需的更新接口，请先手动升级。",
            "The required update API is missing. Upgrade the server manually first.",
        ),
        UpgradeError::Remote(e) => e.localized(cn),
        UpgradeError::ChangedOffer => text(
            "可用版本已变化，请重新检查并确认。",
            "The offer changed. Check again and confirm the new version.",
        ),
        UpgradeError::InUse => text(
            "服务器正在扫描或建立音色索引，请等任务结束。",
            "Wait for the server scan or timbre index job to finish.",
        ),
        UpgradeError::InstallFailed => text(
            "服务器未完成安装。请检查服务器日志、下载和校验结果。",
            "Installation did not complete. Check the server logs, download and checksums.",
        ),
        UpgradeError::StartupFailed => text(
            "服务启动异常，请检查服务器日志和迁移状态。",
            "Server startup failed. Check its logs and migration status.",
        ),
        UpgradeError::UnexpectedVersion => text(
            "重连后版本或渠道不符，未确认升级成功。",
            "Version or channel mismatch after reconnect. Update unverified.",
        ),
        UpgradeError::UnverifiedLibrary => text(
            "音效库身份或格式不符，请检查服务器后再同步。",
            "Library identity or format mismatch. Inspect the server before syncing.",
        ),
        UpgradeError::TimedOut => text(
            "等待超时。服务可能还在升级，请先查看服务器和数据库迁移状态。",
            "Timed out. The server may still be upgrading. Check the server and migration status.",
        ),
        UpgradeError::MigrationStopped(stage) => format!(
            "{} · {}",
            audiolib_core::server_upgrade::migration_state_text(
                serde_json::to_value(stage)
                    .unwrap_or_default()
                    .as_str()
                    .unwrap_or("unknown"),
                cn
            ),
            text(
                "请在「服务器音效库迁移」中检查，未自动覆盖原有操作。",
                "Review Server library migration. No previous decision was overridden."
            )
        ),
        UpgradeError::Detached => text("已停止跟踪。", "Monitoring stopped."),
    }
}

fn show_status(ui: &AppWindow, status: UpdateStatus) -> Option<ReleasePlan> {
    let cn = ui.get_chinese();
    let plan = status.plan();
    let channel = match status.channel.as_deref() {
        Some("beta") => "Beta",
        Some("stable") => {
            if cn {
                "正式版"
            } else {
                "Stable"
            }
        }
        _ => "—",
    };
    let version = format!("{channel}  ·  {}", status.current_version);
    ui.set_server_release_version(
        plan.as_ref()
            .map_or(version.clone(), |p| format!("{version}   →   {}", p.tag))
            .into(),
    );
    let text = |zh: &str, en: &str| words(cn, zh, en);
    ui.set_server_release_error(
        status.state == UpdateState::Error
            || (status.state == UpdateState::Available && plan.is_none()),
    );
    let message = match status.state {
        UpdateState::Disabled => text(
            "服务器未启用自动更新。Docker 部署请更新容器镜像。",
            "Server updates are disabled. For Docker, replace the container image.",
        ),
        UpdateState::Error => text(
            "服务器无法检查或准备更新，请检查网络、安装目录和服务器日志。",
            "Server could not check or prepare the release. Check its network, installation and logs.",
        ),
        UpdateState::Checking => text(
            "服务器仍在检查，请稍后刷新。",
            "Server is still checking. Refresh later.",
        ),
        UpdateState::Current => text(
            "此渠道暂无可安装的新版本。",
            "No newer installable release on this channel.",
        ),
        UpdateState::Available if plan.is_some() => text(
            "服务器已有可安装的发布包。更新前请让其他用户保存修改并结束建库任务。",
            "A release is available. Have other users save changes and finish indexing first.",
        ),
        UpdateState::Available => text(
            "无法核实目标版本或发布渠道，已禁止安装。",
            "Cannot verify the release or channel. Installation blocked.",
        ),
        UpdateState::Ready | UpdateState::Downloading => text(
            "已有更新任务，待服务重启后再检查。",
            "An update is already in progress. Check again after restart.",
        ),
    };
    ui.set_server_release_message(message.into());
    ui.set_server_release_development(plan.as_ref().is_some_and(|p| p.development_snapshot));
    ui.set_server_release_offered(plan.is_some());
    plan
}

enum Reply {
    Status(UpdateStatus),
    Done(Installed),
}

impl Controller {
    pub(super) fn reset_server_release(&self, ui: &AppWindow) {
        self.server_release
            .generation
            .fetch_add(1, Ordering::AcqRel);
        self.server_release.offer.lock().unwrap().take();
        if ui.get_server_release_busy() && ui.get_server_release_phase() > 0 {
            self.search_v2_busy.store(false, Ordering::Release);
            ui.set_status(self.localized(
                "已停止跟踪，服务器上已接受的操作仍会继续。",
                "Monitoring stopped. Accepted server operations continue.",
            ));
        }
        ui.set_server_release_busy(false);
        ui.set_server_release_visible(false);
        ui.set_server_release_offered(false);
        ui.set_server_release_confirm(false);
        ui.set_server_release_ack(false);
    }

    pub(super) fn bind_server_release(self: &Arc<Self>, ui: &AppWindow) {
        let c = self.clone();
        ui.on_server_release_action(move |action| {
            let Some(ui) = c.ui.upgrade() else { return };
            if action == 3 {
                c.reset_server_release(&ui);
                return;
            }
            if !c.available()
                || !c.remote_read_only()
                || ui.get_server_release_busy()
                || !matches!(action, 0..=2)
                || (action != 0 && !ui.get_server_release_visible())
            {
                return;
            }
            if action == 0 {
                ui.set_server_release_visible(true);
                ui.set_server_release_host(
                    c.config
                        .lock()
                        .unwrap()
                        .data_source
                        .server_url
                        .clone()
                        .into(),
                );
                ui.set_server_release_version("".into());
            }
            let plan = if action == 2 {
                if !ui.get_server_release_confirm() || !ui.get_server_release_offered() {
                    return;
                }
                let Some(plan) = c.server_release.offer.lock().unwrap().clone() else {
                    return;
                };
                if plan.development_snapshot && !ui.get_server_release_ack() {
                    return;
                }
                let dirty = {
                    let m = c.metadata.lock().unwrap();
                    !m.drafts.is_empty() || !m.jobs.is_empty() || m.in_flight.is_some()
                };
                if dirty
                    || ui.get_metadata_dirty()
                    || c.remote_busy.load(Ordering::Acquire)
                    || ui.get_ds_syncing()
                    || ui.get_sm_scan_active()
                    || ui.get_timbre_indexing()
                    || ui.get_style_indexing()
                    || ui.get_index_command_pending()
                {
                    ui.set_server_release_message(c.localized(
                        "请先保存修改，等同步、扫描和建库结束再更新。",
                        "Save edits and wait for sync, scans and indexing to finish.",
                    ));
                    ui.set_server_release_error(true);
                    return;
                }
                Some(plan)
            } else {
                None
            };
            ui.set_server_release_offered(false);
            ui.set_server_release_confirm(false);
            ui.set_server_release_ack(false);
            c.server_release.offer.lock().unwrap().take();
            let provider = match c.remote_provider() {
                Ok(p) => p,
                Err(e) => {
                    ui.set_server_release_error(true);
                    ui.set_server_release_message(e.into());
                    return;
                }
            };
            let ticket = c.server_release.generation.fetch_add(1, Ordering::AcqRel) + 1;
            let source = c.source_generation.load(Ordering::Acquire);
            let installing = plan.is_some();
            ui.set_server_release_busy(true);
            ui.set_server_release_error(false);
            ui.set_server_release_fraction(0.);
            ui.set_server_release_phase(i32::from(installing));
            ui.set_server_release_message(c.localized("正在检查服务器…", "Checking server…"));
            if installing {
                c.search_v2_busy.store(true, Ordering::Release);
            }
            let app = c.clone();
            std::thread::spawn(move || {
                let active = || {
                    app.server_release.generation.load(Ordering::Acquire) == ticket
                        && app.source_generation.load(Ordering::Acquire) == source
                        && !app.shutdown.load(Ordering::Acquire)
                        && !app.closing.load(Ordering::Acquire)
                };
                let client = provider.writer().client();
                let result = (|| -> Result<Reply, UpgradeError> {
                    if let Some(plan) = plan {
                        let mut last = None;
                        let receipt = client.upgrade_server(&plan, active, |step| {
                            if last.as_ref() == Some(&step) {
                                return;
                            }
                            last = Some(step.clone());
                            let current = app.clone();
                            post(app.ui.clone(), move |ui| {
                                if current.server_release.generation.load(Ordering::Acquire)
                                    != ticket
                                    || !ui.get_server_release_busy()
                                {
                                    return;
                                }
                                let (phase, message, fraction) = describe(&step, ui.get_chinese());
                                ui.set_server_release_phase(phase);
                                ui.set_server_release_message(message.into());
                                ui.set_server_release_fraction(fraction);
                            });
                        })?;
                        return Ok(Reply::Done(receipt));
                    }
                    let mut status = client.server_update(action == 1)?;
                    for _ in 0..60 {
                        if status.state != UpdateState::Checking || !active() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(1));
                        status = client.server_update(false)?;
                    }
                    Ok(Reply::Status(status))
                })();
                let c = app.clone();
                post(app.ui.clone(), move |ui| {
                    if c.server_release.generation.load(Ordering::Acquire) != ticket {
                        return;
                    }
                    if installing {
                        c.search_v2_busy.store(false, Ordering::Release);
                    }
                    ui.set_server_release_busy(false);
                    if c.source_generation.load(Ordering::Acquire) != source
                        || c.closing.load(Ordering::Acquire)
                    {
                        c.reset_server_release(&ui);
                        return;
                    }
                    match result {
                        Ok(Reply::Status(status)) => {
                            *c.server_release.offer.lock().unwrap() = show_status(&ui, status);
                        }
                        Ok(Reply::Done(receipt)) => {
                            ui.set_server_release_phase(4);
                            ui.set_server_release_version(
                                format!(
                                    "{}  ·  Schema {}  ·  r{}",
                                    receipt.version, receipt.schema, receipt.revision
                                )
                                .into(),
                            );
                            ui.set_server_release_message(c.localized(
                                "服务器已重启，音效库身份和迁移结果已验证。",
                                "Server restarted. Library identity and migration verified.",
                            ));
                            ui.set_status(ui.get_server_release_message());
                            c.refresh_server_manage();
                            c.wake_revision_poller();
                            c.start_sync(false, false);
                        }
                        Err(err) => {
                            ui.set_server_release_error(true);
                            ui.set_server_release_message(failure(err, ui.get_chinese()).into());
                        }
                    }
                });
            });
        });
    }
}
