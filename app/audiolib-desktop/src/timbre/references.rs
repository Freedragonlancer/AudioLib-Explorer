// app/audiolib-desktop/src/timbre/references.rs
//! Transient references share the player's existing selection and transport generations.
use super::*;

enum Preview {
    Library(Reference),
    External(PathBuf),
}

use audiolib_remote::style::{FileReference, Role};

#[derive(Clone, PartialEq)]
pub(super) enum Input {
    Library(Reference),
    File(PathBuf),
    Descriptor(Feature),
}
#[derive(Clone, PartialEq)]
pub(super) struct Entry {
    input: Input,
    name: String,
    role: Role,
}
impl Entry {
    pub(super) fn new(input: Input, name: String) -> Self {
        Self {
            input,
            name,
            role: Role::Reference,
        }
    }
    pub(super) fn file(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self::new(Input::File(path), name)
    }
    pub(super) fn library(file: AudioFile, range: Range) -> Option<Self> {
        if file.missing || file.id <= 0 || file.sample_rate == 0 {
            return None;
        }
        let r = Reference {
            id: file.id,
            stamp: stamp(&Source::from(&file)),
            range,
        };
        let mut name = file.filename.clone();
        if range.end != 0 {
            name.push_str(&format!(
                " [{:.3}–{:.3}s]",
                range.start as f64 / file.sample_rate as f64,
                range.end as f64 / file.sample_rate as f64
            ));
        }
        Some(Self::new(Input::Library(r), name))
    }
}

#[derive(Clone, Default)]
pub(super) struct Seeds {
    pub(super) entries: Vec<Entry>,
    pub(super) explore: bool,
}
fn code(role: Role) -> i32 {
    match role {
        Role::Reference => 0,
        Role::Positive => 1,
        Role::Negative => -1,
    }
}
fn role(n: i32) -> Role {
    match n {
        1 => Role::Positive,
        -1 => Role::Negative,
        _ => Role::Reference,
    }
}
impl Seeds {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    fn count(&self, r: Role) -> usize {
        self.entries.iter().filter(|e| e.role == r).count()
    }
    fn rows(&self) -> ModelRc<crate::TimbreReference> {
        ModelRc::new(VecModel::from(
            self.entries
                .iter()
                .map(|e| crate::TimbreReference {
                    name: e.name.as_str().into(),
                    role: code(e.role),
                    kind: match &e.input {
                        Input::Library(r) => i32::from(r.range.end != 0),
                        Input::File(_) => 2,
                        Input::Descriptor(_) => 3,
                    },
                })
                .collect::<Vec<_>>(),
        ))
    }
    fn valid(&self) -> bool {
        self.count(Role::Positive) <= 8 && self.count(Role::Negative) <= 8
    }
    pub(super) fn active(&self) -> bool {
        self.entries.iter().any(|e| e.role != Role::Negative)
    }
    pub(super) fn add(&mut self, entry: Entry) -> bool {
        if self.len() >= MAX_REFERENCES || self.entries.iter().any(|e| e.input == entry.input) {
            return false;
        }
        self.entries.push(entry);
        self.explore = false;
        true
    }
    pub(super) fn prepare(&self, query: &mut Query, hints: &mut Hints) -> Vec<FileReference> {
        let mut files = vec![];
        for entry in &self.entries {
            match &entry.input {
                Input::Library(r) => match entry.role {
                    Role::Reference => query.refs.push(r.clone()),
                    Role::Positive => hints.positive.push(r.clone()),
                    Role::Negative => hints.negative.push(r.clone()),
                },
                Input::File(path) => files.push(FileReference {
                    path: path.clone(),
                    range: Range::default(),
                    role: entry.role,
                }),
                Input::Descriptor(f) if entry.role == Role::Negative => {
                    hints.negative_features.push(f.clone())
                }
                Input::Descriptor(f) => {
                    if entry.role == Role::Positive {
                        hints.positive_indices.push(query.features.len());
                    }
                    query.features.push(f.clone());
                }
            }
        }
        files
    }
    fn remove(&mut self, index: usize) -> bool {
        if index >= self.len() {
            return false;
        }
        self.entries.remove(index);
        self.explore = false;
        true
    }
    fn preview(&self, index: usize) -> Option<Preview> {
        match &self.entries.get(index)?.input {
            Input::Library(r) => Some(Preview::Library(r.clone())),
            Input::File(path) => Some(Preview::External(path.clone())),
            Input::Descriptor(_) => None,
        }
    }
}

