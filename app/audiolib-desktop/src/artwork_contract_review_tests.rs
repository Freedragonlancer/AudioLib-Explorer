// app/audiolib-desktop/src/artwork_contract_review_tests.rs
//! Persisted custom covers follow real missing-record selection and relink flows.
use super::*;

#[test]
fn sidebar_cover_publication_skips_unchanged_rows_and_batches_a_hot_cache() {
    use shared_album_artwork::{
        cover_batch_due, reuse_sidebar_image, same_album_content, sidebar_image,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    let pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([25, 85, 120, 255]));
    let mut pending = 0;
    let mut batches = 0;
    let rows: Vec<_> = (0..6938)
        .map(|i| {
            let mut row = AlbumRow {
                id: i.to_string().into(),
                ..Default::default()
            };
            if i < 1158 {
                row.cover = sidebar_image(&pixels);
                pending += 1;
            }
            if cover_batch_due(pending, Duration::ZERO, i == 6937) && pending > 0 {
                batches += 1;
                pending = 0;
            }
            row
        })
        .collect();
    assert_eq!(pending, 0);
    assert!(batches < 32);
    assert!(cover_batch_due(0, Duration::from_secs(1), false));
    let model = ModelRc::new(VecModel::from(rows.clone()));
    // FilterModel observes real row notifications, including empty images.
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let _observer = slint::FilterModel::new(model.clone(), move |_| {
        count.set(count.get() + 1);
        true
    });
    changes.set(0);
    let publish = |rows| {
        publish_stable_rows_by(
            model.clone(),
            rows,
            |a, b| a.id == b.id,
            same_album_content,
            |_| panic!("same identities must retain their delegates"),
        )
    };
    let mut next = rows.clone();
    for row in next.iter_mut().take(ALBUM_THUMBNAILS) {
        row.cover = reuse_sidebar_image(row.cover.clone(), &pixels);
    }
    let start = Instant::now();
    publish(next);
    eprintln!(
        "6938 rows, 1158 covers: {batches} hot batches, {} unchanged row notifications in {:?}",
        changes.get(),
        start.elapsed()
    );
    assert_eq!(changes.get(), 0);
    let mut changed = rows;
    changed[0].cover = Default::default();
    changed[1].count = "2".into();
    changed[2].cover = reuse_sidebar_image(changed[2].cover.clone(), &image::RgbaImage::new(8, 8));
    publish(changed);
    assert_eq!(changes.get(), 3);
}

#[test]
fn startup_cover_option_populates_an_unselected_library() {
    isolated("album_review::management::contracts::child_startup_cover_option");
}

#[test]
#[ignore = "isolated background cover cache regression"]
fn child_startup_cover_option() {
    let fixture = fixture();
    let file = fixture
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results
        .remove(0);
    fixture.controller.config.lock().unwrap().allowed_scan_roots =
        vec![fixture.root.join("sounds")];
    let connection = rusqlite::Connection::open(fixture.provider.database_path()).unwrap();
    audiolib_db::register_library_functions(&connection).unwrap();
    connection.execute(
        "UPDATE audio_files SET metadata_json=json_set(audiolib_metadata_json(metadata_json),'$.wav_metadata.fields.library','Cached library') WHERE id=?1",
        [file.id],
    ).unwrap();
    drop(connection);
    embedded_cover(Path::new(&file.file_path));
    search(&fixture, "", 4);
    wait_for(&fixture.ui, |ui| ui.get_albums().row_count() == 1);
    assert_eq!(
        fixture
            .ui
            .get_albums()
            .row_data(0)
            .unwrap()
            .cover
            .size()
            .width,
        0
    );

    fixture.ui.invoke_artwork_precache_changed(true);
    wait_for(&fixture.ui, |ui| {
        !ui.get_artwork_precache_busy()
            && ui
                .get_albums()
                .row_data(0)
                .is_some_and(|row| row.cover.size().width > 0)
    });
    assert!(
        fixture
            .ui
            .get_artwork_precache_status()
            .contains("found 1 covers")
    );
    fixture.ui.invoke_artwork_precache_changed(false);
    finish(&fixture);
}

#[test]
fn manual_sidebar_load_reaches_libraries_beyond_the_initial_cache_window() {
    isolated("album_review::management::contracts::child_manual_sidebar_covers");
}

