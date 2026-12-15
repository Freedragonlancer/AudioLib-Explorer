// app/audiolib-desktop/src/sidebar_section_tests.rs
//! Sidebar page switching, library display, and list layout regressions.
use crate::{AlbumRow, AppWindow, FolderRow};
use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
use slint::{
    ComponentHandle, Model, ModelRc, VecModel, platform::PointerEventButton, platform::WindowEvent,
};
use std::time::Duration;

#[test]
fn cover_only_mode_shows_library_name_when_cover_is_missing() {
    i_slint_backend_testing::init_no_event_loop();
    for modern in [false, true] {
        let ui = window(true, 1440.0, 900.0, 1.0);
        ui.global::<crate::Theme>().set_modern_style(modern);
        ui.set_library_sidebar_page(2);
        ui.set_album_show_name(false);
        ui.set_album_show_count(false);
        settle();
        let name_id = "LibraryListRow::library-name";
        let fallback = ElementHandle::find_by_element_id(&ui, name_id)
            .next()
            .expect("missing cover displays its library name");
        assert_eq!(
            fallback.accessible_label().as_deref(),
            Some("Fixture library")
        );

        let mut row = ui.get_albums().row_data(0).unwrap();
        row.cover =
            slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(8, 8));
        ui.set_albums(ModelRc::new(VecModel::from(vec![row])));
        settle();
        assert!(
            ElementHandle::find_by_element_id(&ui, name_id)
                .next()
                .is_none()
        );
        ui.hide().unwrap();
    }
}

#[test]
fn library_display_menu_toggles_fields_without_moving_the_library_view() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for modern in [false, true] {
        let ui = window(true, 1440.0, 900.0, 1.0);
        ui.global::<crate::Theme>().set_modern_style(modern);
        ui.set_library_sidebar_page(2);
        settle();
        let button = labelled(&ui, "选择音效库显示内容");
        let before = button.absolute_position();
        save_sidebar_snapshot(
            &ui,
            if modern {
                "library-header-studio.png"
            } else {
                "library-header-classic.png"
            },
        );
        click(&ui, &button);
        let small = ElementHandle::find_by_element_id(&ui, "LibraryListRow::thumbnail")
            .next()
            .unwrap()
            .size()
            .width;
        labelled(&ui, "大封面").invoke_accessible_default_action();
        settle();
        assert!(ui.get_album_large_cover());
        let large = ElementHandle::find_by_element_id(&ui, "LibraryListRow::thumbnail")
            .next()
            .unwrap()
            .size()
            .width;
        assert!(large >= small * 2.0);
        let requests = std::rc::Rc::new(std::cell::Cell::new(0));
        let clicked = requests.clone();
        ui.on_library_covers_requested(move || clicked.set(clicked.get() + 1));
        labelled(&ui, "后台载入封面").invoke_accessible_default_action();
        assert_eq!(requests.get(), 1);
        save_sidebar_snapshot(
            &ui,
            if modern {
                "large-cover-menu-studio.png"
            } else {
                "large-cover-menu-default.png"
            },
        );
        let count = labelled(&ui, "匹配数量");
        count.invoke_accessible_default_action();
        settle();
        assert!(!ui.get_album_show_count());
        let name = labelled(&ui, "厂牌名字");
        name.invoke_accessible_default_action();
        settle();
        assert!(!ui.get_album_show_name());
        assert!(ui.get_album_show_cover());
        assert_eq!(button.absolute_position(), before);
        ui.hide().unwrap();
    }
}