impl Session {
    pub(super) fn summary(&self, ui: &AppWindow) {
        ui.set_timbre_back(!self.previous.is_empty());
        ui.set_timbre_references(self.seeds.rows());
        let (p, n) = (
            self.seeds.count(Role::Positive),
            self.seeds.count(Role::Negative),
        );
        ui.set_timbre_feedback(if p + n == 0 {
            "".into()
        } else {
            format!("+{p} / −{n}").into()
        });
        self.result_roles(ui);
    }
    fn result_item(&self, ui: &AppWindow, index: usize) -> Option<Entry> {
        let hit = self.results.get(index)?;
        let m = hit
            .matches
            .get(if ui.get_timbre_selected() == index as i32 {
                self.current
            } else {
                0
            })?;
        let label = format!(
            "{} · #{}",
            ui.get_timbre_rows().row_data(index)?.name,
            m.ordinal
        );
        Some(Entry::new(
            Input::Library(Reference {
                id: hit.id,
                stamp: hit.stamp.clone(),
                range: m.range,
            }),
            label,
        ))
    }
    pub(super) fn result_roles(&self, ui: &AppWindow) {
        let roles = (0..self.results.len())
            .map(|i| {
                self.result_item(ui, i)
                    .and_then(|item| self.seeds.entries.iter().find(|e| e.input == item.input))
                    .map_or(0, |e| code(e.role))
            })
            .collect::<Vec<_>>();
        ui.set_timbre_result_roles(ModelRc::new(VecModel::from(roles)));
    }
}

pub(super) struct Draft {
    seeds: Seeds,
    batch: usize,
    // Winit emits one event per dropped file. Once the user edits that group, a
    // subsequent drop starts another group and cannot retag earlier references.
    edited: bool,
    default_role: Role,
    token: Arc<()>,
}
impl Draft {
    fn publish(&self, ui: &AppWindow) {
        ui.set_reference_draft(self.seeds.rows());
        ui.set_reference_role(code(self.default_role));
        ui.set_reference_batch(self.seeds.len().saturating_sub(self.batch) as i32);
    }
}

