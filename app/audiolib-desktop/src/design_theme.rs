// app/audiolib-desktop/src/design_theme.rs
//! Theme UI orchestration. Bind confirmation to the displayed source and query.
use super::*;
use audiolib_core::design_theme::*;

#[derive(Default)]
pub(super) struct Runtime {
    load: AtomicU64,
    hover: AtomicU64,
    pub(super) favorited_selection: AtomicU64,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    pending: Mutex<Option<Pending>>,
}

struct Pending {
    library: u64,
    search: u64,
    change: ThemeChange,
}

fn grouped_count(count: u64) -> String {
    let mut text = count.to_string();
    let mut end = text.len();
    while end > 3 {
        end -= 3;
        text.insert(end, ',');
    }
    text
}

pub(super) fn publish_title(ui: &AppWindow) {
    let id = ui.get_design_theme_id();
    let title = ui
        .get_design_themes()
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.name)
        .unwrap_or_else(|| {
            if ui.get_chinese() {
                "收藏标签"
            } else {
                "Favorite label"
            }
            .into()
        });
    ui.set_design_theme_title(title)
}

// Reconciliation already accounts for Windows extended paths and aliases.
// Comparing the provider's canonical path with the raw preference loses that identity.
fn source_id(cfg: &AppConfig) -> Option<String> {
    if cfg.data_source.mode == audiolib_core::config::DataSourceMode::Server {
        cfg.data_source
            .active_profile()
            .map(|profile| format!("server:{}", profile.id))
    } else {
        cfg.selected_local_library()
            .map(|library| format!("local:{}", library.id))
    }
}

fn command(exe: &Path, source: &str, id: &str, root: Option<&str>) -> String {
    #[cfg(windows)]
    fn quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }
    #[cfg(not(windows))]
    fn quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
    let command = format!(
        "{} agent theme show --source {} --id {}",
        quote(&exe.to_string_lossy()),
        quote(source),
        quote(id)
    );
    #[cfg(windows)]
    return match root {
        Some(root) => format!(
            "& {{ $saved = $env:AUDIOLIB_DATA_DIR; try {{ $env:AUDIOLIB_DATA_DIR = {}; & {command} }} finally {{ $env:AUDIOLIB_DATA_DIR = $saved }} }}",
            quote(root)
        ),
        None => format!("& {command}"),
    };
    #[cfg(not(windows))]
    match root {
        Some(root) => format!("AUDIOLIB_DATA_DIR={} {command}", quote(root)),
        None => command,
    }
}