#[test]
fn library_row_keeps_the_thumbnail_name_and_count_on_one_line() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for modern in [false, true] {
        let ui = window(true, 1080.0, 700.0, 1.0);
        let theme = if modern {
            audiolib_core::config::STUDIO_THEME
        } else {
            audiolib_core::config::DEFAULT_THEME
        };
        crate::theme::apply_theme(&ui, theme);
        let mut albums = vec![ui.get_albums().row_data(0).unwrap()];
        for (id, name, count) in [
            ("72", "Concert Audiences", "4691"),
            ("73", "Metal Construction Kit", "4896"),
        ] {
            albums.push(AlbumRow {
                id: id.into(),
                name: name.into(),
                count: count.into(),
                ..Default::default()
            });
        }
        let cover = image::RgbaImage::from_fn(48, 48, |x, y| {
            if x + y > 52 {
                image::Rgba([84, 117, 116, 255])
            } else {
                image::Rgba([44, 60, 64, 255])
            }
        });
        albums[0].cover = slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
            cover.as_raw(),
            48,
            48,
        ));
        ui.set_albums(ModelRc::new(VecModel::from(albums)));
        ui.set_library_sidebar_page(2);
        settle();
        let item = |id| ElementHandle::find_by_element_id(&ui, id).next().unwrap();
        let cover = item("LibraryListRow::thumbnail");
        let name = item("LibraryListRow::library-name");
        let count = item("LibraryListRow::match-count");
        assert!(cover.size().width <= 32.0);
        assert_eq!(item("LibraryListRow::cover-image").size(), cover.size());
        assert!(cover.absolute_position().x + cover.size().width <= name.absolute_position().x);
        assert!(
            name.absolute_position().x + name.size().width <= count.absolute_position().x + 1.0
        );
        near(midpoint(&cover).y, midpoint(&name).y);
        near(midpoint(&name).y, midpoint(&count).y);
        assert_eq!(count.accessible_label().as_deref(), Some("120"));
        save_sidebar_snapshot(
            &ui,
            if modern {
                "list-studio.png"
            } else {
                "list-classic.png"
            },
        );
        ui.set_album_large_cover(true);
        settle();
        let large = item("LibraryListRow::thumbnail");
        let title = item("LibraryListRow::large-library-name");
        let matches = item("LibraryListRow::large-match-count");
        assert!(large.size().width >= 64.0);
        assert_eq!(large.size(), item("LibraryListRow::cover-image").size());
        assert!(large.absolute_position().x + large.size().width <= title.absolute_position().x);
        assert!(
            title.absolute_position().y + title.size().height
                <= matches.absolute_position().y + 1.0
        );
        save_sidebar_snapshot(
            &ui,
            if modern {
                "large-covers-studio.png"
            } else {
                "large-covers-default.png"
            },
        );
        let left = cover.absolute_position().x;
        ui.set_album_show_cover(false);
        settle();
        near(
            item("LibraryListRow::library-name").absolute_position().x,
            left,
        );
        ui.set_album_show_name(false);
        settle();
        assert!(
            ElementHandle::find_by_element_id(&ui, "LibraryListRow::library-name")
                .next()
                .is_none()
        );
        assert_eq!(
            item("LibraryListRow::match-count")
                .accessible_label()
                .as_deref(),
            Some("120")
        );
        ui.hide().unwrap();
    }
}