impl Controller {
    pub(super) fn open_references(&self, ui: &AppWindow) {
        if ui.get_timbre_busy() || ui.get_background_blocked() || !ui.get_timbre_visible() {
            return;
        }
        let mut state = self.timbre.state.lock().unwrap();
        let draft = Draft {
            seeds: state.seeds.clone(),
            batch: state.seeds.len(),
            edited: false,
            default_role: Role::Reference,
            token: Arc::new(()),
        };
        draft.publish(ui);
        state.draft = Some(draft);
        ui.set_reference_note("".into());
        ui.set_reference_dialog(true);
    }
    pub(super) fn stage_files(&self, ui: &AppWindow, paths: Vec<PathBuf>) {
        let mut state = self.timbre.state.lock().unwrap();
        let Some(draft) = state.draft.as_mut() else {
            return;
        };
        let mut skipped = 0;
        if draft.edited {
            draft.batch = draft.seeds.len();
            draft.edited = false;
        }
        for path in paths {
            if !audiolib_core::is_supported_audio_extension(&path) {
                skipped += 1;
                continue;
            }
            let mut item = Entry::file(path);
            item.role = draft.default_role;
            if !draft.seeds.add(item) {
                skipped += 1;
            }
        }
        draft.publish(ui);
        if skipped > 0 {
            ui.set_reference_note(self.localized(
                "已跳过重复、不支持或超出 16 条的文件",
                "Skipped duplicates, unsupported files or items beyond 16",
            ));
        }
    }
    pub(super) fn bind_references(self: &Arc<Self>, ui: &AppWindow) {
        let c = self.clone();
        ui.on_reference_edit(move |action, row| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            if !ui.get_reference_dialog() {
                return;
            }
            if action == 0 {
                c.timbre.state.lock().unwrap().draft = None;
                ui.set_reference_dialog(false);
                ui.set_reference_draft(Default::default());
                return;
            }
            if !c.available() || !ui.get_timbre_visible() || ui.get_timbre_busy() {
                return;
            }
            let source = match action {
                9 => c
                    .selected
                    .lock()
                    .unwrap()
                    .clone()
                    .map(|f| (f, Range::default())),
                10 => c.timbre_wave_reference(),
                _ => None,
            };
            let mut state = c.timbre.state.lock().unwrap();
            let item = if action == 11 {
                state.result_item(&ui, ui.get_timbre_selected() as usize)
            } else {
                source.and_then(|(f, r)| Entry::library(f, r))
            };
            let Some(draft) = state.draft.as_mut() else {
                return;
            };
            ui.set_reference_note("".into());
            match action {
                1 => {
                    let token = draft.token.clone();
                    draft.batch = draft.seeds.len();
                    let db = c.provider();
                    let dialog = c.begin_native_dialog();
                    let owner = crate::dialogs::owner_handle(ui.window());
                    let cn = ui.get_chinese();
                    let app = c.clone();
                    std::thread::spawn(move || {
                        let files = crate::dialogs::choose_references(cn, owner);
                        drop(dialog);
                        let control = app.clone();
                        post(app.ui.clone(), move |ui| {
                            if !ui.get_reference_dialog()
                                || !Arc::ptr_eq(&db, &control.provider())
                                || control
                                    .timbre
                                    .state
                                    .lock()
                                    .unwrap()
                                    .draft
                                    .as_ref()
                                    .is_none_or(|d| !Arc::ptr_eq(&d.token, &token))
                            {
                                return;
                            }
                            match files {
                                Ok(paths) => control.stage_files(&ui, paths),
                                Err(message) => ui.set_reference_note(message.into()),
                            }
                        });
                    });
                }
                2 => {
                    if !draft.seeds.valid() {
                        ui.set_reference_note(c.localized(
                            "正参考、负参考各最多 8 条",
                            "Up to 8 positive and 8 negative examples",
                        ));
                        return;
                    }
                    if draft.seeds.len() > 0 && !draft.seeds.active() {
                        ui.set_reference_note(c.localized(
                            "至少保留一条普通或正参考",
                            "Keep a reference or positive example",
                        ));
                        return;
                    }
                    let next = state.draft.take().unwrap().seeds;
                    if next.entries != state.seeds.entries {
                        c.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                        state.seeds = next;
                        state.seeds.explore = false;
                        state.clear_results(&ui);
                        state.summary(&ui);
                    }
                    ui.set_reference_dialog(false);
                    ui.set_reference_draft(Default::default());
                    return;
                }
                3 => {
                    let i = row as usize;
                    if draft.seeds.remove(i) && i < draft.batch {
                        draft.batch -= 1;
                    }
                }
                4..=6 => {
                    draft.edited = true;
                    if let Some(e) = draft.seeds.entries.get_mut(row as usize) {
                        let new = role(action - 5);
                        e.role = if e.role == new { Role::Reference } else { new };
                    }
                }
                7 => {
                    draft.edited = true;
                    draft.default_role = role(row);
                    for e in &mut draft.seeds.entries[draft.batch..] {
                        e.role = draft.default_role;
                    }
                }
                8 => {
                    draft.edited = true;
                    for e in &mut draft.seeds.entries {
                        e.role = Role::Reference;
                    }
                    draft.default_role = Role::Reference;
                }
                9..=11 => {
                    draft.edited = true;
                    let Some(mut item) = item else {
                        return;
                    };
                    item.role = draft.default_role;
                    draft.batch = draft.seeds.len();
                    if !draft.seeds.add(item) {
                        ui.set_reference_note(
                            c.localized("该片段已添加或参考已满", "Already added or at capacity"),
                        );
                    }
                }
                _ => return,
            }
            draft.publish(&ui);
        });
    }

    pub(super) fn feedback(&self, ui: &AppWindow, action: i32, row: i32) {
        let mut state = self.timbre.state.lock().unwrap();
        let mut next = state.seeds.clone();
        let new = if matches!(action, 35 | 43) {
            Role::Positive
        } else {
            Role::Negative
        };
        if action == 37 {
            next.entries.retain(|e| e.role == Role::Reference);
        } else if matches!(action, 43 | 44) {
            let Some(e) = next.entries.get_mut(row as usize) else {
                return;
            };
            e.role = if e.role == new { Role::Reference } else { new };
        } else {
            let Some(mut item) = state.result_item(ui, row as usize) else {
                return;
            };
            if let Some(i) = next.entries.iter().position(|e| e.input == item.input) {
                if next.entries[i].role == new {
                    next.remove(i);
                } else {
                    next.entries[i].role = new;
                }
            } else {
                item.role = new;
                if !next.add(item) {
                    ui.set_timbre_message(
                        self.localized("最多 16 条参考", "At most 16 references"),
                    );
                    return;
                }
            }
        }
        if !next.valid() {
            ui.set_timbre_message(
                self.localized("正参考、负参考各最多 8 条", "Up to 8 examples per role"),
            );
            return;
        }
        next.explore = false;
        state.seeds = next;
        state.summary(ui);
        ui.set_timbre_message(self.localized(
            "已更新参考，点查找相似重新排序",
            "References updated. Search to refine.",
        ));
    }

    pub(super) fn reference_action(self: &Arc<Self>, ui: &AppWindow, row: i32, remove: bool) {
        if !ui.get_timbre_visible() || ui.get_timbre_busy() || ui.get_background_blocked() {
            return;
        }
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        let mut session = self.timbre.state.lock().unwrap();
        if remove {
            if session.seeds.remove(index) {
                self.timbre.sequence.fetch_add(1, Ordering::AcqRel);
                session.clear_results(ui);
                session.summary(ui);
            }
            return;
        }
        let Some(item) = session.seeds.preview(index) else {
            return;
        };
        session.pending = None;
        drop(session);
        let serial = self.timbre.sequence.fetch_add(1, Ordering::AcqRel) + 1;
        let selected = self.selection_generation.load(Ordering::Acquire);
        let db = self.provider();
        let app = self.clone();
        std::thread::spawn(move || {
            let valid = match &item {
                Preview::Library(r) => db.get_audio(r.id).is_ok_and(|file| {
                    !file.missing && file.sample_rate > 0 && stamp(&Source::from(&file)) == r.stamp
                }),
                // The file was explicitly picked or dropped by the user. Never send its path
                // to a server, or interpret a remote library path as an external file.
                Preview::External(path) => audiolib_core::validate_audio_path(path, &[]).is_ok(),
            };
            let c = app.clone();
            post(app.ui.clone(), move |ui| {
                if serial != c.timbre.sequence.load(Ordering::Acquire)
                    || selected != c.selection_generation.load(Ordering::Acquire)
                    || !c.available()
                    || !ui.get_timbre_visible()
                    || !Arc::ptr_eq(&db, &c.provider())
                {
                    return;
                }
                if !valid {
                    ui.set_timbre_message(c.localized(
                        "参考音已变更或不可用，请重新添加",
                        "Reference changed or unavailable. Add it again.",
                    ));
                    return;
                }
                match item {
                    Preview::Library(r) => {
                        let clip = r.range.end != 0;
                        c.select_id_guarded(r.id, (!clip).into(), Some(selected));
                        if clip && c.selection_generation.load(Ordering::Acquire) == selected + 1 {
                            c.timbre.state.lock().unwrap().pending =
                                Some((selected + 1, r.id, r.stamp, r.range, 0));
                        }
                    }
                    Preview::External(path) => {
                        c.preview_external_reference(&ui, path, serial, selected)
                    }
                }
            });
        });
    }

    fn preview_external_reference(
        self: &Arc<Self>,
        ui: &AppWindow,
        path: PathBuf,
        serial: u64,
        selected: u64,
    ) {
        let load = match self.enqueue_path_load(path.clone(), Some(selected)) {
            Ok(load) => load,
            Err(audiolib_core::Error::Cancelled) => return,
            Err(err) => {
                ui.set_timbre_message(err.to_string().into());
                return;
            }
        };
        let c = self.clone();
        std::thread::spawn(move || {
            let loaded = load.wait(Duration::from_secs(15));
            // A Stop or another selection supersedes a slow Load. Never fall through
            // to Play on the previous file if loading this reference failed.
            let _gate = c.latest_selection.lock().unwrap();
            if !c.available()
                || c.timbre.sequence.load(Ordering::Acquire) != serial
                || c.selection_generation.load(Ordering::Acquire) != selected + 1
            {
                return;
            }
            match loaded {
                Ok(status)
                    if status.generation == c.audio.status().generation
                        && status.file_path.as_ref() == Some(&path) =>
                {
                    if let Err(err) =
                        c.enqueue_selection_play_locked(SelectionPlayback::Play, &status)
                    {
                        c.status(err.to_string());
                    }
                }
                Ok(_) => {}
                Err(err) => c.status(err.to_string()),
            }
        });
    }
}