#[test]
#[ignore = "isolated manual library cover loading"]
fn child_manual_sidebar_covers() {
    let fixture = fixture();
    let file = fixture
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results
        .remove(0);
    let sounds = fixture.root.join("sounds");
    fixture.controller.config.lock().unwrap().allowed_scan_roots = vec![sounds.clone()];
    let db = rusqlite::Connection::open(fixture.provider.database_path()).unwrap();
    audiolib_db::register_library_functions(&db).unwrap();
    for index in 0..=ALBUM_THUMBNAILS {
        let name = format!("Poster {index:02}");
        let filename = format!("{name}.wav");
        let path = sounds.join(&filename);
        std::fs::copy(&file.file_path, &path).unwrap();
        embedded_cover(&path);
        let metadata = serde_json::json!({"wav_metadata":{"fields":{"library": name}}}).to_string();
        let path = audiolib_db::display_path(&path.canonicalize().unwrap());
        db.execute("INSERT INTO audio_files(file_path,path_key,filename,folder_id,metadata_json) VALUES(?1,?1,?2,?3,?4)",
            rusqlite::params![path, filename, file.folder_id, metadata]).unwrap();
    }
    drop(db);
    search(&fixture, "Poster", ALBUM_THUMBNAILS + 1);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums().row_count() == ALBUM_THUMBNAILS + 1
    });
    let selected = fixture.ui.get_selected_id();
    fixture.ui.invoke_library_covers_requested();
    wait_for(&fixture.ui, |ui| {
        !ui.get_artwork_precache_busy() && ui.get_albums().iter().all(|r| r.cover.size().width > 0)
    });
    assert_eq!(fixture.ui.get_selected_id(), selected);
    assert!(!fixture.ui.get_artwork_precache_enabled());
    // A new publication must not blank the tail while it waits for the cache.
    let rows = fixture.ui.get_albums();
    let mut last = rows.row_data(ALBUM_THUMBNAILS).unwrap();
    let loaded = last.cover.clone();
    last.name = "".into();
    rows.set_row_data(ALBUM_THUMBNAILS, last);
    let held = fixture.controller.artwork_cache_lock.lock().unwrap();
    search(&fixture, "Poster", ALBUM_THUMBNAILS + 1);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums()
            .row_data(ALBUM_THUMBNAILS)
            .is_some_and(|row| !row.name.is_empty())
    });
    assert_eq!(
        fixture
            .ui
            .get_albums()
            .row_data(ALBUM_THUMBNAILS)
            .unwrap()
            .cover,
        loaded
    );
    drop(held);
    search(&fixture, "gore", 3);
    wait_for(&fixture.ui, |ui| ui.get_albums().row_count() == 0);
    search(&fixture, "Poster", ALBUM_THUMBNAILS + 1);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums()
            .row_data(ALBUM_THUMBNAILS)
            .is_some_and(|r| r.cover.size().width > 0)
    });
    finish(&fixture);
}

#[test]
fn sidebar_covers_survive_search_while_cache_is_busy() {
    isolated("album_review::management::contracts::child_sidebar_cache_contention");
}

#[test]
#[ignore = "isolated sidebar cache contention"]
fn child_sidebar_cache_contention() {
    let fixture = fixture();
    let file = selected_artwork_file(&fixture);
    let (path, _) = override_paths(&fixture.controller, &file);
    manual_cover(&path);

    search(&fixture, "", 4);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.cover.size().width > 0)
    });
    let rows = fixture.ui.get_albums();
    let mut row = rows.row_data(0).unwrap();
    row.name = "Awaiting refreshed model".into();
    rows.set_row_data(0, row);

    let held = fixture.controller.artwork_cache_lock.lock().unwrap();
    search(&fixture, "", 4);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.name == "Artwork album")
    });
    let row = fixture.ui.get_albums().row_data(0).unwrap();
    let pixels = row
        .cover
        .to_rgba8()
        .expect("temporarily busy cache keeps the same cover");
    assert_eq!(pixels.width(), 3);
    assert_eq!(pixels.as_slice()[0].b, 255);

    let rows = fixture.ui.get_albums();
    let mut row = rows.row_data(0).unwrap();
    row.name = "Awaiting invalidated facets".into();
    rows.set_row_data(0, row);
    // A semantic refresh, such as after a scan or relink, invalidates the old
    // directory identity even if this search still returns the same album ID.
    fixture.controller.request_search(&fixture.ui, true, false);
    wait_for(&fixture.ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.name == "Artwork album")
    });
    let row = fixture.ui.get_albums().row_data(0).unwrap();
    assert_eq!(row.cover.size().width, 0);
    drop(held);
    finish(&fixture);
}