#[test]
fn selected_library_row_stays_clear_of_the_hovered_scrollbar() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for (theme, list_id, layout) in [
        (
            audiolib_core::config::DEFAULT_THEME,
            "AppWindow::album-list",
            "classic",
        ),
        (
            audiolib_core::config::STUDIO_THEME,
            "AppWindow::studio-album-list",
            "studio",
        ),
    ] {
        for scale in [1.0, 1.5] {
            let ui = window(true, 1080.0 * scale, 700.0 * scale, scale);
            crate::theme::apply_theme(&ui, theme);
            ui.set_library_sidebar_page(2);
            ui.set_albums(ModelRc::new(VecModel::from(
                (0..48)
                    .map(|index| AlbumRow {
                        id: index.to_string().into(),
                        name: format!("Fixture library {index}").into(),
                        count: "120".into(),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            )));
            let weak = ui.as_weak();
            ui.on_album_selected(move |id| weak.unwrap().set_album_filter_id(id));
            settle();

            let list = ElementHandle::find_by_element_id(&ui, list_id)
                .next()
                .expect("library list");
            let track = list
                .query_descendants()
                .match_id("ScrollView::vertical-bar")
                .find_first()
                .expect("overflowing library list scrollbar");
            let selected_label = "Fixture library 1 (120)";
            let selected = labelled(&ui, selected_label);
            click(&ui, &selected);
            assert_eq!(ui.get_album_filter_id().as_str(), "1");

            let position = slint::LogicalPosition::new(midpoint(&track).x, midpoint(&selected).y);
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
            near(selected.absolute_position().x, list.absolute_position().x);
            assert!(
                selected.absolute_position().x + selected.size().width
                    < track.absolute_position().x,
                "{layout} at {scale}×: selected row overlaps the hovered scrollbar"
            );
            save_sidebar_snapshot(&ui, &format!("library-scrollbar-{layout}-x{scale}.png"));

            let before = selected.absolute_position().y;
            pointer(&ui, position, true);
            move_vertical(&ui, position, 20.0 * scale);
            pointer(&ui, offset(position, 20.0 * scale), false);
            let after = ElementHandle::find_by_accessible_label(&ui, selected_label).next();
            assert!(
                after.is_none_or(|row| row.absolute_position().y < before),
                "{layout} at {scale}×: scrollbar drag"
            );
            assert_eq!(ui.get_album_filter_id().as_str(), "1");
            ui.hide().unwrap();
        }
    }
}

#[test]
fn selected_folder_row_stays_clear_of_the_hovered_scrollbar() {
    use audiolib_core::config::{DEFAULT_2_THEME, STUDIO_THEME};

    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for (theme, list_id) in [
        (DEFAULT_2_THEME, "AppWindow::folder-list"),
        (STUDIO_THEME, "AppWindow::studio-folder-list"),
    ] {
        for scale in [1.0, 2.0] {
            let ui = window(true, 1080.0 * scale, 700.0 * scale, scale);
            crate::theme::apply_theme(&ui, theme);
            ui.set_folders(ModelRc::new(VecModel::from(
                (0..48)
                    .map(|index| {
                        let name = if index == 1 {
                            "1_Pro Sound Effect".to_owned()
                        } else {
                            format!("Fixture folder {index}")
                        };
                        FolderRow {
                            path: format!("C:/Fixture/{name}").into(),
                            name: name.into(),
                            count: if index == 1 { "2513" } else { "120" }.into(),
                            has_children: index == 1,
                            ..Default::default()
                        }
                    })
                    .collect::<Vec<_>>(),
            )));
            let weak = ui.as_weak();
            ui.on_folder_requested(move |index| weak.unwrap().set_selected_folder(index));
            // The Studio layout restores its scroll position across two timer turns.
            for _ in 0..3 {
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
            }

            click(&ui, &labelled(&ui, "2513"));
            assert_eq!(ui.get_selected_folder(), 1);
            let selected = labelled(&ui, "文件夹：1_Pro Sound Effect");
            let list = ElementHandle::find_by_element_id(&ui, list_id)
                .next()
                .expect("folder list");
            let track = list
                .query_descendants()
                .match_id("ScrollView::vertical-bar")
                .find_first()
                .expect("overflowing folder list scrollbar");
            let position = slint::LogicalPosition::new(midpoint(&track).x, midpoint(&selected).y);
            ui.window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));

            near(selected.absolute_position().x, list.absolute_position().x);
            assert!(
                selected.absolute_position().x + selected.size().width
                    < track.absolute_position().x,
                "{theme} at {scale}×: selected folder overlaps the hovered scrollbar"
            );
            save_sidebar_snapshot(&ui, &format!("folder-scrollbar-{theme}-x{scale}.png"));

            let before = ui.get_task_folder_scroll_y();
            pointer(&ui, position, true);
            move_vertical(&ui, position, 20.0 * scale);
            pointer(&ui, offset(position, 20.0 * scale), false);
            assert!(
                ui.get_task_folder_scroll_y() < before,
                "{theme} at {scale}×: scrollbar drag must scroll the folder list"
            );
            assert_eq!(ui.get_selected_folder(), 1);
            ui.hide().unwrap();
        }
    }
}

