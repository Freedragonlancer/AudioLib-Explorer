// app/audiolib-desktop/src/timbre/workspace.rs
//! Only the inspector and viewport move between views. Playback and edits stay file-bound.
use super::*;

#[derive(Clone)]
pub(in crate::controller) struct View {
    pub file: Option<AudioFile>,
    pub page: i32,
    pub filters: bool,
    pub x: f32,
    pub y: f32,
    pub folder_y: f32,
    pub filter_y: f32,
    pub inspector_y: f32,
    scope: Option<Scope>,
}

impl View {
    fn capture(c: &Controller, ui: &AppWindow) -> Self {
        Self {
            file: c.selected.lock().unwrap().clone(),
            page: ui.get_library_sidebar_page(),
            filters: ui.get_filters_visible(),
            x: ui.get_task_result_scroll_x(),
            y: ui.get_task_result_scroll_y(),
            folder_y: ui.get_task_folder_scroll_y(),
            filter_y: ui.get_task_filter_scroll_y(),
            inspector_y: ui.get_task_inspector_scroll_y(),
            scope: selected_scope(ui, None),
        }
    }
}

impl Controller {
    pub(in crate::controller) fn background_text_view(&self) -> Option<View> {
        self.timbre.state.lock().unwrap().text_view.clone()
    }

    pub(in crate::controller) fn text_selection_id(&self, ui: &AppWindow) -> Option<i64> {
        match self.timbre.state.lock().unwrap().text_view.as_ref() {
            Some(view) => view.file.as_ref().map(|f| f.id),
            None => ui.get_selected_id().parse().ok(),
        }
    }

    // A late selection read cannot replace the other tab's inspector. Do not stop
    // an already playing stream or enqueue another audio load on a tab switch.
    fn retire_view_selection(&self, expected: Option<u64>) -> Option<u64> {
        let mut pending = self.latest_selection.lock().unwrap();
        let mut generation = self.selection_generation.load(Ordering::Acquire);
        if expected.is_some_and(|v| v != generation) {
            return None;
        }
        if pending.is_some() {
            generation = self.selection_generation.fetch_add(1, Ordering::AcqRel) + 1;
            *pending = None;
            *self.selection_job.lock().unwrap() = None;
            *self.selection_audio_job.lock().unwrap() = None;
            self.clear_remote_audition_status();
            self.metadata_wake.notify_all();
        }
        Some(generation)
    }

    fn show_view_file(self: &Arc<Self>, ui: &AppWindow, file: Option<AudioFile>) {
        if let Some(file) = file {
            let (displayed, dirty) = self.metadata.lock().unwrap().for_display(&file, 0);
            *self.selected.lock().unwrap() = Some(displayed.clone());
            present_file(ui, &displayed);
            ui.set_metadata_dirty(dirty);
            self.queue_artwork(&displayed);
            self.restore_task_audio_selection(&displayed);
        } else {
            *self.selected.lock().unwrap() = None;
            ui.set_selected_id("".into());
            ui.set_has_selection(false);
            ui.set_selected_missing(false);
            ui.set_selected_name("".into());
            ui.set_selected_path("".into());
            ui.set_metadata_dirty(false);
            crate::detail_presentation::clear(ui);
        }
    }

    pub(super) fn enter_match_tab(self: &Arc<Self>, ui: &AppWindow) -> bool {
        if let Err(e) = self.enqueue_current_metadata(ui) {
            ui.set_status(e.into());
            return false;
        }
        if ui.get_ai_visible() {
            ui.invoke_ai_action(1, 0);
        }
        self.cancel_ai_task_batch(ui);
        self.retire_view_selection(None);
        let text = View::capture(self, ui);
        let previous = {
            let mut state = self.timbre.state.lock().unwrap();
            state.text_view = Some(text);
            state.sound_view.take()
        };
        ui.set_timbre_visible(true);
        ui.set_library_sidebar_page(previous.as_ref().map_or(0, |v| v.page));
        ui.set_filters_visible(previous.as_ref().is_some_and(|v| v.filters));
        if let Some(view) = previous {
            // An ordinary task switch must never silently retarget a scoped search or build.
            if ui.get_sidebar_index_target().is_empty()
                && (ui.get_timbre_scoped() || ui.get_timbre_album_scope())
                && view.scope != selected_scope(ui, None)
            {
                ui.set_match_scope_changed(true);
            }
            if ui.get_timbre_selected() >= 0 {
                self.show_view_file(ui, view.file);
            }
        }
        true
    }

    pub(in crate::controller) fn leave_match_tab(self: &Arc<Self>, ui: &AppWindow) -> bool {
        self.leave_match_tab_guarded(ui, None).is_some()
    }

