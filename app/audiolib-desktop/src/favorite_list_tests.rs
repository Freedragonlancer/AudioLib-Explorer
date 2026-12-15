// app/audiolib-desktop/src/favorite_list_tests.rs
//! Row favorites persist immediately, and the list filter stays in the open folder.
use super::*;
use std::cell::Cell;
use std::rc::Rc;

fn tiny_wav() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend(38u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(48_000u32.to_le_bytes());
    bytes.extend(96_000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(2u32.to_le_bytes());
    bytes.extend(0i16.to_le_bytes());
    bytes
}

#[test]
fn folder_favorite_filter_keeps_the_open_folder() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    ui.set_selected_folder_path("D:\\Sounds\\Aircraft".into());
    let filters = Rc::new(Cell::new(0));
    let libraries = Rc::new(Cell::new(0));
    let observed_filters = filters.clone();
    ui.on_filter_requested(move || observed_filters.set(observed_filters.get() + 1));
    let observed_libraries = libraries.clone();
    ui.on_all_library_requested(move || observed_libraries.set(observed_libraries.get() + 1));
    ui.invoke_toggle_folder_favorites();
    assert!(ui.get_favorites_only());
    assert_eq!(ui.get_selected_folder_path(), "D:\\Sounds\\Aircraft");
    assert_eq!(filters.get(), 1);
    assert_eq!(libraries.get(), 0);
    ui.invoke_toggle_folder_favorites();
    assert!(!ui.get_favorites_only());
    assert_eq!(ui.get_selected_folder_path(), "D:\\Sounds\\Aircraft");
    assert_eq!(filters.get(), 2);
    assert_eq!(libraries.get(), 0);
}

