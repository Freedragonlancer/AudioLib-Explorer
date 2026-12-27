// app/audiolib-desktop/src/artwork_precache.rs
//! Cancellable library cover warmup. Startup is opt-in and local; the sidebar also supports server snapshots.
use super::*;

impl Controller {
    pub(super) fn cancel_artwork_precache(&self) {
        self.artwork_precache_cancel
            .lock()
            .unwrap()
            .store(true, Ordering::Release);
    }

    pub(super) fn start_artwork_precache(self: &Arc<Self>) {
        if self.pregenerate_album_artwork.load(Ordering::Acquire) && !self.remote_read_only() {
            self.start_cover_run(false);
        }
    }

    pub(super) fn start_manual_artwork_precache(self: &Arc<Self>) {
        self.start_cover_run(true);
    }

    fn start_cover_run(self: &Arc<Self>, manual: bool) {
        if !self.available()
            || !self.show_album_artwork.load(Ordering::Acquire)
            || self.artwork_precache_busy.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *self.artwork_precache_cancel.lock().unwrap() = cancel.clone();
        let source_generation = self.source_generation.load(Ordering::Acquire);
        let provider = self.provider();
        if manual {
            *self.manual_cover_source.lock().unwrap() = Some(source_generation);
        }
        let worker = self.clone();
        post(self.ui.clone(), |ui| {
            ui.set_artwork_precache_busy(true);
            ui.set_artwork_precache_status(
                if ui.get_chinese() {
                    "正在准备音效库封面…"
                } else {
                    "Preparing library covers…"
                }
                .into(),
            );
        });
        let spawned = std::thread::Builder::new()
            .name("audiolib-artwork-precache".into())
            .spawn(move || {
                let result = survive_panic(
                    || worker.precache_artwork(&provider, source_generation, &cancel),
                    || internal_error(worker.chinese.load(Ordering::Acquire), "载入封面", "Loading covers"),
                );
                let confirmed = worker.clone();
                post(worker.ui.clone(), move |ui| {
                    confirmed.artwork_precache_busy.store(false, Ordering::Release);
                    ui.set_artwork_precache_busy(false);
                    if confirmed.source_generation.load(Ordering::Acquire) != source_generation
                        || !Arc::ptr_eq(&provider, &confirmed.provider()) {
                        ui.set_artwork_precache_status("".into());
                        confirmed.start_artwork_precache();
                        return;
                    }
                    let status = match result {
                        Ok((done, total, found)) if cancel.load(Ordering::Acquire) || done < total => {
                            if ui.get_chinese() {
                                format!("已取消：检查 {done}/{total} 个音效库，找到 {found} 张封面")
                            } else {
                                format!("Cancelled: checked {done}/{total} libraries, found {found} covers")
                            }
                        }
                        Ok((_, total, found)) => {
                            if ui.get_chinese() {
                                format!("已检查 {total} 个音效库，找到 {found} 张封面")
                            } else {
                                format!("Checked {total} libraries, found {found} covers")
                            }
                        }
                        Err(error) => error,
                    };
                    ui.set_artwork_precache_status(status.into());
                    ui.invoke_artwork_cache_refresh_requested();
                });
            });
        if let Err(error) = spawned {
            let confirmed = self.clone();
            post(self.ui.clone(), move |ui| {
                confirmed
                    .artwork_precache_busy
                    .store(false, Ordering::Release);
                ui.set_artwork_precache_busy(false);
                ui.set_artwork_precache_status(error.to_string().into());
            });
        }
    }

    fn precache_artwork(
        self: &Arc<Self>,
        provider: &SqliteProvider,
        source_generation: u64,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(usize, usize, usize), String> {
        let albums =
            match provider.album_facets_cancellable(&SearchRequest::default(), cancel.clone()) {
                Ok(albums) => albums
                    .into_iter()
                    .filter(|f| f.album.kind == AlbumKind::Metadata)
                    .collect::<Vec<_>>(),
                Err(audiolib_core::Error::Cancelled) => return Ok((0, 0, 0)),
                Err(error) => return Err(error.to_string()),
            };
        let cached_only = self.remote_read_only() && self.remote_artwork_context().is_none();
        let total = albums.len();
        let mut found = 0;
        let mut done = 0usize;
        let mut updates = Vec::new();
        let mut last_update = Instant::now();
        let mut first_error = None;
        for (index, facet) in albums.into_iter().enumerate() {
            if cancel.load(Ordering::Acquire)
                || !self.available()
                || !self.show_album_artwork.load(Ordering::Acquire)
                || self.source_generation.load(Ordering::Acquire) != source_generation
            {
                break;
            }
            let album = facet.album;
            let hint = self.remembered_album_folder(provider, album.id);
            let folder = Self::sidebar_artwork_folder(provider, &album, hint.as_ref());
            if let Some(folder) = folder {
                let job = ArtworkJob {
                    background: true,
                    album,
                    folder,
                    source_generation,
                    epoch: self.artwork_epoch.load(Ordering::Acquire),
                    cancel: cancel.clone(),
                    notice: Mutex::new(None),
                };
                let pixels = self.load_artwork(&job);
                if let Some(message) = job.notice.lock().unwrap().take() {
                    first_error.get_or_insert(message);
                }
                if let Some(pixels) = pixels {
                    let side = self.sidebar_cover_side();
                    let pixels = if pixels.width().max(pixels.height()) > side {
                        image::DynamicImage::ImageRgba8(pixels)
                            .thumbnail(side, side)
                            .into_rgba8()
                    } else {
                        pixels
                    };
                    updates.push((
                        index,
                        job.album.id,
                        shared_album_artwork::SidebarCover { hint, pixels },
                    ));
                    found += 1;
                }
            }
            done += 1;
            if shared_album_artwork::cover_batch_due(
                updates.len(),
                last_update.elapsed(),
                done == total,
            ) && (done < total || !updates.is_empty())
            {
                last_update = Instant::now();
                let batch = std::mem::take(&mut updates);
                let confirmed = self.clone();
                let run_cancel = cancel.clone();
                post(self.ui.clone(), move |ui| {
                    if confirmed.source_generation.load(Ordering::Acquire) != source_generation
                        || run_cancel.load(Ordering::Acquire)
                        || !confirmed.show_album_artwork.load(Ordering::Acquire)
                    {
                        return;
                    }
                    if !batch.is_empty() {
                        confirmed.apply_sidebar_covers(&ui, batch);
                    }
                    // The completion callback publishes the definitive count.
                    if done == total {
                        return;
                    }
                    ui.set_artwork_precache_status(
                        if ui.get_chinese() {
                            format!("正在载入封面：{done}/{total}，找到 {found} 张")
                        } else {
                            format!("Loading covers: {done}/{total}, found {found}")
                        }
                        .into(),
                    );
                });
            }
        }
        if let Some(error) = first_error
            && done == total
            && !cancel.load(Ordering::Acquire)
        {
            return Err(if self.chinese.load(Ordering::Acquire) {
                format!("已检查 {total} 个音效库，找到 {found} 张封面。{error}")
            } else {
                format!("Checked {total} libraries, found {found} covers. {error}")
            });
        }
        if cached_only && done == total && found < total && !cancel.load(Ordering::Acquire) {
            return Err(if self.chinese.load(Ordering::Acquire) {
                format!("已载入 {found} 张缓存封面；其余封面需要连接支持封面的服务器")
            } else {
                format!(
                    "Loaded {found} cached covers. Connect to a server with cover support for the rest."
                )
            });
        }
        Ok((done, total, found))
    }
}