    pub(in crate::controller) fn leave_match_tab_guarded(
        self: &Arc<Self>,
        ui: &AppWindow,
        expected: Option<u64>,
    ) -> Option<u64> {
        if !ui.get_timbre_visible() {
            return Some(
                expected.unwrap_or_else(|| self.selection_generation.load(Ordering::Acquire)),
            );
        }
        if ui.get_reference_dialog() {
            return None;
        }
        if let Err(e) = self.enqueue_current_metadata(ui) {
            ui.set_status(e.into());
            return None;
        }
        let generation = self.retire_view_selection(expected)?;
        self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
        let sound = View::capture(self, ui);
        let text = {
            let mut state = self.timbre.state.lock().unwrap();
            state.pending = None;
            state.sound_view = Some(sound);
            state.text_view.take()
        };
        if ui.get_index_picker() != 0 {
            ui.invoke_index_scope_action(0, "".into());
        }
        ui.set_timbre_visible(false);
        if let Some(view) = text {
            ui.set_library_sidebar_page(view.page);
            ui.set_filters_visible(view.filters);
            let row = view
                .file
                .as_ref()
                .and_then(|file| self.result_row_index(file.id));
            self.show_view_file(ui, view.file);
            ui.set_preserve_result_scroll(true);
            ui.set_selected_row(row.map_or(-1, |i| i as i32));
            // Do not put an unchanged task into the asynchronous restore gate.
            // It would discard a sidebar action immediately after closing this tab.
            if view.y != ui.get_task_result_scroll_y()
                || view.x != ui.get_task_result_scroll_x()
                || view.folder_y != ui.get_task_folder_scroll_y()
                || view.filter_y != ui.get_task_filter_scroll_y()
                || view.inspector_y != ui.get_task_inspector_scroll_y()
            {
                ui.invoke_restore_search_task_viewport(
                    view.y,
                    view.x,
                    view.folder_y,
                    view.filter_y,
                    view.inspector_y,
                );
            }
        }
        Some(generation)
    }

    pub(in crate::controller) fn match_context(&self, ui: &AppWindow) -> serde_json::Value {
        let channel = if ui.get_timbre_hybrid() {
            Channel::Auto
        } else if ui.get_timbre_style() {
            Channel::Style128
        } else {
            Channel::Dsp384
        };
        let state = self.timbre.state.lock().unwrap();
        serde_json::json!({
            "channel":channel,"busy":ui.get_timbre_busy(),"query":state.query,
            "result_scope":state.browser.filter,"filters":state.filters,
            "visible_count":state.results.len(),"total_files":state.browser.total()
        })
    }

    pub(super) fn apply_match_filters(self: &Arc<Self>, ui: &AppWindow, reset: bool) {
        if !self.available()
            || !ui.get_timbre_visible()
            || ui.get_timbre_busy()
            || ui.get_background_blocked()
        {
            return;
        }
        if reset {
            ui.set_match_filter_draft(Default::default());
        }
        let Some((filters, count)) = parse_filters(&ui.get_match_filter_draft()) else {
            ui.set_match_filter_error(
                self.localized("请检查时长、标签和颜色", "Check duration, tags and color"),
            );
            return;
        };
        ui.set_match_filter_error("".into());
        ui.set_match_filter_count(count);
        self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
        let mut state = self.timbre.state.lock().unwrap();
        state.filters = filters;
        state.publish_matches(ui);
        drop(state);
        if ui.get_timbre_map() {
            self.show_stars(ui);
        }
    }
}

fn parse_filters(d: &crate::MatchFilterInput) -> Option<(SearchFilters, i32)> {
    let duration = |s: &str| {
        if s.trim().is_empty() {
            Some(None)
        } else {
            s.trim().parse::<f64>().ok().map(Some)
        }
    };
    let mut filters = SearchFilters {
        sample_rate: [
            None,
            Some(44100),
            Some(48000),
            Some(88200),
            Some(96000),
            Some(192000),
        ]
        .get(d.sample as usize)
        .copied()?,
        bit_depth: [None, Some(16), Some(24), Some(32)]
            .get(d.bits as usize)
            .copied()?,
        channels: [None, Some(1), Some(2), Some(4), Some(6), Some(8)]
            .get(d.channels as usize)
            .copied()?,
        duration_min: duration(&d.minimum)?,
        duration_max: duration(&d.maximum)?,
        favorites_only: d.favorites,
        tagged_only: d.tagged,
        color: (!d.color.trim().is_empty()).then(|| d.color.trim().to_owned()),
        ..Default::default()
    };
    let terms = audiolib_core::tag_filter::parse_tag_terms(&d.tags);
    if terms.is_empty() && !d.tags.trim().is_empty() {
        return None;
    }
    audiolib_core::tag_filter::apply_tag_terms(&mut filters, &terms);
    let request = SearchRequest {
        filters,
        ..Default::default()
    };
    request.validate().ok()?;
    let f = &request.filters;
    let count = [
        f.sample_rate.is_some(),
        f.bit_depth.is_some(),
        f.channels.is_some(),
        f.duration_min.is_some() || f.duration_max.is_some(),
        f.favorites_only,
        f.tagged_only,
        f.color.is_some(),
        !terms.is_empty(),
    ]
    .into_iter()
    .filter(|b| *b)
    .count();
    Some((request.filters, count as i32))
}

pub(super) fn matches_file(f: &SearchFilters, file: &AudioFile) -> bool {
    if f.sample_rate.is_some_and(|v| v != file.sample_rate)
        || f.bit_depth.is_some_and(|v| v != file.bit_depth)
        || f.channels.is_some_and(|v| v != file.channels)
        || f.duration_min.is_some_and(|v| file.duration < v)
        || f.duration_max.is_some_and(|v| file.duration > v)
        || (f.favorites_only && !file.favorite)
        || f.color.as_ref().is_some_and(|v| {
            !file
                .color
                .as_ref()
                .is_some_and(|s| s.eq_ignore_ascii_case(v))
        })
    {
        return false;
    }
    if !f.tagged_only
        && f.tag_contains.is_none()
        && f.include_tags.is_empty()
        && f.exclude_tags.is_empty()
    {
        return true;
    }
    let tags = format!(
        "{} {}",
        file.tags,
        audiolib_core::source_tags(&file.attributes).join(" ")
    )
    .to_lowercase();
    (!f.tagged_only || !tags.trim().is_empty())
        && f.tag_contains
            .iter()
            .chain(&f.include_tags)
            .all(|v| tags.contains(&v.to_lowercase()))
        && !f
            .exclude_tags
            .iter()
            .any(|v| tags.contains(&v.to_lowercase()))
}
