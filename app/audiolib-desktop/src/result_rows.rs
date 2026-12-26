// app/audiolib-desktop/src/result_rows.rs
//! Present search records and update the displayed Slint rows by library identity.
use super::*;
use std::cell::{Cell, RefCell};

/// Own a cheap record snapshot for every hit. Formatting Metadata, allocating
/// Slint strings and rasterizing thumbnails wait until a delegate needs the row.
struct ResultEntry {
    file: AudioFile,
    checked: bool,
    played: bool,
    wave: Option<ListWaveformCell>,
    rendered: Option<Box<AudioRow>>,
    edited: bool,
}

impl ResultEntry {
    fn render(&mut self, scale: f32) -> &AudioRow {
        self.rendered.get_or_insert_with(|| {
            let mut row = audio_row(&self.file);
            row.checked = self.checked;
            row.played = self.played;
            if let Some(cell) = &self.wave {
                apply_list_waveform(&mut row, cell, scale);
            }
            Box::new(row)
        })
    }

    /// Only delegates which have read a row can need a change notification.
    /// Reconcile those rows with the authoritative snapshot, including flags
    /// which may have changed independently since the previous publication.
    fn refresh(&mut self, mut next: Self, scale: f32) -> bool {
        let Some(current) = self.rendered.take() else {
            *self = next;
            return false;
        };
        if !self.edited
            && self.checked == next.checked
            && self.played == next.played
            && self.wave == next.wave
            && same_row_fields(&self.file, &next.file)
        {
            next.rendered = Some(current);
            *self = next;
            return false;
        }
        let mut row = audio_row(&next.file);
        row.checked = next.checked;
        row.played = next.played;
        if self.wave == next.wave && next.wave.is_some() && row.file_path == current.file_path {
            row.wave = current.wave.clone();
            row.wave_state = current.wave_state;
        } else if let Some(cell) = &next.wave {
            apply_list_waveform(&mut row, cell, scale);
        }
        retain_tag_preview(&current, &mut row);
        let changed = row != *current;
        next.rendered = Some(if changed { Box::new(row) } else { current });
        *self = next;
        changed
    }
}

/// Slint-side cache bounded by the currently published result window.
pub(super) struct ResultModel {
    entries: RefCell<Vec<ResultEntry>>,
    notify: slint::ModelNotify,
    scale: Cell<f32>,
}

impl Model for ResultModel {
    type Data = AudioRow;

    fn row_count(&self) -> usize {
        self.entries.borrow().len()
    }

    fn row_data(&self, index: usize) -> Option<AudioRow> {
        Some(
            self.entries
                .borrow_mut()
                .get_mut(index)?
                .render(self.scale.get())
                .clone(),
        )
    }