#[test]
fn top_level_library_page_shows_only_library_rows() {
    i_slint_backend_testing::init_no_event_loop();
    for modern in [false, true] {
        let ui = window(true, 1440.0, 900.0, 1.0);
        ui.global::<crate::Theme>().set_modern_style(modern);
        settle();
        assert_eq!(ui.get_library_sidebar_page(), 0);
        assert!(sidebar_list(&ui, false).is_some());
        assert!(sidebar_list(&ui, true).is_none());

        let tab_id = if modern {
            "AppWindow::studio-library-page-tab"
        } else {
            "AppWindow::library-page-tab"
        };
        ElementHandle::find_by_element_id(&ui, tab_id)
            .next()
            .expect("library page tab")
            .invoke_accessible_default_action();
        settle();
        assert_eq!(ui.get_library_sidebar_page(), 2);
        assert!(sidebar_list(&ui, false).is_none());
        assert!(sidebar_list(&ui, true).is_some());
        assert!(labelled(&ui, "Fixture library (120)").size().height > 0.0);

        ui.set_library_sidebar_page(1);
        settle();
        assert!(sidebar_list(&ui, false).is_none());
        assert!(sidebar_list(&ui, true).is_none());
        ui.set_library_sidebar_page(0);
        settle();
        assert!(sidebar_list(&ui, false).is_some());
        assert!(sidebar_list(&ui, true).is_none());
        ui.hide().unwrap();
    }
}

#[test]
fn switching_pages_retains_folder_and_library_selection() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window(true, 1440.0, 900.0, 1.0);
    ui.set_selected_folder(0);
    ui.set_selected_folder_path("C:/Fixture/Folder".into());
    ui.set_album_filter_id("71".into());
    ui.set_library_sidebar_page(2);
    settle();
    ui.set_library_sidebar_page(0);
    settle();
    assert_eq!(ui.get_selected_folder(), 0);
    assert_eq!(ui.get_selected_folder_path().as_str(), "C:/Fixture/Folder");
    assert_eq!(ui.get_album_filter_id().as_str(), "71");
    ui.hide().unwrap();
}

#[test]
fn folder_count_progress_is_only_shown_on_the_folders_page_while_pending() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for theme in [
        audiolib_core::config::DEFAULT_THEME,
        audiolib_core::config::STUDIO_THEME,
    ] {
        let ui = window(false, 1080.0, 700.0, 1.0);
        crate::theme::apply_theme(&ui, theme);
        ui.set_sidebar_preferred_width(170.0);
        settle();

        let progress = || ElementHandle::find_by_accessible_label(&ui, "Updating…").next();
        assert!(progress().is_none());
        let initial = sidebar_list(&ui, false).unwrap();
        let top = initial.absolute_position().y;
        let height = initial.size().height;

        ui.set_folder_counts_pending(true);
        settle();
        let indicator = progress().expect("pending folder counts indicator");
        let folders = sidebar_list(&ui, false).expect("folder list");
        let origin = indicator.absolute_position();
        let folder_origin = folders.absolute_position();
        near(folder_origin.y, top);
        near(folders.size().height, height);
        save_sidebar_snapshot(&ui, &format!("updating-{theme}.png"));
        assert!(origin.x >= folder_origin.x - 0.6);
        assert!(origin.x + indicator.size().width <= folder_origin.x + folders.size().width + 0.6);
        assert!(origin.y + indicator.size().height <= folder_origin.y + 0.6);

        for page in [2, 1] {
            ui.set_library_sidebar_page(page);
            settle();
            assert!(progress().is_none());
        }
        ui.set_library_sidebar_page(0);
        settle();
        assert!(progress().is_some());

        ui.set_folder_counts_pending(false);
        settle();
        assert!(progress().is_none());
        let settled = sidebar_list(&ui, false).unwrap();
        near(settled.absolute_position().y, top);
        near(settled.size().height, height);
        ui.hide().unwrap();
    }
}

