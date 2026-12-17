// app/audiolib-desktop/src/timbre/references.rs
//! Transient references share the player's existing selection and transport generations.
use super::*;

enum Preview {
    Library(Reference),
    External(PathBuf),
}

impl Seeds {
    pub(super) fn len(&self) -> usize {
        self.refs.len() + self.paths.len() + self.imported.len()
    }

    // The model and both actions use the same ordering. REAPER only sent descriptors.
    pub(super) fn publish(&self, ui: &AppWindow) {
        let rows = self
            .refs
            .iter()
            .map(|(item, name)| crate::TimbreReference {
                name: name.as_str().into(),
                kind: i32::from(item.range.end != 0),
            })
            .chain(self.paths.iter().map(|path| {
                crate::TimbreReference {
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .as_ref()
                        .into(),
                    kind: 2,
                }
            }))
            .chain((0..self.imported.len()).map(|i| crate::TimbreReference {
                name: format!("REAPER · #{}", i + 1).into(),
                kind: 3,
            }))
            .collect::<Vec<_>>();
        ui.set_timbre_references(ModelRc::new(VecModel::from(rows)));
    }

    fn remove(&mut self, index: usize) -> bool {
        if index >= self.len() {
            return false;
        }
        if index < self.refs.len() {
            self.refs.remove(index);
        } else if index < self.refs.len() + self.paths.len() {
            self.paths.remove(index - self.refs.len());
        } else {
            self.imported
                .remove(index - self.refs.len() - self.paths.len());
        }
        self.explore = false;
        if self.len() == 0 {
            self.positive.clear();
            self.negative.clear();
        }
        true
    }

    fn preview(&self, index: usize) -> Option<Preview> {
        if let Some((reference, _)) = self.refs.get(index) {
            Some(Preview::Library(reference.clone()))
        } else {
            self.paths
                .get(index - self.refs.len())
                .cloned()
                .map(Preview::External)
        }
    }
}

impl Controller {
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