    fn set_row_data(&self, index: usize, row: AudioRow) {
        let mut entries = self.entries.borrow_mut();
        let Some(entry) = entries.get_mut(index) else {
            return;
        };
        if row.id.parse() != Ok(entry.file.id) {
            return;
        }
        if entry
            .rendered
            .as_ref()
            .is_some_and(|current| current.file_path != row.file_path)
        {
            entry.wave = None;
        }
        entry.edited = true;
        entry.rendered = Some(Box::new(row));
        drop(entries);
        self.notify.row_changed(index);
    }

    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl ResultModel {
    /// A drag to another monitor must not replace the model or reset its viewport.
    /// Unvisited rows pick up the new scale when first requested.
    pub(super) fn update_scale(&self, scale: f32) {
        if self.scale.replace(scale) == scale {
            return;
        }
        let mut changed = Vec::new();
        for (index, entry) in self.entries.borrow_mut().iter_mut().enumerate() {
            if let (Some(row), Some(cell)) = (&mut entry.rendered, &entry.wave)
                && row.wave.size().width != 0
            {
                apply_list_waveform(row, cell, scale);
                changed.push(index);
            }
        }
        for index in changed {
            self.notify.row_changed(index);
        }
    }

    #[cfg(test)]
    pub(super) fn rendered_count(&self) -> usize {
        self.entries
            .borrow()
            .iter()
            .filter(|entry| entry.rendered.is_some())
            .count()
    }

    fn update(&self, start: usize, rows: Vec<ResultEntry>) {
        let mut entries = self.entries.borrow_mut();
        let prefix = entries.len();
        let mut rows = rows.into_iter();
        let mut changed = Vec::new();
        for (index, row) in rows.by_ref().take(prefix - start).enumerate() {
            if entries[start + index].refresh(row, self.scale.get()) {
                changed.push(start + index);
            }
        }
        let added = rows.len();
        entries.extend(rows);
        drop(entries);
        for index in changed {
            self.notify.row_changed(index);
        }
        if added != 0 {
            self.notify.row_added(prefix, added);
        }
    }

    pub(super) fn mark_played(&self, index: usize, id: i64, path: &str) {
        let mut entries = self.entries.borrow_mut();
        let Some(entry) = entries.get_mut(index) else {
            return;
        };
        if entry.file.id != id
            || entry
                .rendered
                .as_ref()
                .map_or(entry.file.file_path.as_str(), |row| row.file_path.as_str())
                != path
        {
            return;
        }
        entry.played = true;
        if let Some(row) = &mut entry.rendered
            && !row.played
        {
            row.played = true;
            drop(entries);
            self.notify.row_changed(index);
        }
    }

    /// Retain the delegates and waveform masks. An unvisited row only needs
    /// its flag cleared, without formatting Metadata or decoding a thumbnail.
    pub(super) fn clear_played(&self) {
        let mut changed = Vec::new();
        for (index, entry) in self.entries.borrow_mut().iter_mut().enumerate() {
            entry.played = false;
            if let Some(row) = &mut entry.rendered
                && row.played
            {
                row.played = false;
                changed.push(index);
            }
        }
        for index in changed {
            self.notify.row_changed(index);
        }
    }

    fn set_favorite(&self, index: usize, id: i64, favorite: bool) {
        let mut entries = self.entries.borrow_mut();
        let Some(entry) = entries.get_mut(index).filter(|entry| entry.file.id == id) else {
            return;
        };
        entry.file.favorite = favorite;
        if let Some(row) = &mut entry.rendered
            && row.favorite != favorite
        {
            row.favorite = favorite;
            drop(entries);
            self.notify.row_changed(index);
        }
    }

    fn set_checked(&self, index: usize, id: i64, checked: bool) {
        let mut entries = self.entries.borrow_mut();
        let Some(entry) = entries.get_mut(index).filter(|entry| entry.file.id == id) else {
            return;
        };
        entry.checked = checked;
        if let Some(row) = &mut entry.rendered
            && row.checked != checked
        {
            row.checked = checked;
            drop(entries);
            self.notify.row_changed(index);
        }
    }

    /// Prefetched cells stay encoded until their row becomes visible.
    pub(super) fn set_waveform(&self, index: usize, id: i64, cell: ListWaveformCell) {
        let mut entries = self.entries.borrow_mut();
        let Some(entry) = entries.get_mut(index).filter(|entry| entry.file.id == id) else {
            return;
        };
        if entry.wave.as_ref() == Some(&cell) {
            return;
        }
        let cell = entry.wave.insert(cell);
        if let Some(row) = &mut entry.rendered {
            apply_list_waveform(row, cell, self.scale.get());
            drop(entries);
            self.notify.row_changed(index);
        }
    }
}

impl Controller {
    /// Install result order and its lookup for incremental row updates.
    pub(super) fn replace_result_records(&self, records: Vec<AudioFile>) {
        *self.result_row_indices.lock().unwrap() = records
            .iter()
            .enumerate()
            .map(|(index, file)| (file.id, index))
            .collect();
        *self.records.lock().unwrap() = records;
    }

    pub(super) fn result_row_index(&self, id: i64) -> Option<usize> {
        self.result_row_indices.lock().unwrap().get(&id).copied()
    }

    fn result_entries(&self, ui: &AppWindow, records: &[AudioFile]) -> Vec<ResultEntry> {
        let checked = self.multi_selection.lock().unwrap();
        let mut rows: Vec<_> = records
            .iter()
            .map(|file| ResultEntry {
                file: file.clone(),
                checked: checked.contains(&file.id),
                played: false,
                wave: None,
                rendered: None,
                edited: false,
            })
            .collect();
        drop(checked);
        let mut has_plays = false;
        if let Some(scope) = self.cached_history_scope()
            && let Some(round) = self.played_this_session.lock().unwrap().get(&scope)
            && !round.files.is_empty()
        {
            has_plays = true;
            for row in &mut rows {
                let file = &row.file;
                row.played = round.files.contains(&(file.id, file.file_path.clone()));
            }
        }
        ui.set_has_session_plays(has_plays);
        self.list_waveforms
            .cached_page(rows.iter_mut().map(|row| (row.file.id, &mut row.wave)));
        rows
    }

    #[cfg(test)]
    pub(super) fn present_result_rows(
        &self,
        ui: &AppWindow,
        records: &[AudioFile],
    ) -> Vec<AudioRow> {
        self.result_entries(ui, records)
            .iter_mut()
            .map(|entry| entry.render(ui.window().scale_factor()).clone())
            .collect()
    }