#[test]
fn missing_selection_reloads_its_custom_cover_after_selecting_another_record() {
    isolated("album_review::management::contracts::child_missing_custom_cover_selection");
}

#[test]
#[ignore = "isolated missing-record artwork regression"]
fn child_missing_custom_cover_selection() {
    let fixture = fixture();
    let file = selected_artwork_file(&fixture);
    let (custom, _) = override_paths(&fixture.controller, &file);
    manual_cover(&custom);
    let original_bytes = std::fs::read(&file.file_path).unwrap();
    let held = fixture.root.join("held.wav");
    std::fs::rename(&file.file_path, &held).unwrap();
    ScanService::new(fixture.provider.clone())
        .scan(
            &fixture.root.join("sounds"),
            &ScanOptions {
                incremental: false,
                ..Default::default()
            },
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    assert!(fixture.provider.get_audio(file.id).unwrap().missing);
    let other = fixture
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results
        .into_iter()
        .find(|other| other.id != file.id)
        .unwrap();

    fixture.controller.select_id(file.id, false);
    let expected = file.id.to_string();
    wait_for(&fixture.ui, move |ui| {
        ui.get_selected_id().as_str() == expected
            && ui.get_selected_missing()
            && ui.get_album_cover_ready()
    });
    assert_eq!(fixture.ui.get_album_cover().size().width, 3);
    fixture.controller.select_id(other.id, false);
    let expected = other.id.to_string();
    wait_for(&fixture.ui, move |ui| {
        ui.get_selected_id().as_str() == expected && !ui.get_album_cover_ready()
    });
    fixture.controller.select_id(file.id, false);
    let expected = file.id.to_string();
    wait_for(&fixture.ui, move |ui| {
        ui.get_selected_id().as_str() == expected
            && ui.get_selected_missing()
            && ui.get_album_cover_ready()
    });
    assert_eq!(fixture.ui.get_album_cover().size().width, 3);
    assert_eq!(std::fs::read(&held).unwrap(), original_bytes);
    assert!(custom.is_file());
    finish(&fixture);
}

#[test]
fn relink_refresh_reloads_the_retained_records_custom_cover() {
    isolated("album_review::management::contracts::child_relink_custom_cover");
}

#[test]
#[ignore = "isolated retained-selection artwork regression"]
fn child_relink_custom_cover() {
    let fixture = fixture();
    let file = fixture
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results
        .remove(0);
    assert!(audiolib_core::album(&file.attributes).is_empty());
    fixture.controller.config.lock().unwrap().allowed_scan_roots =
        vec![fixture.root.join("sounds")];
    fixture.controller.select_id(file.id, false);
    let expected = file.id.to_string();
    wait_for(&fixture.ui, move |ui| {
        ui.get_selected_id().as_str() == expected
    });
    let (custom, _) = override_paths(&fixture.controller, &file);
    manual_cover(&custom);
    fixture.controller.queue_artwork(&file);
    wait_for(&fixture.ui, |ui| ui.get_album_cover_ready());
    assert_eq!(fixture.ui.get_album_cover().size().width, 3);

    let original_bytes = std::fs::read(&file.file_path).unwrap();
    // Relinking within this folder preserves the shared album. Moving into a
    // different album must not carry a per-WAV custom cover along with it.
    let target = Path::new(&file.file_path)
        .parent()
        .unwrap()
        .join("relinked.wav");
    std::fs::write(&target, &original_bytes).unwrap();
    let expected_path = audiolib_db::display_path(&target.canonicalize().unwrap());
    fixture
        .controller
        .run_library_operation(LibraryOperation::Relink(file.id, target.clone()));
    wait_for(&fixture.ui, move |ui| {
        !ui.get_library_busy()
            && ui.get_selected_path().as_str() == expected_path
            && ui.get_album_cover_ready()
    });
    assert_eq!(fixture.ui.get_album_cover().size().width, 3);
    let linked = fixture.provider.get_audio(file.id).unwrap();
    assert_eq!(linked.id, file.id);
    assert_eq!(override_paths(&fixture.controller, &linked).0, custom);
    assert_eq!(std::fs::read(&file.file_path).unwrap(), original_bytes);
    assert_eq!(std::fs::read(&target).unwrap(), original_bytes);
    assert!(custom.is_file());
    finish(&fixture);
}

#[test]
fn album_representative_survives_search_refresh_and_respects_manual_choices() {
    isolated("album_review::management::contracts::child_album_representative_refresh");
}

#[test]
#[ignore = "isolated generated album representative regression"]
fn child_album_representative_refresh() {
    let fixture = fixture();
    let controller = &fixture.controller;
    let ui = &fixture.ui;
    controller.config.lock().unwrap().allowed_scan_roots = vec![fixture.root.join("sounds")];
    let connection = rusqlite::Connection::open(fixture.provider.database_path()).unwrap();
    audiolib_db::register_library_functions(&connection).unwrap();
    connection
        .execute_batch(
            "UPDATE audio_files SET metadata_json=json_set(audiolib_metadata_json(metadata_json),'$.wav_metadata.fields.library','Shared artwork');",
        )
        .unwrap();
    drop(connection);
    let files = fixture
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results;
    let selected = files
        .iter()
        .find(|file| file.filename == "wind.wav")
        .unwrap();
    let first = &files[0];
    assert_ne!(first.id, selected.id);
    assert_ne!(first.folder_id, selected.folder_id);
    embedded_cover(Path::new(&selected.file_path));
    search(&fixture, "", 4);
    wait_for(ui, |ui| ui.get_albums().row_count() == 1);
    controller.select_id(selected.id, false);
    wait_for(ui, |ui| {
        ui.get_album_cover_ready()
            && ui
                .get_albums()
                .row_data(0)
                .is_some_and(|row| row.cover.size().width > 0)
    });

    // The representative is outside the refreshed query. Its source can also
    // disappear: sidebar work must reuse generated pixels without opening a WAV.
    let held = fixture.root.join("held-representative.wav");
    std::fs::rename(&selected.file_path, &held).unwrap();
    // Cancelling work retains the valid sidebar hint. Selecting a different
    // directory in that same album must clear the detail cover instead of
    // borrowing the wind directory's pixels.
    controller.cancel_artwork();
    controller.select_id(first.id, false);
    let expected = first.id.to_string();
    wait_for(ui, move |ui| {
        ui.get_selected_id().as_str() == expected && !ui.get_album_cover_ready()
    });
    ui.set_albums(ModelRc::new(VecModel::<AlbumRow>::default()));
    search(&fixture, "gore", 3);
    wait_for(ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.cover.size().width > 0)
    });
    assert_eq!(
        ui.get_albums().row_data(0).unwrap().name.as_str(),
        "Shared artwork"
    );
    assert!(!ui.get_album_cover_ready());

    let generated = controller.cached_artwork_path(selected).unwrap();
    {
        let _cache = controller.artwork_cache_lock.lock().unwrap();
        std::fs::remove_file(&generated).unwrap();
    }
    ui.set_albums(ModelRc::new(VecModel::<AlbumRow>::default()));
    search(&fixture, "gore", 3);
    wait_for(ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.cover.size().width == 0)
    });
    assert!(!ui.get_album_cover_ready());

    let (custom, _) = override_paths(controller, first);
    manual_cover(&custom);
    // A manual edit in gore must first become the current successful directory
    // cover. Searching alone must not overwrite the last valid wind hint.
    controller.select_id(first.id, false);
    controller.queue_artwork(first);
    let expected = first.id.to_string();
    wait_for(ui, move |ui| {
        ui.get_selected_id().as_str() == expected
            && ui.get_album_cover_ready()
            && ui.get_album_cover().size().width == 3
            && ui
                .get_albums()
                .row_data(0)
                .is_some_and(|row| row.cover.size().width == 3)
    });
    ui.set_albums(ModelRc::new(VecModel::<AlbumRow>::default()));
    search(&fixture, "gore", 3);
    wait_for(ui, |ui| {
        ui.get_albums()
            .row_data(0)
            .is_some_and(|row| row.cover.size().width == 3)
    });
    ui.invoke_artwork_action_requested(3);
    wait_for(ui, |ui| {
        !ui.get_artwork_busy()
            && !ui.get_album_cover_ready()
            && ui
                .get_albums()
                .row_data(0)
                .is_some_and(|row| row.cover.size().width == 0)
    });
    assert!(!custom.exists());
    assert!(held.is_file());
    finish(&fixture);
}