impl Controller {
    pub(super) fn bind_design_themes(self: &Arc<Self>, ui: &AppWindow) {
        let c = self.clone();
        ui.on_favorite_labels_requested(move |id| {
            let Some(ui) = c.ui.upgrade() else { return };
            let Ok(audio) = id.parse::<i64>() else { return };
            // Hover reads must never replace the open picker's memberships or loading state.
            let generation = c.themes.hover.fetch_add(1, Ordering::AcqRel) + 1;
            ui.set_hovered_label_id("".into());
            let provider = c.provider();
            let c = c.clone();
            std::thread::spawn(move || {
                let labels = provider.favorite_labels(audio);
                post(c.ui.clone(), move |ui| {
                    if c.themes.hover.load(Ordering::Acquire) != generation
                        || !Arc::ptr_eq(&provider, &c.provider())
                    {
                        return;
                    }
                    let text = match labels {
                        Ok(labels) if !labels.is_empty() => labels
                            .into_iter()
                            .map(|(id, name)| c.label_name(&id, name))
                            .collect::<Vec<_>>()
                            .join(if ui.get_chinese() { "、" } else { ", " }),
                        _ => c.localized("暂时无法读取", "Unavailable").to_string(),
                    };
                    ui.set_hovered_label_text(text.into());
                    ui.set_hovered_label_id(id);
                });
            });
        });
        let c = self.clone();
        ui.on_theme_load(move |id| {
            if let Some(ui) = c.ui.upgrade() {
                c.refresh_design_themes(&ui, id.parse().ok())
            }
        });
        let c = self.clone();
        ui.on_theme_default_requested(move || {
            let Some(ui) = c.ui.upgrade() else { return };
            if ui.get_themes_supported() {
                c.create_scoped_task(Some((
                    DEFAULT_THEME.to_owned(),
                    DEFAULT_THEME_NAME.to_owned(),
                )));
            } else {
                c.create_scoped_task(Some((
                    String::new(),
                    c.localized("全部已收藏", "All favorites").to_string(),
                )));
            }
        });
        let c = self.clone();
        ui.on_theme_open(move |id, name| {
            let name = if id.is_empty() {
                c.localized("全部已收藏", "All favorites")
            } else {
                name
            };
            c.create_scoped_task(Some((id.to_string(), name.to_string())));
        });
        let c = self.clone();
        ui.on_theme_copy(move |id| {
            let Some(ui) = c.ui.upgrade() else { return };
            let cfg = c.config.lock().unwrap().clone();
            let Some(source) = source_id(&cfg) else {
                ui.set_status(c.localized(
                    "当前库未注册，无法复制命令",
                    "Current library is not registered",
                ));
                return;
            };
            let Some(exe) = std::env::current_exe()
                .ok()
                .map(|p| p.with_file_name(format!("AudioLibCli{}", std::env::consts::EXE_SUFFIX)))
                .filter(|p| p.is_file())
            else {
                ui.set_status(c.localized(
                    "未找到同目录的 AudioLibCli",
                    "AudioLibCli is missing next to this application",
                ));
                return;
            };
            let root = std::env::var_os("AUDIOLIB_DATA_DIR")
                .map(|_| cfg.data_root().to_string_lossy().to_string());
            ui.invoke_copy_text(command(&exe, &source, &id, root.as_deref()).into());
            ui.set_status(c.localized(
                "已复制读取收藏标签的 CLI 命令",
                "Copied CLI command for this label",
            ));
        });
        let c = self.clone();
        ui.on_theme_cancel(move || c.cancel_theme_preview());
        let c = self.clone();
        ui.on_theme_apply(move |stage, mode, audio, id, name, remove| {
            let Some(ui) = c.ui.upgrade() else { return };
            if !c.available()
                || (ui.get_timbre_visible()
                    && (matches!(mode.as_str(), "selection" | "results") || stage == 6))
            {
                return;
            }
            if stage == 6 {
                let pending = c.themes.pending.lock().unwrap().take();
                if let Some(pending) = pending {
                    c.commit_preview(&ui, pending);
                }
                return;
            }
            let target = ThemeTarget {
                id: if id.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    id.to_string()
                },
                create_name: (stage == 2).then(|| name.trim().to_owned()),
            };
            let change = match stage {
                3 => ThemeChange::Rename {
                    id: target.id,
                    name: name.trim().to_owned(),
                },
                4 => ThemeChange::Delete { id: target.id },
                _ if mode == "manage" => ThemeChange::Create {
                    id: target.id,
                    name: name.trim().to_owned(),
                },
                _ if mode == "results" => {
                    c.start_theme_preview(&ui, target, name.to_string());
                    return;
                }
                _ => {
                    let ids = if mode == "selection" {
                        c.multi_selection.lock().unwrap().iter().copied().collect()
                    } else if let Ok(id) = audio.parse() {
                        vec![id]
                    } else {
                        return;
                    };
                    if remove {
                        ThemeChange::Remove { id: target.id, ids }
                    } else {
                        ThemeChange::Add { target, ids }
                    }
                }
            };
            c.apply_design_theme(&ui, change);
        });
        self.refresh_design_themes(ui, None);
    }

    fn cancel_theme_preview(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_theme_counting(false);
        }
        if let Some(cancel) = self.themes.cancel.lock().unwrap().take() {
            cancel.store(true, Ordering::Release)
        }
        self.themes.pending.lock().unwrap().take();
    }

    fn label_name(&self, id: &str, name: String) -> String {
        if id != DEFAULT_THEME && name.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
            self.localized("Default（自定义）", "Default (custom)")
                .to_string()
        } else {
            name
        }
    }

    pub(super) fn refresh_design_themes(self: &Arc<Self>, ui: &AppWindow, audio: Option<i64>) {
        self.themes.hover.fetch_add(1, Ordering::AcqRel);
        ui.set_hovered_label_id("".into());
        let generation = self.themes.load.fetch_add(1, Ordering::AcqRel) + 1;
        let provider = self.provider();
        // The picker only needs label memberships. Counting every starred file
        // is a sidebar refresh and can be expensive on a large snapshot.
        let refresh_total = audio.is_none() && ui.get_theme_stage() != 1;
        ui.set_themes_loading(true);
        let c = self.clone();
        std::thread::spawn(move || {
            let rows = provider.design_themes(audio);
            let total = if refresh_total {
                provider
                    .search(&SearchRequest {
                        limit: 1,
                        filters: SearchFilters {
                            favorites_only: true,
                            visibility: FileVisibility::All,
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .ok()
                    .map(|page| page.total_count)
            } else {
                None
            };
            post(c.ui.clone(), move |ui| {
                if c.themes.load.load(Ordering::Acquire) != generation
                    || !Arc::ptr_eq(&provider, &c.provider())
                {
                    return;
                }
                ui.set_themes_loading(false);
                if let Some(total) = total {
                    ui.set_theme_total(total.to_string().into())
                }
                match rows {
                    Ok(rows) => {
                        ui.set_themes_supported(true);
                        ui.set_legacy_favorites(false);
                        ui.set_theme_load_error("".into());
                        let items = rows
                            .into_iter()
                            .map(|row| {
                                let system = row.id == DEFAULT_THEME;
                                crate::DesignThemeRow {
                                    name: c.label_name(&row.id, row.name).into(),
                                    id: row.id.into(),
                                    system,
                                    count: row.count.to_string().into(),
                                    member: row.contains,
                                }
                            })
                            .collect::<Vec<_>>();
                        ui.set_design_themes(ModelRc::new(VecModel::from(items)));
                        publish_title(&ui);
                        c.publish_search_tasks(&ui);
                    }
                    Err(err) => {
                        ui.set_design_themes(ModelRc::default());
                        ui.set_themes_supported(false);
                        let legacy = matches!(&err, audiolib_core::Error::Validation(text)
                            if text == "Design themes require an upgraded library or server");
                        ui.set_legacy_favorites(legacy);
                        let hint = if legacy {
                            c.localized(
                                "当前音效库仅支持星标。请升级服务器并同步音效库后重试。",
                                "This library only supports stars. Update the server and sync the library, then retry.",
                            )
                        } else {
                            c.localized(
                                "收藏标签读取失败，请重试。",
                                "Could not load favorite labels. Please retry.",
                            )
                        };
                        ui.set_theme_load_error(hint.clone());
                        if ui.get_library_sidebar_page() == 1 || audio.is_some() {
                            ui.set_status(hint)
                        }
                    }
                }
            })
        });
    }

    fn apply_design_theme(self: &Arc<Self>, ui: &AppWindow, change: ThemeChange) {
        ui.set_theme_stage(0);
        if let Err(err) = change.validate() {
            ui.set_status(err.to_string().into());
            return;
        }
        // Both forms of addition can only turn stars on. Removing a membership
        // may leave other labels, so keep its authoritative reload.
        if matches!(
            change,
            ThemeChange::Add { .. } | ThemeChange::AddSearch { .. }
        ) {
            if let Err(error) = self.require_metadata_writable() {
                ui.set_status(error.into());
                return;
            }
            self.metadata.lock().unwrap().enqueue_label_add(change);
            self.metadata_wake.notify_all();
            return;
        }
        self.run_library_operation(LibraryOperation::Theme(change));
    }

    /// An AddSearch receipt contains counts, not IDs. Read back just the stars
    /// that can change in this client, including a selection parked on another tab.
    /// Neither the page at confirmation nor a later search is the write target.
    fn loaded_label_members(&self, label: &str) -> audiolib_core::Result<HashSet<i64>> {
        let mut ids: HashSet<_> = self
            .records
            .lock()
            .unwrap()
            .iter()
            .filter(|file| !file.favorite)
            .map(|file| file.id)
            .collect();
        if let Some(file) = self.selected.lock().unwrap().as_ref() {
            ids.insert(file.id);
        }
        if let Some(job) = self.latest_selection.lock().unwrap().as_ref() {
            ids.insert(job.id);
        }
        {
            let state = self.metadata.lock().unwrap();
            ids.extend(state.drafts.keys().chain(state.saved.keys()).copied());
        }
        self.collect_unstarred_matches(&mut ids);
        let ids = ids.into_iter().collect::<Vec<_>>();
        Ok(self
            .provider()
            .theme_members_in(label, &ids)?
            .into_iter()
            .collect())
    }

    /// Run on the Metadata worker so close and source changes drain this write.
    /// Unlike an editor save, a failed label command must not clear or retry drafts.
    pub(super) fn save_label_add(self: &Arc<Self>, sequence: u64, change: Arc<ThemeChange>) {
        let library = self.library_generation.load(Ordering::Acquire);
        let source = self.source_generation.load(Ordering::Acquire);
        let result = survive_panic(
            || {
                self.metadata_provider()?
                    .change_theme(&change)
                    .map_err(|e| e.to_string())
            },
            || {
                internal_error(
                    self.chinese.load(Ordering::Acquire),
                    "加入收藏标签",
                    "Adding a favorite label",
                )
            },
        );
        let mut refresh_needed = false;
        let ids = match (&*change, &result) {
            (ThemeChange::AddSearch { .. }, Ok(report)) => {
                // The write is already committed. A read failure must never prompt
                // a duplicate submission or leave the FIFO stalled.
                survive_panic(
                    || {
                        self.loaded_label_members(&report.id)
                            .map_err(|e| e.to_string())
                    },
                    || "Favorite label read failed".to_string(),
                )
                .unwrap_or_else(|_| {
                    refresh_needed = true;
                    HashSet::new()
                })
            }
            _ => change.ids().iter().copied().collect(),
        };
        let mut state = self.metadata.lock().unwrap();
        if result.is_ok() {
            for id in &ids {
                if let Some((_, saved)) = state.saved.get_mut(id) {
                    saved.favorite = true;
                }
                if let Some(draft) = state.drafts.get_mut(id) {
                    if let Some(baseline) = &mut draft.baseline {
                        baseline.favorite = true;
                    }
                    if draft.patch.favorite.is_some() {
                        draft.patch.favorite = Some(true);
                    }
                }
            }
        }
        state.completed = sequence;
        state.in_flight = None;
        let c = self.clone();
        post(self.ui.clone(), move |ui| {
            if library != c.library_generation.load(Ordering::Acquire)
                || source != c.source_generation.load(Ordering::Acquire)
                || !c.available()
            {
                return;
            }
            // Another picker can already be open. Reload its own memberships.
            let picker = if ui.get_theme_stage() == 1 {
                ui.get_theme_audio().parse().ok()
            } else {
                None
            };
            c.refresh_design_themes(&ui, picker);
            match result {
                Err(error) => ui.set_status(error.into()),
                Ok(report) => {
                    c.publish_label_add(&ui, &ids, &report, &change, refresh_needed);
                }
            }
        });
        drop(state);
        self.metadata_wake.notify_all();
    }

    fn publish_label_add(
        self: &Arc<Self>,
        ui: &AppWindow,
        ids: &HashSet<i64>,
        report: &ThemeReport,
        change: &ThemeChange,
        refresh_needed: bool,
    ) {
        if let Some(job) = self.latest_selection.lock().unwrap().as_ref()
            && ids.contains(&job.id)
        {
            self.themes
                .favorited_selection
                .store(job.generation, Ordering::Release);
        }
        if let Some(file) = self.selected.lock().unwrap().as_mut()
            && ids.contains(&file.id)
        {
            file.favorite = true;
        }
        if ui
            .get_selected_id()
            .parse::<i64>()
            .is_ok_and(|id| ids.contains(&id))
        {
            ui.set_edit_favorite(true);
        }
        self.update_match_files(
            ui,
            |file| !file.favorite && ids.contains(&file.id),
            |file| file.favorite = true,
        );
        for &id in ids {
            self.set_result_favorite(ui, id, true);
        }
        // An in-flight read may still contain pre-write flags. Membership filters
        // may gain records outside the displayed window. Ordinary pages stay put.
        let may_gain_rows = {
            let request = self.request.lock().unwrap();
            let favorites = request.filters.favorites_only;
            let target = request.filters.design_theme_id.as_ref() == Some(&report.id);
            if let ThemeChange::AddSearch {
                request: original, ..
            } = change
            {
                // A user can navigate into a different favorites view during the write.
                (favorites
                    && !original.filters.favorites_only
                    && original.filters.design_theme_id.is_none())
                    || (target && original.filters.design_theme_id.as_ref() != Some(&report.id))
            } else {
                (favorites || target) && ids.iter().any(|&id| self.result_row_index(id).is_none())
            }
        };
        if refresh_needed || ui.get_searching() || (may_gain_rows && report.changed != 0) {
            self.refresh_result_window(ui);
        }
        let message = if matches!(change, ThemeChange::AddSearch { .. }) {
            let added = grouped_count(report.changed);
            let skipped = grouped_count(report.skipped);
            if report.changed == 0 {
                self.localized("全部已在该收藏标签中", "All sounds already in this label")
            } else if report.skipped > 0 {
                self.localized(
                    &format!("已收藏 {added} 条，跳过重复 {skipped} 条"),
                    &format!("Added {added} · {skipped} already in label"),
                )
            } else {
                self.localized(
                    &format!("已全部加入收藏标签 · {added} 条"),
                    &format!("Added all {added} to label"),
                )
            }
        } else if report.changed == 0 {
            self.localized("已在该收藏标签中", "Already in this label")
        } else if ids.len() == 1 {
            self.localized("已加入收藏标签", "Added to favorite label")
        } else {
            self.localized(
                &format!("已加入收藏标签 · {} 条", report.changed),
                &format!("Added {} sounds to label", report.changed),
            )
        };
        ui.invoke_show_label_notice(message);
    }

    fn start_theme_preview(self: &Arc<Self>, ui: &AppWindow, target: ThemeTarget, name: String) {
        self.cancel_theme_preview();
        let provider = self.provider();
        let mut request = self.request.lock().unwrap().clone();
        if ui.get_searching()
            || !self
                .result_pages
                .lock()
                .unwrap()
                .matches_current_request(&request)
        {
            ui.set_theme_stage(0);
            ui.set_status(self.localized("请等待搜索完成", "Wait for search to finish"));
            return;
        }
        request.page = None;
        request.offset = 0;
        request.cursor = None;
        request.limit = PAGE_SIZE;
        let library = self.library_generation.load(Ordering::Acquire);
        let search = self.search_generation.load(Ordering::Acquire);
        let cancel = Arc::new(AtomicBool::new(false));
        *self.themes.cancel.lock().unwrap() = Some(cancel.clone());
        ui.set_theme_stage(0);
        ui.set_theme_counting(true);
        let c = self.clone();
        std::thread::spawn(move || {
            let result = provider.preview_theme(&target, &request, cancel.clone());
            post(c.ui.clone(), move |ui| {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                ui.set_theme_counting(false);
                if !c.available()
                    || ui.get_theme_stage() != 0
                    || ui.get_background_blocked()
                    || ui.get_timbre_visible()
                    || library != c.library_generation.load(Ordering::Acquire)
                    || search != c.search_generation.load(Ordering::Acquire)
                {
                    return;
                }
                let preview = match result {
                    Ok(preview) => preview,
                    Err(error) => {
                        ui.set_theme_stage(0);
                        ui.set_status(error.to_string().into());
                        return;
                    }
                };
                let total = preview.total;
                let old = preview.existing;
                let added = total - old;
                let pending = Pending {
                    library,
                    search,
                    change: ThemeChange::AddSearch {
                        target,
                        request: Box::new(request),
                        expected: preview,
                    },
                };
                if total > 200 {
                    let (added, total, old) = (
                        grouped_count(added),
                        grouped_count(total),
                        grouped_count(old),
                    );
                    ui.set_theme_preview(c.localized(
                        &format!("将 {added} 条音效加入「{name}」"),
                        &format!("Add {added} new sounds to “{name}”"),
                    ));
                    ui.set_theme_preview_detail(c.localized(
                        &format!("匹配音效 {total} 条  ·  已在标签中 {old} 条"),
                        &format!("{total} matches  ·  {old} already in this label"),
                    ));
                    *c.themes.pending.lock().unwrap() = Some(pending);
                    ui.set_theme_stage(6);
                } else if total > 0 {
                    c.commit_preview(&ui, pending)
                } else {
                    ui.set_theme_stage(0);
                    ui.set_status(c.localized("没有匹配的音效", "No matching sounds"))
                }
            })
        });
    }

    fn commit_preview(self: &Arc<Self>, ui: &AppWindow, pending: Pending) {
        if pending.library != self.library_generation.load(Ordering::Acquire)
            || pending.search != self.search_generation.load(Ordering::Acquire)
        {
            ui.set_theme_stage(0);
            ui.set_status(self.localized(
                "搜索结果已变化，请重新确认",
                "Results changed. Confirm again.",
            ));
            return;
        }
        self.apply_design_theme(ui, pending.change)
    }

    pub(super) fn theme_feedback(&self, ui: &AppWindow, change: &ThemeChange, report: &str) {
        let Ok(report) = serde_json::from_str::<ThemeReport>(report) else {
            return;
        };
        ui.set_status(match change {
            ThemeChange::Add { .. } | ThemeChange::AddSearch { .. } => self.localized(
                &format!(
                    "已加入 {} 条，跳过重复 {} 条",
                    report.changed, report.skipped
                ),
                &format!(
                    "Added {} sounds, skipped {} duplicates",
                    report.changed, report.skipped
                ),
            ),
            ThemeChange::Remove { .. } => self.localized("已从收藏标签移出", "Removed from label"),
            ThemeChange::Delete { .. } => self.localized(
                "已删除收藏标签，原有收藏已保留",
                "Label deleted, favorites preserved",
            ),
            _ => self.localized("已保存收藏标签", "Favorite label saved"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_add_allows_selection_but_does_not_skip_editor_or_close_barriers() {
        let mut state = MetadataState::default();
        let add = MetadataWrite::AddLabel(Arc::new(ThemeChange::Add {
            target: ThemeTarget {
                id: DEFAULT_THEME.into(),
                create_name: None,
            },
            ids: vec![1, 2],
        }));
        state.enqueue(1, add.clone());
        let pending = state.next().unwrap();
        assert_eq!(state.selection_barrier(pending.sequence), state.completed);
        state.enqueue(3, MetadataWrite::QuickAction(5));
        let edit = state.sequence;
        state.enqueue(1, add);
        let close = state.enqueue_all().unwrap();
        assert_eq!(state.selection_barrier(close), edit);
        assert!(close > edit);
    }

    #[test]
    fn confirmation_groups_large_counts_without_changing_small_counts() {
        assert_eq!(grouped_count(0), "0");
        assert_eq!(grouped_count(200), "200");
        assert_eq!(grouped_count(7359), "7,359");
        assert_eq!(grouped_count(1_000_000), "1,000,000");
    }

    #[test]
    fn theme_command_uses_reconciled_source_and_quotes_program() {
        let tmp = tempfile::tempdir().unwrap();
        let mut cfg = AppConfig::load_in(tmp.path().to_owned()).unwrap();
        let id = cfg.selected_local_library().unwrap().id.clone();
        let name = cfg.paths.database.file_name().unwrap().to_owned();
        cfg.paths.database = tmp.path().join("unused").join("..").join(name);
        let source = source_id(&cfg).unwrap();
        assert_eq!(source, format!("local:{id}"));
        let text = command(Path::new("My studio's CLI"), &source, DEFAULT_THEME, None);
        assert!(text.contains(&format!(
            "agent theme show --source '{source}' --id '{DEFAULT_THEME}'"
        )));
        #[cfg(windows)]
        assert!(text.starts_with("& 'My studio''s CLI'"));
    }
}