    /// Forward joins keep the existing prefix, including newer checkbox and thumbnail state.
    pub(super) fn publish_result_records(
        &self,
        ui: &AppWindow,
        records: Vec<AudioFile>,
        append: bool,
    ) {
        let existing = ui.get_rows();
        let retained = retained_model(&existing, &records);
        let start = if append
            && retained.is_some()
            && existing.row_count() == self.records.lock().unwrap().len()
        {
            existing.row_count()
        } else {
            0
        };
        let entries = self.result_entries(ui, &records[start..]);
        self.replace_result_records(records);
        publish_entries(ui, retained, start, entries);
        let selected = self
            .text_selection_id(ui)
            .and_then(|id| self.result_row_index(id));
        ui.set_selected_row(selected.map_or(-1, |index| index as i32));
        ui.set_checked_count(self.multi_selection.lock().unwrap().len() as i32);
    }

    /// Submit only the visible checkboxes whose state changed, including when
    /// clearing a selection that spans several pages.
    pub(super) fn change_checked<T>(
        &self,
        ui: &AppWindow,
        change: impl FnOnce(&mut HashSet<i64>) -> T,
    ) -> T {
        let mut checked = self.multi_selection.lock().unwrap();
        let before = checked.clone();
        let result = change(&mut checked);
        let count = checked.len();
        let changed = before
            .symmetric_difference(&checked)
            .map(|&id| (id, checked.contains(&id)))
            .collect::<Vec<_>>();
        drop(checked);
        let rows = ui.get_rows();
        let model = rows.as_any().downcast_ref::<ResultModel>();
        for (id, checked) in changed {
            if let Some(index) = self.result_row_index(id) {
                if let Some(model) = model {
                    model.set_checked(index, id, checked);
                } else {
                    update_result_row(&rows, index, id, |row| row.checked = checked);
                }
            }
        }
        ui.set_checked_count(count as i32);
        result
    }

    pub(super) fn publish_favorite_row(self: &Arc<Self>, ui: &AppWindow, id: i64, favorite: bool) {
        self.publish_match_favorite(ui, id, favorite);
        self.set_result_favorite(ui, id, favorite);
    }

    /// Change just the star, keeping rendered masks and unvisited rows lazy.
    pub(super) fn set_result_favorite(&self, ui: &AppWindow, id: i64, favorite: bool) {
        let Some(index) = self.result_row_index(id) else {
            return;
        };
        {
            let mut records = self.records.lock().unwrap();
            let Some(file) = records.get_mut(index).filter(|file| file.id == id) else {
                return;
            };
            if file.favorite != favorite {
                file.favorite = favorite;
            }
        }
        let rows = ui.get_rows();
        if let Some(model) = rows.as_any().downcast_ref::<ResultModel>() {
            model.set_favorite(index, id, favorite);
        } else {
            update_result_row(&rows, index, id, |row| row.favorite = favorite);
        }
    }

    pub(super) fn publish_saved_row(&self, ui: &AppWindow, saved: &AudioFile) {
        let Some(index) = self.result_row_index(saved.id) else {
            return;
        };
        {
            let mut records = self.records.lock().unwrap();
            let Some(file) = records.get_mut(index).filter(|file| file.id == saved.id) else {
                return;
            };
            *file = saved.clone();
        }
        update_result_row(&ui.get_rows(), index, saved.id, |row| {
            let mut updated = audio_row(saved);
            updated.checked = row.checked;
            if updated.file_path == row.file_path {
                updated.played = row.played;
                updated.wave = row.wave.clone();
                updated.wave_state = row.wave_state;
            }
            retain_tag_preview(row, &mut updated);
            *row = updated;
        });
    }
}

/// A delayed update can arrive after a reorder. Verify the row still represents
/// the intended ID before notifying Slint.
pub(super) fn update_result_row(
    rows: &ModelRc<AudioRow>,
    index: usize,
    id: i64,
    update: impl FnOnce(&mut AudioRow),
) {
    if let Some(current) = rows.row_data(index)
        && current.id.parse::<i64>() == Ok(id)
    {
        let mut updated = current.clone();
        update(&mut updated);
        if updated != current {
            rows.set_row_data(index, updated);
        }
    }
}

/// Reorders and removals must replace delegates so a gesture cannot cross identities.
fn retained_model<'a>(
    existing: &'a ModelRc<AudioRow>,
    records: &[AudioFile],
) -> Option<&'a ResultModel> {
    let model = existing.as_any().downcast_ref::<ResultModel>()?;
    let old = model.entries.borrow();
    (old.len() <= records.len()
        && (!old.is_empty() || records.is_empty())
        && old
            .iter()
            .zip(records)
            .all(|(entry, file)| entry.file.id == file.id))
    .then_some(model)
}