#[test]
fn studio_playback_history_label_fits_a_narrow_sidebar_in_both_languages() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    for (chinese, label, screenshot) in [
        (
            false,
            "Recent playback",
            "studio-playback-history-narrow-en.png",
        ),
        (true, "最近使用", "studio-playback-history-narrow-cn.png"),
    ] {
        let ui = window(chinese, 1280.0, 840.0, 1.0);
        crate::theme::apply_theme(&ui, audiolib_core::config::STUDIO_THEME);
        ui.global::<crate::Theme>().set_ui_font_px(24);
        ui.set_sidebar_preferred_width(320.0);
        settle();
        let one_line_height = labelled(&ui, label).size().height;

        ui.set_sidebar_preferred_width(198.0);
        settle();
        let sidebar = ElementHandle::find_by_element_id(&ui, "AppWindow::studio-library-sidebar")
            .next()
            .expect("Studio sidebar");
        near(sidebar.size().width, 198.0);
        let button = labelled(&ui, label);
        let caption = button
            .query_descendants()
            .match_id("StudioAction::action-caption")
            .find_first()
            .expect("playback history caption");
        let origin = button.absolute_position();
        let caption_origin = caption.absolute_position();
        assert!(caption.size().width > 0.0 && caption_origin.x >= origin.x);
        assert!(caption_origin.x + caption.size().width <= origin.x + button.size().width + 0.6);
        if chinese {
            near(button.size().height, one_line_height);
        } else {
            assert!(
                button.size().height > one_line_height,
                "the narrow English label should wrap and grow the history row"
            );
        }

        save_sidebar_snapshot(&ui, screenshot);
        click(&ui, &button);
        assert!(ui.get_library_visible());
        assert_eq!(ui.get_history_kind(), 1);
        ui.hide().unwrap();
    }
}

fn window(chinese: bool, width: f32, height: f32, scale: f32) -> AppWindow {
    let ui = AppWindow::new().unwrap();
    ui.global::<crate::Theme>().set_ui_scale(scale);
    ui.set_chinese(chinese);
    ui.window().set_size(slint::LogicalSize::new(width, height));
    ui.set_folders(ModelRc::new(VecModel::from(vec![FolderRow {
        name: "Fixture folder".into(),
        path: "C:/Fixture/Folder".into(),
        count: "120".into(),
        ..Default::default()
    }])));
    ui.set_albums(ModelRc::new(VecModel::from(vec![AlbumRow {
        id: "71".into(),
        name: "Fixture library".into(),
        count: "120".into(),
        ..Default::default()
    }])));
    ui.show().unwrap();
    settle();
    ui
}

fn save_sidebar_snapshot(ui: &AppWindow, name: &str) {
    if let Some(directory) = std::env::var_os("AUDIOLIB_SIDEBAR_SNAPSHOT_DIR") {
        let directory = std::path::Path::new(&directory);
        std::fs::create_dir_all(directory).unwrap();
        let pixels = ui.window().take_snapshot().unwrap();
        image::save_buffer(
            directory.join(name),
            pixels.as_bytes(),
            pixels.width(),
            pixels.height(),
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn labelled(ui: &AppWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .unwrap_or_else(|| panic!("Missing accessible element: {label}"))
}

fn sidebar_list(ui: &AppWindow, libraries: bool) -> Option<ElementHandle> {
    let modern = ui.global::<crate::Theme>().get_modern_style();
    let id = match (modern, libraries) {
        (false, false) => "AppWindow::folder-list",
        (false, true) => "AppWindow::album-list",
        (true, false) => "AppWindow::studio-folder-list",
        (true, true) => "AppWindow::studio-album-list",
    };
    ElementHandle::find_by_element_id(ui, id).next()
}
fn midpoint(element: &ElementHandle) -> slint::LogicalPosition {
    let origin = element.absolute_position();
    let size = element.size();
    slint::LogicalPosition::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
}

fn offset(start: slint::LogicalPosition, delta: f32) -> slint::LogicalPosition {
    slint::LogicalPosition::new(start.x, start.y + delta)
}

fn click(ui: &AppWindow, element: &ElementHandle) {
    let point = midpoint(element);
    pointer(ui, point, true);
    pointer(ui, point, false);
}

fn pointer(ui: &AppWindow, position: slint::LogicalPosition, pressed: bool) {
    if pressed {
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
    } else {
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    }
    settle();
}

fn move_vertical(ui: &AppWindow, start: slint::LogicalPosition, delta: f32) {
    ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: offset(start, delta),
    });
    settle();
}

fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 0.6,
        "Expected {expected}, got {actual}"
    );
}