#[test]
fn rating_preview_in_both_layouts() {
    use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for modern in [false, true] {
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
        crate::theme::apply_theme(
            &ui,
            if modern {
                audiolib_core::config::STUDIO_THEME
            } else {
                audiolib_core::config::DEFAULT_THEME
            },
        );
        ui.set_chinese(true);
        ui.set_ratings_epoch(1);
        ui.on_rating_text(|_, _, _| "8.7".into());
        ui.on_valid_rating(|value| audiolib_core::ratings::Rating::parse(&value).is_some());
        let name = "Foley · 木门细节";
        ui.set_albums(ModelRc::new(VecModel::from(vec![crate::AlbumRow {
            id: "12".into(),
            name: name.into(),
            count: "206".into(),
            ..Default::default()
        }])));
        ui.set_library_sidebar_page(2);
        ui.show().unwrap();
        ui.window().take_snapshot().unwrap();
        let row = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &ui,
            &format!("{name} (206)"),
        )
        .next()
        .unwrap();
        assert!(row.accessible_description().unwrap().contains("8.7"));
        ui.on_rating_text(|album, id, _| {
            if album && id == "12" {
                "8.7"
            } else if !album && id == "2" {
                "9.2"
            } else if !album && id == "3" {
                "7.6"
            } else if !album && id == "4" {
                "0.0"
            } else {
                ""
            }
            .into()
        });
        ui.set_ratings_epoch(2);
        ui.set_library_sidebar_page(0);
        ui.set_folders(ModelRc::new(VecModel::from(
            [
                "Studio Foley",
                "木门细节",
                "夜间街道 · 雨声与远处车流的长环境录音",
                "测试录音",
                "尚未整理",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, title)| crate::FolderRow {
                id: (i + 1).to_string().into(),
                name: title.into(),
                path: format!("Foley/{title}").into(),
                count: ["1,280", "206", "1,023", "24", "27"][i].into(),
                depth: if i == 0 { 0 } else { 1 },
                expanded: i == 0,
                has_children: i == 0,
            })
            .collect::<Vec<_>>(),
        )));
        ui.set_has_selection(true);
        ui.set_selected_folder(1);
        ui.set_selected_folder_id("1".into());
        ui.set_file_folder_id("2".into());
        ui.set_selected_album(name.into());
        ui.set_selected_album_id("12".into());
        ui.set_selected_id("42".into());
        ui.set_selected_name("Door close wood 01.wav".into());
        ui.set_selected_format("48 kHz / 24 bit / 2 ch / 00:02.40".into());
        ui.set_rows(ModelRc::new(VecModel::from(vec![AudioRow {
            id: "42".into(),
            name: "Door close wood 01.wav".into(),
            duration: "2.40s".into(),
            format: "48k / 24b".into(),
            channels: "2".into(),
            ..Default::default()
        }])));
        ui.set_selected_row(0);
        ui.window().take_snapshot().unwrap();
        let label = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &ui,
            "文件夹：木门细节",
        )
        .next()
        .unwrap();
        let tip = label.accessible_description().unwrap();
        assert!(
            tip.contains("9.2") && tip.matches("/ 10").count() == 1,
            "{tip}"
        );
        for visible in [true, false] {
            ui.set_folder_show_rating(visible);
            let snap = ui.window().take_snapshot().unwrap();
            assert_eq!(label.accessible_description().unwrap(), tip);
            if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
                image::save_buffer(
                    Path::new(&dir).join(format!("scores-{modern}-{visible}.png")),
                    snap.as_bytes(),
                    snap.width(),
                    snap.height(),
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
        ui.set_folder_show_rating(true);
        ui.invoke_edit_rating(true, "12".into(), name.into(), name.into());
        assert_eq!(ui.get_rating_input(), "8.7");
        let snap = ui.window().take_snapshot().unwrap();
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            image::save_buffer(
                Path::new(&dir).join(format!("rating-{modern}.png")),
                snap.as_bytes(),
                snap.width(),
                snap.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        ui.hide().unwrap();
    }
}

#[test]
fn favorite_star_hover_tracks_only_the_current_sound() {
    use i_slint_backend_testing::{
        ElementHandle, TestingBackend, TestingBackendOptions, mock_elapsed_time,
    };
    use std::time::Duration;

    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for modern in [false, true] {
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
        let theme = if modern {
            audiolib_core::config::STUDIO_THEME
        } else {
            audiolib_core::config::DEFAULT_THEME
        };
        crate::theme::apply_theme(&ui, theme);
        ui.set_chinese(!modern);
        let prefix = if modern {
            "Favorite label: "
        } else {
            "收藏标签："
        };
        let names = ["door.wav", "wind.wav", "rain.wav", "street.wav", "city.wav"];
        let rows = names
            .iter()
            .enumerate()
            .map(|(i, name)| AudioRow {
                id: (i + 1).to_string().into(),
                name: (*name).into(),
                favorite: i != 0,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        ui.set_rows(ModelRc::new(VecModel::from(rows)));
        ui.set_selected_row(4);
        let requests = Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = requests.clone();
        ui.on_favorite_labels_requested(move |id| observed.borrow_mut().push(id.to_string()));
        ui.show().unwrap();
        ui.window().take_snapshot().unwrap();
        let list_id = if modern {
            "AppWindow::studio-result-list"
        } else {
            "AppWindow::result-list"
        };
        let list = ElementHandle::find_by_element_id(&ui, list_id)
            .next()
            .unwrap();
        let hover = |name: &str, ms| {
            let label = format!("{prefix}{name}");
            let star = list
                .query_descendants()
                .match_predicate(move |e| e.accessible_label().is_some_and(|s| s == label))
                .find_first()
                .unwrap();
            let mut position = star.absolute_position();
            position.x += star.size().width / 2.0;
            position.y += star.size().height / 2.0;
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
            // Let the pointer change and the delayed lookup run on separate frames.
            for _ in 0..ms / 10 {
                mock_elapsed_time(Duration::from_millis(10));
            }
            star
        };
        hover("door.wav", 250);
        hover("street.wav", 20);
        let wind = hover("wind.wav", 250);
        assert_eq!(&*requests.borrow(), &["2"]);
        ui.set_hovered_label_text("Winter".into());
        ui.set_hovered_label_id("2".into());
        assert!(wind.accessible_description().unwrap().contains("Winter"));
        let rain = hover("rain.wav", 250);
        assert_eq!(&*requests.borrow(), &["2", "3"]);
        assert!(!rain.accessible_description().unwrap().contains("Winter"));
        let street = if modern {
            "Night street"
        } else {
            "雨夜街道"
        };
        let labels = if modern {
            "Default, Night street"
        } else {
            "Default、雨夜街道"
        };
        ui.set_hovered_label_text(labels.into());
        ui.set_hovered_label_id("3".into());
        mock_elapsed_time(Duration::from_millis(650));
        let tip = rain.accessible_description().unwrap();
        assert!(tip.contains("Default") && tip.contains(street));
        assert_eq!(ui.get_selected_row(), 4);
        assert_eq!(ui.get_theme_stage(), 0);
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            let snap = ui.window().take_snapshot().unwrap();
            image::save_buffer(
                Path::new(&dir).join(format!("favorite-star-{modern}.png")),
                snap.as_bytes(),
                snap.width(),
                snap.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        ui.hide().unwrap();
    }
}

#[test]
fn row_star_opens_the_design_theme_picker_in_both_layouts() {
    use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for modern in [false, true] {
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
        ui.global::<crate::Theme>().set_modern_style(modern);
        ui.set_rows(ModelRc::new(VecModel::from(vec![
            AudioRow {
                id: "7".into(),
                name: "door.wav".into(),
                favorite: false,
                ..Default::default()
            },
            AudioRow {
                id: "8".into(),
                name: "wind.wav".into(),
                favorite: true,
                ..Default::default()
            },
        ])));
        let events = Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = events.clone();
        ui.on_theme_load(move |id| observed.borrow_mut().push(id.to_string()));
        ui.show().unwrap();
        ui.set_library_sidebar_page(1);
        ui.set_design_theme_id("default".into());
        ui.set_theme_total("2".into());
        ui.set_design_themes(ModelRc::new(VecModel::from(vec![
            crate::DesignThemeRow {
                id: "default".into(),
                name: "Default".into(),
                system: true,
                member: true,
                count: "2".into(),
            },
            crate::DesignThemeRow {
                id: "door".into(),
                name: "Door mechanisms".into(),
                count: "1".into(),
                ..Default::default()
            },
        ])));
        ui.window().take_snapshot().unwrap();
        let defaults = Rc::new(Cell::new(0));
        let requested = defaults.clone();
        ui.on_theme_default_requested(move || requested.set(requested.get() + 1));
        click_favorite(&ui, "Collapse favorite labels");
        assert!(ui.get_themes_collapsed());
        assert!(events.borrow().is_empty());
        click_favorite(&ui, "Favorite labels");
        assert_eq!(defaults.get(), 1);
        assert!(!ui.get_themes_collapsed());
        assert_eq!(events.borrow_mut().pop().as_deref(), Some(""));
        let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
        let requested = opened.clone();
        ui.on_theme_open(move |id, _| requested.borrow_mut().push(id.to_string()));
        let tree = ui.window().take_snapshot().unwrap();
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            image::save_buffer(
                Path::new(&dir).join(format!("theme-tree-{modern}.png")),
                tree.as_bytes(),
                tree.width(),
                tree.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        click_favorite(&ui, "Open favorite label Default");
        click_favorite(&ui, "Open favorite label Door mechanisms");
        assert_eq!(&*opened.borrow(), &["default", "door"]);
        // A narrow pane must leave both copy targets independent from opening a list.
        let copies = Rc::new(std::cell::RefCell::new(Vec::new()));
        let requested = copies.clone();
        ui.on_theme_copy(move |id| requested.borrow_mut().push(id.to_string()));
        let initial_width = ui.get_sidebar_preferred_width();
        ui.set_sidebar_preferred_width(170.0);
        ui.window().take_snapshot().unwrap();
        click_favorite(&ui, "Copy CLI command Default");
        click_favorite(&ui, "Copy CLI command Door mechanisms");
        assert_eq!(&*copies.borrow(), &["default", "door"]);
        assert_eq!(&*opened.borrow(), &["default", "door"]);
        ui.set_sidebar_preferred_width(initial_width);
        ui.window().take_snapshot().unwrap();
        click_favorite(&ui, "Favorite label: door.wav");
        assert_eq!(ui.get_theme_stage(), 1);
        let snap = ui.window().take_snapshot().unwrap();
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            image::save_buffer(
                Path::new(&dir).join(format!("theme-dropdown-{modern}.png")),
                snap.as_bytes(),
                snap.width(),
                snap.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let applied = Rc::new(std::cell::RefCell::new(Vec::new()));
        let observed = applied.clone();
        ui.on_theme_apply(move |_, _, audio, id, _, remove| {
            observed
                .borrow_mut()
                .push((audio.to_string(), id.to_string(), remove))
        });
        click_favorite(&ui, "Add to Door mechanisms");
        assert_eq!(
            &*applied.borrow(),
            &[("7".to_string(), "door".to_string(), false)]
        );
        ui.set_theme_stage(0);
        click_favorite(&ui, "Favorite label: wind.wav");
        assert_eq!(ui.get_theme_stage(), 1);
        assert_eq!(&*events.borrow(), &["7", "8"]);
        click_favorite(&ui, "Remove from Default");
        assert_eq!(applied.borrow()[1], ("8".into(), "default".into(), true));
        ui.set_theme_stage(0);
        click_favorite(&ui, "Add all");
        assert_eq!(ui.get_theme_stage(), 1);
        click_favorite(&ui, "Add to Default");
        assert_eq!(applied.borrow()[2], ("".into(), "default".into(), false));
        ui.set_theme_stage(0);
        // A right-click on the star must bypass the row's ordinary file menu.
        let star = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &ui,
            "Favorite label: door.wav",
        )
        .next()
        .unwrap();
        star.mock_single_click(slint::platform::PointerEventButton::Right);
        assert_eq!(ui.get_theme_stage(), 1);
        assert_eq!(events.borrow().last().unwrap(), "7");
        click_favorite(&ui, "Create label and add");
        assert_eq!(ui.get_theme_stage(), 2);
        click_favorite(&ui, "Cancel label action");
        assert_eq!(ui.get_theme_stage(), 0);
        // A server snapshot without the extension used to disable Add all
        // and silently toggle a star. Opening either picker must never write.
        ui.set_remote_mode(true);
        ui.set_themes_supported(false);
        ui.set_legacy_favorites(true);
        ui.set_theme_load_error("Sync required".into());
        let edits = Rc::new(Cell::new(0));
        let changes = edits.clone();
        ui.on_file_action_requested(move |_, _| changes.set(changes.get() + 1));
        let changes = edits.clone();
        ui.on_favorite_set_requested(move |_, _| changes.set(changes.get() + 1));
        click_favorite(&ui, "Favorite label: door.wav");
        assert_eq!(ui.get_theme_stage(), 1);
        assert_eq!(edits.get(), 0);
        ui.set_theme_stage(0);
        click_favorite(&ui, "Add all");
        assert_eq!(ui.get_theme_stage(), 1);
        let reads = events.borrow().len();
        click_favorite(&ui, "Retry");
        assert_eq!(events.borrow().len(), reads + 1);
        assert_eq!(edits.get(), 0);
        ui.set_themes_supported(true);
        ui.window().take_snapshot().unwrap();
        click_favorite(&ui, "Create label and add");
        assert_eq!(ui.get_theme_stage(), 2);
        click_favorite(&ui, "Cancel label action");
        ui.set_chinese(true);
        ui.window().set_size(slint::LogicalSize::new(1080.0, 700.0));
        ui.set_theme_preview("将 7,273 条音效加入「雨夜街道」".into());
        ui.set_theme_preview_detail("匹配音效 7,359 条  ·  已在标签中 86 条".into());
        ui.set_theme_stage(6);
        let snap = ui.window().take_snapshot().unwrap();
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            image::save_buffer(
                Path::new(&dir).join(format!("theme-confirm-{modern}.png")),
                snap.as_bytes(),
                snap.width(),
                snap.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        click_favorite(&ui, "取消收藏标签操作");
        assert_eq!(ui.get_theme_stage(), 0);
        assert_eq!(applied.borrow().len(), 3);
        ui.hide().unwrap();
    }
}

fn click_favorite(ui: &AppWindow, label: &str) {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    use slint::platform::PointerEventButton;
    let buttons = ElementHandle::find_by_accessible_label(ui, label)
        .filter(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .filter(|element| element.size().width > 0.0 && element.size().height > 0.0)
        .collect::<Vec<_>>();
    assert!(!buttons.is_empty(), "missing favorite control {label}");
    for button in buttons {
        button.mock_single_click(PointerEventButton::Left);
    }
}

#[test]
fn favorite_toggle_persists_without_saving_tags_and_the_filter_is_folder_local() {
    i_slint_backend_testing::init_no_event_loop();
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("library");
    for (folder, file) in [
        ("doors", "door.wav"),
        ("doors", "creak.wav"),
        ("wind", "gust.wav"),
    ] {
        let directory = library.join(folder);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(file), tiny_wav()).unwrap();
    }
    let config = AppConfig::load_in(root.path().join("preferences")).unwrap();
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    ScanService::new(provider.clone())
        .scan(
            &library,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider.clone(), engine.handle(), config, playback);
    let files = provider
        .search(&SearchRequest {
            scope: SearchScope::All,
            ..Default::default()
        })
        .unwrap()
        .results;
    let by_name = |name: &str| {
        files
            .iter()
            .find(|file| file.filename == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .clone()
    };
    let door = by_name("door.wav");
    let creak = by_name("creak.wav");
    let gust = by_name("gust.wav");
    let doors = door.folder_id.expect("door folder");
    let wind = gust.folder_id.expect("wind folder");
    assert_eq!(creak.folder_id, Some(doors));
    assert_ne!(doors, wind);
    ui.set_selected_id(door.id.to_string().into());
    ui.set_edit_tags("draft-tag".into());
    ui.set_edit_notes("draft-note".into());
    ui.set_metadata_dirty(true);
    controller.capture_metadata(&ui);
    controller.set_favorite(door.id, true);
    controller.set_favorite(gust.id, true);
    let sequence = controller.metadata.lock().unwrap().sequence;
    assert!(controller.wait_metadata(sequence, true).is_ok());
    let saved = provider.get_audio(door.id).unwrap();
    assert!(saved.favorite);
    assert!(saved.tags.is_empty(), "favorite must not submit tag drafts");
    assert!(
        saved.notes.is_empty(),
        "favorite must not submit note drafts"
    );
    assert!(provider.get_audio(gust.id).unwrap().favorite);
    assert!(!provider.get_audio(creak.id).unwrap().favorite);
    let favorites_in = |folder: i64| {
        let mut names = provider
            .search(&SearchRequest {
                folder_id: Some(folder),
                scope: SearchScope::All,
                filters: SearchFilters {
                    favorites_only: true,
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap()
            .results
            .into_iter()
            .map(|file| file.filename.clone())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(favorites_in(doors), vec!["door.wav".to_string()]);
    assert_eq!(favorites_in(wind), vec!["gust.wav".to_string()]);
    controller.set_favorite(door.id, false);
    let sequence = controller.metadata.lock().unwrap().sequence;
    assert!(controller.wait_metadata(sequence, true).is_ok());
    assert!(favorites_in(doors).is_empty());
    controller.shutdown();
}

#[test]
fn favorite_survives_new_controller_on_same_sqlite_without_tag_or_note_drafts() {
    i_slint_backend_testing::init_no_event_loop();
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("library");
    for (folder, file) in [
        ("doors", "door.wav"),
        ("doors", "creak.wav"),
        ("wind", "gust.wav"),
    ] {
        let directory = library.join(folder);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(file), tiny_wav()).unwrap();
    }
    let preferences = root.path().join("preferences");
    let config = AppConfig::load_in(preferences.clone()).unwrap();
    let database = config.paths.database.clone();
    let provider = Arc::new(SqliteProvider::open(&database).unwrap());
    ScanService::new(provider.clone())
        .scan(
            &library,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(
        &ui,
        provider.clone(),
        engine.handle(),
        config,
        playback.clone(),
    );
    let files = provider
        .search(&SearchRequest {
            scope: SearchScope::All,
            ..Default::default()
        })
        .unwrap()
        .results;
    let door = files
        .iter()
        .find(|file| file.filename == "door.wav")
        .expect("missing door.wav")
        .clone();
    ui.set_selected_id(door.id.to_string().into());
    ui.set_edit_tags("draft-tag".into());
    ui.set_edit_notes("draft-note".into());
    ui.set_metadata_dirty(true);
    controller.capture_metadata(&ui);
    controller.set_favorite(door.id, true);
    let sequence = controller.metadata.lock().unwrap().sequence;
    assert!(controller.wait_metadata(sequence, true).is_ok());
    controller.shutdown();
    drop(controller);
    drop(provider);
    drop(engine);
    drop(ui);

    let config = AppConfig::load_in(preferences.clone()).unwrap();
    let provider = Arc::new(SqliteProvider::open(&database).unwrap());
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider.clone(), engine.handle(), config, playback);
    let saved = provider.get_audio(door.id).unwrap();
    assert!(
        saved.favorite,
        "favorite must remain after a new Controller reopens the same SQLite file"
    );
    assert!(
        saved.tags.is_empty(),
        "unsaved tag drafts must still be absent after reopen"
    );
    assert!(
        saved.notes.is_empty(),
        "unsaved note drafts must still be absent after reopen"
    );
    controller.shutdown();
}

#[test]
fn favorites_only_stays_on_after_select_folder_id_and_scopes_to_that_folder() {
    i_slint_backend_testing::init_no_event_loop();
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("library");
    for (folder, file) in [
        ("doors", "door.wav"),
        ("doors", "creak.wav"),
        ("wind", "gust.wav"),
    ] {
        let directory = library.join(folder);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(file), tiny_wav()).unwrap();
    }
    let config = AppConfig::load_in(root.path().join("preferences")).unwrap();
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    ScanService::new(provider.clone())
        .scan(
            &library,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider.clone(), engine.handle(), config, playback);
    let files = provider
        .search(&SearchRequest {
            scope: SearchScope::All,
            ..Default::default()
        })
        .unwrap()
        .results;
    let by_name = |name: &str| {
        files
            .iter()
            .find(|file| file.filename == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .clone()
    };
    let door = by_name("door.wav");
    let creak = by_name("creak.wav");
    let gust = by_name("gust.wav");
    let doors = door.folder_id.expect("door folder");
    let wind = gust.folder_id.expect("wind folder");
    assert_eq!(creak.folder_id, Some(doors));
    assert_ne!(doors, wind);
    controller.set_favorite(door.id, true);
    controller.set_favorite(gust.id, true);
    let sequence = controller.metadata.lock().unwrap().sequence;
    assert!(controller.wait_metadata(sequence, true).is_ok());

    ui.set_favorites_only(true);
    controller.navigate_index(SidebarIndex::Folder(doors));
    assert!(
        ui.get_favorites_only(),
        "select_folder_id must not clear the current-folder favorites filter"
    );
    assert_eq!(controller.tree.lock().unwrap().selected, Some(doors));
    assert_eq!(controller.request.lock().unwrap().folder_id, Some(doors));
    let favorites_in = |folder: i64| {
        let mut names = provider
            .search(&SearchRequest {
                folder_id: Some(folder),
                scope: SearchScope::All,
                filters: SearchFilters {
                    favorites_only: ui.get_favorites_only(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap()
            .results
            .into_iter()
            .map(|file| file.filename.clone())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(favorites_in(doors), vec!["door.wav".to_string()]);
    assert!(
        !favorites_in(doors).contains(&"creak.wav".to_string())
            && !favorites_in(doors).contains(&"gust.wav".to_string())
    );

    controller.navigate_index(SidebarIndex::Folder(wind));
    assert!(
        ui.get_favorites_only(),
        "changing folder must keep favorites_only until the user resets filters"
    );
    assert_eq!(controller.tree.lock().unwrap().selected, Some(wind));
    assert_eq!(controller.request.lock().unwrap().folder_id, Some(wind));
    assert_eq!(favorites_in(wind), vec!["gust.wav".to_string()]);
    assert!(!favorites_in(wind).contains(&"door.wav".to_string()));
    controller.shutdown();
}

#[test]
fn favorite_survives_child_process_reopen_of_same_sqlite() {
    if let Ok(database) = std::env::var("AUDIOLIB_ACCEPT_RESTART_DB") {
        let id: i64 = std::env::var("AUDIOLIB_ACCEPT_RESTART_ID")
            .expect("AUDIOLIB_ACCEPT_RESTART_ID")
            .parse()
            .expect("audio id");
        let provider = SqliteProvider::open(std::path::Path::new(&database)).unwrap();
        let saved = provider.get_audio(id).unwrap();
        assert!(
            saved.favorite,
            "favorite must remain when a new process reopens the same SQLite file"
        );
        assert!(
            saved.tags.is_empty(),
            "unsaved tag drafts must still be absent in the child process"
        );
        assert!(
            saved.notes.is_empty(),
            "unsaved note drafts must still be absent in the child process"
        );
        return;
    }

    i_slint_backend_testing::init_no_event_loop();
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("library");
    for (folder, file) in [
        ("doors", "door.wav"),
        ("doors", "creak.wav"),
        ("wind", "gust.wav"),
    ] {
        let directory = library.join(folder);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(file), tiny_wav()).unwrap();
    }
    let preferences = root.path().join("preferences");
    let config = AppConfig::load_in(preferences.clone()).unwrap();
    let database = config.paths.database.clone();
    let provider = Arc::new(SqliteProvider::open(&database).unwrap());
    ScanService::new(provider.clone())
        .scan(
            &library,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(
        &ui,
        provider.clone(),
        engine.handle(),
        config,
        playback.clone(),
    );
    let files = provider
        .search(&SearchRequest {
            scope: SearchScope::All,
            ..Default::default()
        })
        .unwrap()
        .results;
    let door = files
        .iter()
        .find(|file| file.filename == "door.wav")
        .expect("missing door.wav")
        .clone();
    ui.set_selected_id(door.id.to_string().into());
    ui.set_edit_tags("draft-tag".into());
    ui.set_edit_notes("draft-note".into());
    ui.set_metadata_dirty(true);
    controller.capture_metadata(&ui);
    controller.set_favorite(door.id, true);
    let sequence = controller.metadata.lock().unwrap().sequence;
    assert!(controller.wait_metadata(sequence, true).is_ok());
    controller.shutdown();
    drop(controller);
    drop(provider);
    drop(engine);
    drop(ui);

    let exe = std::env::current_exe().expect("test executable");
    let output = std::process::Command::new(&exe)
        .arg("favorite_survives_child_process_reopen_of_same_sqlite")
        .arg("--exact")
        .arg("--nocapture")
        .env("AUDIOLIB_ACCEPT_RESTART_DB", &database)
        .env("AUDIOLIB_ACCEPT_RESTART_ID", door.id.to_string())
        .output()
        .expect("spawn child process to reopen SQLite");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "child process failed to reopen SQLite and confirm favorite persistence\nstatus={:?}\nstdout={stdout}\nstderr={stderr}",
        output.status
    );
}