fn publish_entries(
    ui: &AppWindow,
    retained: Option<&ResultModel>,
    start: usize,
    entries: Vec<ResultEntry>,
) {
    ui.set_menu_has_page_rows(start != 0 || !entries.is_empty());
    if let Some(model) = retained {
        model.update_scale(ui.window().scale_factor());
        model.update(start, entries);
    } else {
        ui.set_rows(ModelRc::new(ResultModel {
            entries: RefCell::new(entries),
            notify: slint::ModelNotify::default(),
            scale: Cell::new(ui.window().scale_factor()),
        }));
    }
}

#[cfg(test)]
pub(super) fn publish_audio_rows(ui: &AppWindow, rows: Vec<AudioRow>) {
    let records: Vec<_> = rows
        .iter()
        .map(|row| {
            AudioFile::from(audiolib_core::AudioFileData {
                id: row.id.parse().unwrap(),
                filename: row.name.to_string(),
                tags: row.tags.to_string(),
                missing: row.missing,
                ..Default::default()
            })
        })
        .collect();
    let existing = ui.get_rows();
    let retained = retained_model(&existing, &records);
    let entries = records
        .into_iter()
        .map(|file| ResultEntry {
            file,
            checked: false,
            played: false,
            wave: None,
            rendered: None,
            edited: false,
        })
        .collect();
    publish_entries(ui, retained, 0, entries);
}

fn retain_tag_preview(current: &AudioRow, next: &mut AudioRow) {
    if next.tag_preview != current.tag_preview
        && next.tag_preview.iter().eq(current.tag_preview.iter())
    {
        next.tag_preview = current.tag_preview.clone();
    }
}

fn list_duration(seconds: f64) -> String {
    if seconds < 60.0 {
        return format!("{seconds:.2}s");
    }
    let whole = seconds.round() as u64;
    format!("{}m{:02}s", whole / 60, whole % 60)
}

#[test]
fn list_duration_keeps_short_precision_and_carries_rounded_seconds() {
    for (seconds, expected) in [
        (0.08, "0.08s"),
        (59.99, "59.99s"),
        (60.0, "1m00s"),
        (65.1, "1m05s"),
        (119.8, "2m00s"),
        (205.0, "3m25s"),
        (3600.0, "60m00s"),
    ] {
        assert_eq!(list_duration(seconds), expected);
    }
}

/// Compare the inputs consumed by audio_row. A new query can return the same
/// ID with different annotations, source fields, path or availability.
fn same_row_fields(a: &AudioFile, b: &AudioFile) -> bool {
    std::ptr::eq(a.as_ref(), b.as_ref())
        || (a.id == b.id
            && a.file_path == b.file_path
            && a.filename == b.filename
            && a.duration.to_bits() == b.duration.to_bits()
            && a.sample_rate == b.sample_rate
            && a.bit_depth == b.bit_depth
            && a.channels == b.channels
            && a.tags == b.tags
            && a.color == b.color
            && a.album == b.album
            && a.favorite == b.favorite
            && a.missing == b.missing
            && a.attributes == b.attributes)
}

fn audio_row(file: &AudioFile) -> AudioRow {
    let (tag_labels, user_count) = crate::detail_presentation::labels(file);
    let mut tags = file.tags.trim().to_owned();
    for label in &tag_labels[user_count..] {
        if !tags.is_empty() {
            tags.push_str(", ");
        }
        tags.push_str(label);
    }
    let tag_extra = tag_labels.len().saturating_sub(3).min(i32::MAX as usize) as i32;
    let marker = file
        .color
        .as_deref()
        .and_then(parse_color)
        .unwrap_or(slint::Color::from_rgb_u8(51, 58, 69));
    AudioRow {
        id: file.id.to_string().into(),
        file_path: file.file_path.clone().into(),
        name: file.filename.clone().into(),
        folder: Path::new(&file.file_path)
            .parent()
            .map_or(String::new(), |path| path.to_string_lossy().into_owned())
            .into(),
        duration: list_duration(file.duration).into(),
        format: if file.bit_depth == 0 {
            format!("{:.1}k / —", file.sample_rate as f64 / 1000.0)
        } else {
            format!(
                "{:.1}k / {}b",
                file.sample_rate as f64 / 1000.0,
                file.bit_depth
            )
        }
        .into(),
        channels: file.channels.to_string().into(),
        tags: tags.into(),
        tag_preview: ModelRc::new(VecModel::from(
            tag_labels.into_iter().take(3).collect::<Vec<_>>(),
        )),
        tag_extra,
        album: file.album.clone().into(),
        favorite: file.favorite,
        missing: file.missing,
        checked: false,
        marker,
        ..Default::default()
    }
}
