// app/audiolib-desktop/src/ui_review_tests.rs
//! Interaction regressions for the client review; all data belongs to the test backend.
use crate::ui_tests::{click_label, send_keys};
use crate::{AppWindow, AudioRow, FolderRow, SourceRow};
use slint::{
    ComponentHandle, ModelRc, VecModel,
    platform::{Key, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn window() -> AppWindow {
    let ui = AppWindow::new().unwrap();
    ui.window()
        .set_size(slint::LogicalSize::new(1440.0, 1000.0));
    ui.set_query("background query".into());
    ui.show().unwrap();
    ui
}

#[test]
fn result_playback_shortcuts_fire_on_first_press_without_key_repeat() {
    i_slint_backend_testing::init_no_event_loop();
    for theme in audiolib_core::config::THEME_IDS {
        for chinese in [false, true] {
            let ui = window();
            crate::theme::apply_theme(&ui, theme);
            ui.set_chinese(chinese);
            ui.set_rows(ModelRc::new(VecModel::from(vec![AudioRow {
                id: "1".into(),
                name: "Keyboard audition fixture.wav".into(),
                ..Default::default()
            }])));
            ui.set_selected_row(0);
            ui.set_audio_ready(true);
            ui.set_audition_play_on_single_click(true);
            let activations = Rc::new(RefCell::new(Vec::new()));
            let observed = activations.clone();
            ui.on_play_requested(move || observed.borrow_mut().push("play"));
            let observed = activations.clone();
            ui.on_audition_requested(move |_| observed.borrow_mut().push("audition"));
            click_label(&ui, "Keyboard audition fixture.wav");
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
            for (key, action) in [
                (slint::SharedString::from(" "), "play"),
                (Key::Return.into(), "audition"),
            ] {
                let before = activations.borrow().len();
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                assert_eq!(
                    activations.borrow().len(),
                    before + 1,
                    "{theme}: immediate {action}"
                );
                assert_eq!(activations.borrow().last(), Some(&action));
                for _ in 0..4 {
                    ui.window()
                        .dispatch_event(WindowEvent::KeyPressRepeated { text: key.clone() });
                    // A duplicate non-repeat key-down must also remain one gesture.
                    ui.window()
                        .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                }
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: "q".into() });
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                assert_eq!(
                    activations.borrow().len(),
                    before + 1,
                    "{theme}: held {action}"
                );
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: key.clone() });
                assert_eq!(
                    activations.borrow().len(),
                    before + 1,
                    "release adds no second action"
                );
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                assert_eq!(activations.borrow().len(), before + 2);

                // A lost release while focus belongs elsewhere cannot leave the
                // next fresh shortcut stuck or turn an OS repeat into a press.
                click_label(
                    &ui,
                    if chinese {
                        "搜索关键词"
                    } else {
                        "Search keywords"
                    },
                );
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
                click_label(&ui, "Keyboard audition fixture.wav");
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressRepeated { text: key.clone() });
                assert_eq!(activations.borrow().len(), before + 2);
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: key.clone() });
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                assert_eq!(
                    activations.borrow().len(),
                    before + 3,
                    "{theme}: focus recovery"
                );

                ui.set_library_busy(true);
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: key.clone() });
                ui.set_library_busy(false);
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
                click_label(&ui, "Keyboard audition fixture.wav");
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressRepeated { text: key.clone() });
                assert_eq!(activations.borrow().len(), before + 3);
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: key.clone() });
                ui.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
                assert_eq!(
                    activations.borrow().len(),
                    before + 4,
                    "{theme}: disabled recovery"
                );
                ui.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: key });
            }
            let steps = Rc::new(RefCell::new(0));
            let observed = steps.clone();
            ui.on_selection_step_requested(move |_| *observed.borrow_mut() += 1);
            ui.window().dispatch_event(WindowEvent::KeyPressed {
                text: Key::DownArrow.into(),
            });
            for _ in 0..3 {
                ui.window().dispatch_event(WindowEvent::KeyPressRepeated {
                    text: Key::DownArrow.into(),
                });
            }
            ui.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::DownArrow.into(),
            });
            assert_eq!(*steps.borrow(), 4, "navigation keeps native key repeat");
            ui.hide().unwrap();
        }
    }
}

#[test]
fn update_consent_blocks_background_keys_and_disables_install_while_downloading() {
    i_slint_backend_testing::init_no_event_loop();
    for chinese in [false, true] {
        let ui = window();
        ui.set_chinese(chinese);
        ui.set_update_available(true);
        ui.set_update_visible(true);
        let installs = Rc::new(RefCell::new(0));
        let observed = installs.clone();
        ui.on_update_install_requested(move || *observed.borrow_mut() += 1);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(5));
        send_keys(&ui, &["z".into()]);
        assert_eq!(ui.get_query(), "background query");
        let label = if chinese {
            "下载、安装并重启"
        } else {
            "Download, install & restart"
        };
        ui.set_update_busy(true);
        click_label(&ui, label);
        assert_eq!(*installs.borrow(), 0);
        ui.set_update_busy(false);
        ui.set_update_enabled(false);
        click_label(&ui, label);
        assert_eq!(*installs.borrow(), 0);
        ui.set_update_enabled(true);
        click_label(&ui, label);
        assert_eq!(*installs.borrow(), 1);
        send_keys(&ui, &[Key::Escape.into()]);
        assert!(!ui.get_update_visible());
        assert_eq!(*installs.borrow(), 1, "Dismissing never confirms an update");
        ui.hide().unwrap();
    }
}

#[test]
fn offline_metadata_keeps_revert_and_recovery_exit_reachable() {
    i_slint_backend_testing::init_no_event_loop();
    for chinese in [false, true] {
        let ui = window();
        ui.set_chinese(chinese);
        ui.set_has_selection(true);
        ui.set_metadata_dirty(true);
        ui.set_metadata_writes_blocked(true);
        ui.set_close_recovery_available(true);
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        ui.on_restore_metadata(move || observed.borrow_mut().push("revert"));
        let observed = actions.clone();
        ui.on_save_metadata_requested(move || observed.borrow_mut().push("save"));
        let observed = actions.clone();
        ui.on_recover_metadata_and_close(move || observed.borrow_mut().push("recover"));
        click_label(&ui, if chinese { "立即保存" } else { "Save now" });
        click_label(&ui, if chinese { "还原" } else { "Revert" });
        click_label(
            &ui,
            if chinese {
                "保存恢复文件并退出"
            } else {
                "Save recovery file and exit"
            },
        );
        assert_eq!(&*actions.borrow(), &["revert", "recover"]);
        ui.hide().unwrap();
    }
}

#[test]
fn shared_sync_edits_do_not_mark_a_server_profile_dirty() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    ui.set_sm_sources(ModelRc::new(VecModel::from(vec![
        SourceRow {
            name: "Local".into(),
            kind: 0,
            ..Default::default()
        },
        SourceRow {
            name: "Server".into(),
            kind: 1,
            ..Default::default()
        },
    ])));
    ui.invoke_open_global_settings(3);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    ui.invoke_focus_settings_first();
    send_keys(&ui, &[Key::Control.into(), "a".into()]);
    send_keys(&ui, &["90".into()]);
    assert_eq!(ui.get_ds_poll_interval(), "90");
    assert!(ui.get_shared_sync_dirty());
    assert!(
        !ui.get_ds_dirty(),
        "shared preferences have their own save action"
    );
    let saves = Rc::new(RefCell::new(0));
    let observed = saves.clone();
    ui.on_shared_sync_save_requested(move || *observed.borrow_mut() += 1);
    click_label(&ui, "Save sync settings");
    assert_eq!(*saves.borrow(), 1);
    assert!(!ui.get_ds_dirty());
    ui.invoke_request_close_settings();
    assert!(ui.get_settings_visible());
    assert_eq!(*saves.borrow(), 1, "requesting Close never saves a draft");
    click_label(&ui, "Keep open");
    assert!(ui.get_settings_visible());
    assert_eq!(ui.get_ds_poll_interval(), "90");
    ui.invoke_request_close_settings();
    click_label(&ui, "Discard and close");
    assert!(!ui.get_settings_visible());
    assert!(!ui.get_shared_sync_dirty());
    ui.invoke_open_data_source();
    ui.set_shared_sync_dirty(true);
    ui.invoke_close_library_manager();
    assert!(!ui.get_library_visible());
    ui.hide().unwrap();
}

#[test]
fn global_settings_page_navigation_preserves_audio_and_sync_drafts() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    let openings = Rc::new(RefCell::new((0, 0)));
    let observed = openings.clone();
    let weak = ui.as_weak();
    ui.on_output_settings_requested(move || {
        observed.borrow_mut().0 += 1;
        let ui = weak.upgrade().unwrap();
        ui.set_buffer_frames("256".into());
        ui.set_output_dirty(false);
    });
    let observed = openings.clone();
    let weak = ui.as_weak();
    ui.on_global_settings_opened(move || {
        observed.borrow_mut().1 += 1;
        weak.upgrade().unwrap().set_ds_poll_interval("60".into());
    });
    let enumerations = Rc::new(RefCell::new(0));
    let observed = enumerations.clone();
    ui.on_devices_requested(move |_| *observed.borrow_mut() += 1);
    ui.invoke_open_global_settings(1);
    assert_eq!(*openings.borrow(), (1, 1));
    assert_eq!(
        *enumerations.borrow(),
        0,
        "interface settings need no device probe"
    );
    ui.set_buffer_frames("1024".into());
    ui.set_output_dirty(true);
    ui.set_ds_poll_interval("90".into());
    ui.set_shared_sync_dirty(true);
    for page in [2, 3, 4, 1] {
        ui.invoke_open_global_settings(page);
        assert_eq!(ui.get_settings_page(), page);
        assert_eq!(ui.get_buffer_frames(), "1024");
        assert_eq!(ui.get_ds_poll_interval(), "90");
    }
    assert_eq!(*enumerations.borrow(), 0);
    ui.invoke_open_global_settings(0);
    assert_eq!(*enumerations.borrow(), 1);
    ui.invoke_open_global_settings(1);
    ui.invoke_open_global_settings(0);
    assert_eq!(
        *enumerations.borrow(),
        1,
        "audio is enumerated once per session"
    );
    assert_eq!(ui.get_buffer_frames(), "1024");
    assert_eq!(*openings.borrow(), (1, 1));
    assert!(ui.get_output_dirty() && ui.get_shared_sync_dirty());

    // Discard affects the unapplied forms, never already-applied interface preferences.
    ui.set_ui_font_px(18);
    ui.invoke_request_close_settings();
    click_label(&ui, "Discard and close");
    assert!(!ui.get_settings_visible());
    assert_eq!(ui.get_ui_font_px(), 18);
    ui.invoke_open_global_settings(1);
    assert_eq!(*openings.borrow(), (2, 2));
    assert_eq!(ui.get_buffer_frames(), "256");
    assert_eq!(ui.get_ds_poll_interval(), "60");
    ui.invoke_open_global_settings(0);
    assert_eq!(*enumerations.borrow(), 2);
    ui.hide().unwrap();
}

#[test]
fn global_settings_apply_and_close_waits_for_each_independent_save() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let observed = actions.clone();
    let weak = ui.as_weak();
    ui.on_output_apply_requested(move || {
        observed.borrow_mut().push("audio");
        weak.upgrade().unwrap().set_output_applying(true);
    });
    let observed = actions.clone();
    let weak = ui.as_weak();
    ui.on_shared_sync_save_requested(move || {
        observed.borrow_mut().push("sync");
        weak.upgrade().unwrap().set_shared_sync_busy(true);
    });
    ui.invoke_open_global_settings(0);
    ui.set_output_dirty(true);
    ui.set_shared_sync_dirty(true);
    ui.invoke_request_close_settings();
    assert!(actions.borrow().is_empty());
    click_label(&ui, "Apply and close");
    assert_eq!(&*actions.borrow(), &["audio"]);
    assert!(ui.get_settings_visible());
    ui.invoke_request_close_settings();
    ui.invoke_continue_settings_close();
    assert_eq!(&*actions.borrow(), &["audio"]);

    // Only an acknowledged audio configuration can advance to the sync save.
    ui.set_output_dirty(false);
    ui.set_output_applying(false);
    ui.invoke_continue_settings_close();
    assert_eq!(&*actions.borrow(), &["audio", "sync"]);
    assert!(ui.get_settings_visible());
    ui.invoke_request_close_settings();
    ui.invoke_continue_settings_close();
    assert_eq!(&*actions.borrow(), &["audio", "sync"]);

    ui.set_shared_sync_dirty(false);
    ui.set_shared_sync_busy(false);
    ui.invoke_continue_settings_close();
    assert!(!ui.get_settings_visible());
    assert!(!ui.get_settings_close_pending());
    ui.hide().unwrap();
}

#[test]
fn global_settings_footer_applies_only_current_page_and_blocks_busy_saves() {
    use i_slint_backend_testing::ElementHandle;

    i_slint_backend_testing::init_no_event_loop();
    for chinese in [false, true] {
        let ui = window();
        ui.set_chinese(chinese);
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        ui.on_output_apply_requested(move || observed.borrow_mut().push("audio"));
        let observed = actions.clone();
        ui.on_shared_sync_save_requested(move || observed.borrow_mut().push("sync"));
        ui.invoke_open_global_settings(0);
        ui.set_output_dirty(true);
        ui.set_shared_sync_dirty(true);
        let apply = ElementHandle::find_by_element_id(&ui, "AppWindow::settings-footer-apply")
            .next()
            .expect("settings footer apply action");
        assert_eq!(apply.accessible_enabled(), Some(true));
        apply.invoke_accessible_default_action();
        assert_eq!(&*actions.borrow(), &["audio"]);
        assert!(ui.get_settings_visible());
        assert!(ui.get_shared_sync_dirty(), "another page keeps its draft");

        for busy in 0..3 {
            ui.set_output_applying(busy == 0);
            ui.set_shared_sync_busy(busy == 1);
            ui.set_devices_loading(busy == 2);
            assert_eq!(apply.accessible_enabled(), Some(false));
            apply.invoke_accessible_default_action();
            assert_eq!(&*actions.borrow(), &["audio"]);
        }
        ui.set_devices_loading(false);
        ui.set_output_dirty(false);
        assert_eq!(apply.accessible_enabled(), Some(false));
        apply.invoke_accessible_default_action();
        assert_eq!(&*actions.borrow(), &["audio"]);

        ui.set_output_dirty(true);
        ui.invoke_open_global_settings(3);
        assert_eq!(apply.accessible_enabled(), Some(true));
        apply.invoke_accessible_default_action();
        assert_eq!(&*actions.borrow(), &["audio", "sync"]);
        assert!(ui.get_output_dirty(), "sync apply retains the audio draft");
        assert!(ui.get_settings_visible());
        ui.set_shared_sync_busy(true);
        assert_eq!(apply.accessible_enabled(), Some(false));
        apply.invoke_accessible_default_action();
        assert_eq!(&*actions.borrow(), &["audio", "sync"]);
        ui.set_shared_sync_busy(false);
        ui.set_shared_sync_dirty(false);
        assert_eq!(apply.accessible_enabled(), Some(false));

        // Immediate-preference pages cannot submit an unrelated pending form.
        ui.set_shared_sync_dirty(true);
        for page in [1, 2, 4] {
            ui.invoke_open_global_settings(page);
            assert_eq!(apply.accessible_enabled(), Some(false));
            apply.invoke_accessible_default_action();
            assert_eq!(&*actions.borrow(), &["audio", "sync"]);
        }
        ui.invoke_open_global_settings(0);
        ui.invoke_request_close_settings();
        assert_eq!(apply.accessible_enabled(), Some(false));
        apply.invoke_accessible_default_action();
        assert_eq!(&*actions.borrow(), &["audio", "sync"]);
        assert!(ui.get_settings_visible());
        ui.hide().unwrap();
    }
}

#[test]
fn global_settings_title_close_preserves_pending_drafts_and_busy_operations() {
    i_slint_backend_testing::init_no_event_loop();
    for chinese in [false, true] {
        let ui = window();
        ui.set_chinese(chinese);
        ui.invoke_open_global_settings(1);
        let close = if chinese {
            "关闭全局设置"
        } else {
            "Close global settings"
        };
        click_label(&ui, close);
        assert!(!ui.get_settings_visible());

        ui.invoke_open_global_settings(0);
        ui.set_output_dirty(true);
        ui.set_buffer_frames("pending draft".into());
        ui.set_output_applying(true);
        click_label(&ui, close);
        assert!(ui.get_settings_visible());
        assert!(ui.get_output_dirty());
        ui.set_output_applying(false);
        click_label(&ui, close);
        assert!(ui.get_settings_visible());
        assert!(ui.get_output_dirty());
        click_label(&ui, if chinese { "返回" } else { "Keep open" });
        assert_eq!(ui.get_buffer_frames(), "pending draft");
        assert!(ui.get_output_dirty());
        click_label(&ui, close);
        click_label(
            &ui,
            if chinese {
                "放弃并关闭"
            } else {
                "Discard and close"
            },
        );
        assert!(!ui.get_settings_visible());
        assert!(!ui.get_output_dirty());
        ui.hide().unwrap();
    }
}

#[test]
fn settings_categories_are_reachable_and_operable_from_the_keyboard() {
    i_slint_backend_testing::init_no_event_loop();
    for chinese in [false, true] {
        let ui = window();
        ui.set_chinese(chinese);
        ui.invoke_open_global_settings(0);
        for activate in [Key::Return.into(), " ".into()] {
            for (navigation_index, page) in [1, 2, 0, 3, 4].into_iter().enumerate().rev() {
                // The content follows all five category buttons in tab order.
                ui.invoke_focus_settings_first();
                for _ in navigation_index..5 {
                    send_keys(&ui, &[Key::Shift.into(), Key::Tab.into()]);
                }
                send_keys(&ui, std::slice::from_ref(&activate));
                assert_eq!(
                    ui.get_settings_page(),
                    page,
                    "category {page} must be operable with {activate:?}"
                );
                assert!(ui.get_settings_visible());
                assert_eq!(ui.get_query(), "background query");
            }
        }
        ui.hide().unwrap();
    }
}

#[test]
fn folder_tree_supports_keyboard_selection_and_expansion() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    ui.set_folders(ModelRc::new(VecModel::from(vec![
        FolderRow {
            name: "One".into(),
            has_children: true,
            ..Default::default()
        },
        FolderRow {
            name: "Two".into(),
            has_children: true,
            expanded: true,
            ..Default::default()
        },
    ])));
    let selections = Rc::new(RefCell::new(Vec::new()));
    let observed = selections.clone();
    let weak = ui.as_weak();
    let select = move |index| {
        weak.upgrade().unwrap().set_selected_folder(index);
        observed.borrow_mut().push(index);
    };
    ui.on_folder_clicked(select.clone());
    ui.on_folder_requested(select);
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let observed = toggles.clone();
    ui.on_folder_toggle_requested(move |index| observed.borrow_mut().push(index));
    click_label(&ui, "One");
    send_keys(&ui, &[Key::RightArrow.into()]);
    send_keys(&ui, &[Key::DownArrow.into()]);
    send_keys(&ui, &[Key::LeftArrow.into()]);
    send_keys(&ui, &[Key::UpArrow.into()]);
    assert_eq!(&*selections.borrow(), &[0, 1, 0]);
    assert_eq!(&*toggles.borrow(), &[0, 1]);
    assert_eq!(ui.get_query(), "background query");
    ui.hide().unwrap();
}

#[test]
fn review_modals_set_initial_focus_and_keep_tab_input_inside() {
    i_slint_backend_testing::init_no_event_loop();
    for kind in 0..5 {
        for reverse in [false, true] {
            let ui = window();
            match kind {
                0 => ui.set_settings_visible(true),
                1 => ui.set_batch_visible(true),
                2 => ui.set_about_visible(true),
                3 => ui.set_peaks_visible(true),
                _ => ui.set_debug_visible(true),
            }
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
            if kind == 1 {
                send_keys(&ui, &[" ".into()]);
                assert!(
                    ui.get_batch_tags_enabled(),
                    "batch first field receives initial focus"
                );
            }
            if kind == 2 || kind == 3 || kind == 4 {
                send_keys(&ui, &[Key::Return.into()]);
                assert!(
                    !ui.get_about_visible() && !ui.get_peaks_visible() && !ui.get_debug_visible(),
                    "modal Close receives initial focus"
                );
                match kind {
                    2 => ui.set_about_visible(true),
                    3 => ui.set_peaks_visible(true),
                    _ => ui.set_debug_visible(true),
                }
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
            }
            for _ in 0..40 {
                let keys = if reverse {
                    vec![Key::Shift.into(), Key::Tab.into()]
                } else {
                    vec![Key::Tab.into()]
                };
                send_keys(&ui, &keys);
                send_keys(&ui, &["z".into()]);
                assert_eq!(
                    ui.get_query(),
                    "background query",
                    "kind {kind}, reverse {reverse}"
                );
            }
            send_keys(&ui, &[Key::Escape.into()]);
            if kind == 0 && ui.get_settings_visible() {
                click_label(&ui, "Discard and close");
            }
            assert!(
                !ui.get_settings_visible()
                    && !ui.get_batch_visible()
                    && !ui.get_about_visible()
                    && !ui.get_peaks_visible()
                    && !ui.get_debug_visible()
            );
            ui.hide().unwrap();
        }
    }
}

#[test]
fn modal_tab_boundaries_return_to_operable_controls() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    let applied = Rc::new(RefCell::new(0));
    let observed = applied.clone();
    ui.on_output_apply_requested(move || *observed.borrow_mut() += 1);
    ui.set_settings_visible(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    send_keys(&ui, &[Key::Shift.into(), Key::Tab.into()]);
    send_keys(&ui, &[Key::Return.into()]);
    assert_eq!(
        *applied.borrow(),
        0,
        "reverse Tab from Driver reaches navigation without applying audio"
    );
    assert!(ui.get_settings_visible());
    assert_eq!(ui.get_settings_page(), 4, "Return activates Local caches");
    ui.set_settings_visible(false);
    ui.set_batch_visible(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    send_keys(&ui, &[Key::Shift.into(), Key::Tab.into()]);
    send_keys(&ui, &[Key::Return.into()]);
    assert!(
        !ui.get_batch_visible(),
        "reverse Tab from Tags wraps to Cancel when Apply is disabled"
    );
    ui.set_peaks_visible(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let before = ui.get_peak_variance();
    send_keys(&ui, &[Key::Shift.into(), Key::Tab.into()]);
    send_keys(&ui, &[Key::RightArrow.into()]);
    assert!(
        ui.get_peak_variance() > before,
        "reverse Tab from Close wraps to the variance slider"
    );
    ui.set_peaks_visible(false);
    let debug = Rc::new(RefCell::new(0));
    let observed = debug.clone();
    ui.on_debug_mode_requested(move |_| *observed.borrow_mut() += 1);
    ui.set_debug_visible(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    send_keys(&ui, &[Key::Tab.into()]);
    send_keys(&ui, &[Key::Return.into()]);
    assert_eq!(
        *debug.borrow(),
        1,
        "forward Tab past disabled GitHub action wraps to Debug capture"
    );
    ui.set_debug_visible(false);
    for reverse in [false, true] {
        ui.set_about_visible(true);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        for _ in 0..41 {
            send_keys(
                &ui,
                &if reverse {
                    vec![Key::Shift.into(), Key::Tab.into()]
                } else {
                    vec![Key::Tab.into()]
                },
            );
        }
        send_keys(&ui, &[Key::Return.into()]);
        assert!(
            !ui.get_about_visible(),
            "About's single button remains focused after repeated Tab"
        );
    }
    ui.hide().unwrap();
}

#[test]
fn global_settings_resets_cache_confirmations_and_guards_hidden_controls() {
    use i_slint_backend_testing::ElementHandle;

    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    ui.set_chinese(true);
    ui.set_focus_loss_stop_supported(false);
    ui.invoke_open_global_settings(0);
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "切换到其他软件时停止播放")
            .next()
            .is_none(),
        "unsupported focus-loss checkbox must not occupy layout or Tab order"
    );

    ui.invoke_open_global_settings(4);
    ui.set_sm_cw_stats("32 个文件 · 1.5 MiB".into());
    ui.set_artwork_precache_status("正在扫描封面…".into());
    ui.set_artwork_precache_busy(true);
    click_label(&ui, "清空本机彩色 Waveform 缓存…");
    assert!(ui.get_sm_cw_confirm());
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "清空本机彩色 Waveform 缓存…")
            .next()
            .is_none(),
        "clear trigger hides while its inline confirmation is active"
    );

    // Switching pages resets pending cache-clear confirmations and disables precache cancel.
    ui.invoke_open_global_settings(1);
    assert!(
        !ui.get_sm_cw_confirm(),
        "switching away from Local caches resets colored-waveform confirmation"
    );
    let cancel_requests = Rc::new(RefCell::new(0));
    let observed = cancel_requests.clone();
    ui.on_artwork_precache_cancel_requested(move || *observed.borrow_mut() += 1);
    for element in ElementHandle::find_by_accessible_label(&ui, "取消") {
        assert_ne!(
            element.accessible_enabled(),
            Some(true),
            "hidden Local caches cancel button must stay disabled on other pages"
        );
    }

    // Reopening confirmation and closing settings must also reset sm-cw-confirm.
    ui.invoke_open_global_settings(4);
    click_label(&ui, "清空本机彩色 Waveform 缓存…");
    assert!(ui.get_sm_cw_confirm());
    ui.invoke_request_close_settings();
    assert!(!ui.get_settings_visible());
    assert!(!ui.get_sm_cw_confirm());
    assert_eq!(*cancel_requests.borrow(), 0);
    ui.hide().unwrap();
}

#[test]
fn library_manager_subtabs_route_history_and_keep_sections_compact() {
    use crate::{LocalScanRootRow, ServerRootRow, SourceRow};
    use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
    use slint::{ModelRc, VecModel};

    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();

    let snapshot_dir =
        std::env::var_os("AUDIOLIB_LIBRARY_MANAGER_SNAPSHOTS").map(std::path::PathBuf::from);
    if let Some(dir) = &snapshot_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    let save_shot = |ui: &AppWindow, name: &str| {
        if let Some(dir) = &snapshot_dir {
            let pixels = ui.window().take_snapshot().unwrap();
            image::save_buffer(
                dir.join(name),
                pixels.as_bytes(),
                pixels.width(),
                pixels.height(),
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    };

    let ui = AppWindow::new().unwrap();
    crate::theme::apply_theme(&ui, audiolib_core::config::DEFAULT_2_THEME);
    ui.window().set_size(slint::LogicalSize::new(1080.0, 700.0));
    ui.set_chinese(true);
    ui.set_sm_sources(ModelRc::new(VecModel::from(vec![
        SourceRow {
            id: "default".into(),
            name: "本地主库".into(),
            subtitle: "D:/AudioLib/library.db".into(),
            status: "1,240,800 个音效".into(),
            status_kind: 1,
            kind: 0,
            active: true,
        },
        SourceRow {
            id: "foley".into(),
            name: "Foley 专用库".into(),
            subtitle: "E:/SFX/foley.db".into(),
            status: "已就绪".into(),
            status_kind: 0,
            kind: 0,
            active: false,
        },
        SourceRow {
            id: "nas-lan".into(),
            name: "工作室 NAS（局域网）".into(),
            subtitle: "http://nas.local:8790".into(),
            status: "在线".into(),
            status_kind: 1,
            kind: 1,
            active: false,
        },
    ])));
    ui.set_sm_local_count(2);
    ui.set_sm_local_path("D:/AudioLib/library.db".into());
    ui.set_sm_local_description("日常影视后期与游戏音效主库".into());
    ui.set_library_health("数据库状态正常 · FTS5 已启用".into());
    ui.set_database_path("D:/AudioLib/library.db".into());
    ui.set_database_info("Schema 8 · 1,240,800 条记录 · 842.6 MiB".into());
    ui.set_has_selection(true);
    ui.set_selected_album("Boom Library - Mechanicals".into());
    ui.set_selected_artwork_directory("D:/SFX/Boom/Mechanicals/Designed".into());
    ui.set_local_scan_roots(ModelRc::new(VecModel::from(
        (0..8)
            .map(|i| LocalScanRootRow {
                id: format!("root-{i}").into(),
                name: format!("SoundPack_{i:02}").into(),
                path: format!("D:/SFX/Libraries/SoundPack_{i:02}").into(),
                file_count: format!("{}", 1200 + i * 310).into(),
                invalid: i == 2,
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_history_rows(ModelRc::new(VecModel::from(vec![
        "2026-12-03 19:40 · 增量扫描 · 新增 42 · 修改 3 · 耗时 1.8s".into(),
        "2026-12-02 14:15 · 全量扫描 · 校验 12,480 · 缺失 0 · 耗时 18.2s".into(),
    ])));
    ui.set_history_page("1 / 1".into());
    ui.show().unwrap();

    // Opening library lands on Scan & roots (tab 0) with bounded roots and zero clipping.
    ui.invoke_open_library(0);
    assert_eq!(ui.get_sm_local_page(), 0);
    assert!(!ui.get_advanced_maintenance_visible());
    let close_btn = ElementHandle::find_by_element_id(&ui, "AppWindow::library-close-action")
        .next()
        .expect("library close button");
    assert!(
        close_btn.size().width < 160.0 && close_btn.absolute_position().x > 900.0,
        "header Close action must stay compact and right-aligned (got x={}, w={})",
        close_btn.absolute_position().x,
        close_btn.size().width
    );
    save_shot(&ui, "local-tab0-scan.png");

    // Switching to Repair & covers (tab 1) shows repair and cover actions immediately.
    click_label(&ui, "修复与封面");
    assert_eq!(ui.get_sm_local_page(), 1);
    click_label(&ui, "当前目录的专辑封面 ▸");
    assert!(ui.get_artwork_management_expanded());
    save_shot(&ui, "local-tab1-repair-covers.png");

    // open_history jumps straight to History (tab 2) without scrolling.
    ui.invoke_open_history(1);
    assert_eq!(ui.get_sm_local_page(), 2);
    assert_eq!(ui.get_history_kind(), 1);
    save_shot(&ui, "local-tab2-history.png");

    // Clicking Maintenance (tab 3) syncs advanced_maintenance_visible and groups tools cleanly.
    click_label(&ui, "高级维护");
    assert_eq!(ui.get_sm_local_page(), 3);
    assert!(ui.get_advanced_maintenance_visible());
    save_shot(&ui, "local-tab3-maintenance.png");

    // Local add/edit form snapshot.
    ui.set_sm_local_form(true);
    ui.set_sm_local_editing(false);
    save_shot(&ui, "local-add-form.png");
    ui.set_sm_local_form(false);

    // Server mode across all 4 pages, plus verifying open_history jumps to server Cache History tab.
    ui.set_remote_mode(true);
    ui.set_sm_sources(ModelRc::new(VecModel::from(vec![
        SourceRow {
            id: "default".into(),
            name: "本地主库".into(),
            subtitle: "D:/AudioLib/library.db".into(),
            kind: 0,
            active: false,
            ..Default::default()
        },
        SourceRow {
            id: "nas-lan".into(),
            name: "工作室 NAS（局域网）".into(),
            subtitle: "http://nas.local:8790".into(),
            status: "在线 · r794".into(),
            status_kind: 1,
            kind: 1,
            active: true,
        },
    ])));
    ui.set_sm_local_count(1);
    ui.set_sm_selected(1);
    ui.set_sm_page(0);
    ui.set_ds_name("工作室 NAS（局域网）".into());
    ui.set_ds_server_url("http://nas.local:8790".into());
    ui.set_ds_host("192.168.31.3".into());
    ui.set_ds_port("8790".into());
    ui.set_ds_scheme(1);
    ui.set_ds_token_saved(true);
    save_shot(&ui, "server-page0-connection.png");

    // Switching to Domain + port must keep the input row single-line and preserve helper hints.
    click_label(&ui, "域名 + 端口");
    assert_eq!(ui.get_ds_address_form(), 1);
    let host_input = ElementHandle::find_by_accessible_label(&ui, "服务器域名或 IP")
        .next()
        .expect("domain/IP input");
    assert!(
        host_input.size().height <= 42.0,
        "Domain + port input row must stay single-line (got height={})",
        host_input.size().height
    );
    let token_hint = ElementHandle::find_by_accessible_label(
        &ui,
        "令牌按服务器配置分别保存在本机（Windows DPAPI 加密），不会显示或写入日志。",
    )
    .next()
    .expect("DPAPI token helper hint");
    assert!(
        token_hint.size().height >= 12.0,
        "Helper hints must not collapse under Domain + port (got height={})",
        token_hint.size().height
    );
    save_shot(&ui, "server-page0-domain-port.png");
    click_label(&ui, "完整地址");

    // Server page 1 (Roots & scans) with 20 history items keeps Record maintenance above history.
    ui.set_sm_page(1);
    ui.set_sm_can_manage(true);
    ui.set_sm_root_controls(true);
    ui.set_sm_library_status("已连接 · 3 个根目录 · 28,400 个音效".into());
    ui.set_sm_capabilities("manage_mode = lan · 允许扫描与根目录管理".into());
    ui.set_sm_roots(ModelRc::new(VecModel::from(vec![
        ServerRootRow {
            name: "Foley".into(),
            path: "/volume1/SFX/Foley".into(),
            status: "在线".into(),
            file_count: "12,400".into(),
            missing: "0".into(),
            last_scan: "2026-12-03 09:30".into(),
            ..Default::default()
        },
        ServerRootRow {
            name: "Ambience".into(),
            path: "/volume1/SFX/Ambience".into(),
            status: "在线".into(),
            file_count: "16,000".into(),
            missing: "2".into(),
            last_scan: "2026-12-02 21:10".into(),
            ..Default::default()
        },
    ])));
    ui.set_sm_root_names(ModelRc::new(VecModel::from(vec![
        "Foley".into(),
        "Ambience".into(),
    ])));
    ui.set_sm_history(ModelRc::new(VecModel::from(
        (0..20)
            .map(|i| {
                slint::SharedString::from(format!(
                    "#{:02} · 2026-12-03 {:02}:00 · Foley · 增量扫描完成（+{}）",
                    20 - i,
                    i % 24,
                    i * 3
                ))
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_checked_count(3);
    ui.set_selected_folder_path("/volume1/SFX/Foley/Doors".into());
    ui.set_sm_wave_supported(true);
    let maintenance_btn = ElementHandle::find_by_accessible_label(&ui, "移除已勾选的 3 项…")
        .next()
        .expect("server record maintenance action");
    assert!(
        maintenance_btn.absolute_position().y < 680.0,
        "Record maintenance should sit near the top instead of below 20 scan history rows"
    );
    // Outdated Cache & export hint must now point to Database & jobs.
    assert!(
        ElementHandle::find_by_accessible_label(
            &ui,
            "列表缩略波形与「波形缓存」管理在「数据库与后台」页。"
        )
        .next()
        .is_some()
    );
    save_shot(&ui, "server-page1-roots.png");

    // Server page 3 (Database & jobs)
    ui.set_sm_page(3);
    ui.set_sm_db_legacy_supported(true);
    ui.set_sm_db_stat_supported(true);
    ui.set_sm_db_can_change(true);
    ui.set_sm_wave_can_change(true);
    ui.set_sm_wave_pregenerate(true);
    ui.set_sm_wave_status("已生成 26,800 / 28,400".into());
    ui.set_sm_wc_visible(true);
    ui.set_sm_wc_jobs(true);
    ui.set_sm_wc_can_manage(true);
    ui.set_sm_wc_rate_setting(true);
    ui.set_sm_wc_offers_missing(true);
    ui.set_sm_wc_offers_failed(true);
    ui.set_sm_wc_offers_rebuild(true);
    ui.set_sm_wc_has_failed(true);
    ui.set_sm_wc_run_state("空闲".into());
    ui.set_sm_wc_progress(0.94);
    ui.set_sm_wc_progress_text("26,800 / 28,400 · 失败 12".into());
    save_shot(&ui, "server-page3-db-jobs.png");

    // Server page 2 (Cache & export)
    ui.set_sm_page(2);
    ui.set_sm_cache_page(0);
    ui.set_sm_cache_available(true);
    ui.set_sm_cache_summary("音效库 1a2b3c4d · 快照 r794 · 28,400 个音效 · 64.2 MiB".into());
    ui.set_sm_cache_dir("C:/Users/Demo/AppData/Local/AudioLibExplorer/v1/remote/1a2b3c4d".into());
    ui.set_ds_sync_info("已是最新 · r794".into());
    save_shot(&ui, "server-page2-cache.png");

    // Server open_history routes directly to server Cache History sub-tab (sm_cache_page == 1).
    ui.invoke_open_history(0);
    ui.set_sm_selected(1);
    ui.set_sm_page(2);
    assert_eq!(ui.get_sm_cache_page(), 1);
    save_shot(&ui, "server-page2-history.png");

    // 2.0x scaled layout check on Local Tab 0 (verifying no horizontal clip at 1440x900).
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    ui.global::<crate::Theme>().set_ui_scale(2.0);
    ui.set_remote_mode(false);
    ui.set_sm_sources(ModelRc::new(VecModel::from(vec![SourceRow {
        id: "default".into(),
        name: "本地主库".into(),
        subtitle: "D:/AudioLib/library.db".into(),
        kind: 0,
        active: true,
        ..Default::default()
    }])));
    ui.set_sm_selected(0);
    ui.invoke_open_library(0);
    save_shot(&ui, "local-tab0-scale2x.png");

    ui.hide().unwrap();
}

#[test]
fn server_address_help_fits_wrapped_lines_in_both_address_forms() {
    use i_slint_backend_testing::ElementHandle;

    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    ui.global::<crate::Theme>().set_ui_scale(1.5);
    ui.set_chinese(false);
    ui.invoke_open_server_connection();

    let one_line = "The API path is added automatically.";
    let long_help = concat!(
        "e.g. https://audiolib.example.com:8443 (internet) or ",
        "http://server.example.lan:8790 (LAN); https:// is assumed without a scheme ",
        "and /api/v1 is added automatically"
    );
    let public_url = "https://external.example.com:8443";
    let find_hint = |text: &str| {
        ElementHandle::find_by_accessible_label(&ui, text)
            .next()
            .expect("server address help")
    };

    for (button, mode) in [("Full URL", 0), ("Domain + port", 1)] {
        click_label(&ui, button);
        assert_eq!(ui.get_ds_address_form(), mode);
        ui.set_ds_public_url("".into());
        ui.set_ds_address_hint(one_line.into());
        let line_height = find_hint(one_line).size().height;
        assert!(line_height > 0.0);

        ui.set_ds_address_hint(long_help.into());
        let wrapped_height = find_hint(long_help).size().height;
        assert!(
            wrapped_height >= line_height * 1.9,
            "{button}: wrapped guidance has height {wrapped_height}, single line {line_height}"
        );

        ui.set_ds_public_url(public_url.into());
        let with_external = find_hint(&format!(
            "{long_help}\nServer external address: {public_url}"
        ));
        assert!(
            with_external.size().height >= wrapped_height + line_height * 0.9,
            "{button}: the external address needs an additional visible line"
        );
        let token = ElementHandle::find_by_accessible_label(&ui, "Access token")
            .next()
            .expect("access token field");
        assert!(
            with_external.absolute_position().y + with_external.size().height
                <= token.absolute_position().y + 1.0,
            "{button}: address guidance must not overlap the token field"
        );
        ui.set_ds_public_url("".into());
    }
    ui.hide().unwrap();
}

#[test]
fn domain_and_port_inputs_remain_editable_when_the_form_wraps() {
    use crate::ui_tests::click_connection_field;
    use i_slint_backend_testing::ElementHandle;

    i_slint_backend_testing::init_no_event_loop();
    let ui = window();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    ui.set_chinese(false);
    ui.invoke_open_server_connection();
    click_label(&ui, "Domain + port");
    assert_eq!(ui.get_ds_address_form(), 1);
    ui.set_ds_host("library.example.com".into());

    let find_field = |id| {
        ElementHandle::find_by_element_id(&ui, id)
            .next()
            .unwrap_or_else(|| panic!("missing field {id}"))
    };
    let host = find_field("AppWindow::domain-host-input");
    let port = find_field("AppWindow::domain-port-input");
    assert!(
        (host.absolute_position().y - port.absolute_position().y).abs() <= 1.0,
        "the domain and port share the wider row"
    );

    ui.global::<crate::Theme>().set_ui_scale(2.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    assert!(
        port.absolute_position().y >= host.absolute_position().y + host.size().height,
        "the port moves below the domain when the row no longer fits"
    );
    let edits = Rc::new(RefCell::new(0));
    let observed = edits.clone();
    ui.on_data_source_address_edited(move || *observed.borrow_mut() += 1);
    click_connection_field(&ui, "Path prefix (optional)");
    send_keys(&ui, &["/sounds".into()]);
    assert_eq!(ui.get_ds_prefix(), "/sounds");
    click_connection_field(&ui, "Port");
    send_keys(&ui, &["879".into()]);
    assert_eq!(ui.get_ds_port(), "879");
    assert!(ui.get_ds_dirty());

    ui.global::<crate::Theme>().set_ui_scale(1.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    send_keys(&ui, &["0".into()]);
    assert_eq!(
        ui.get_ds_port(),
        "8790",
        "the port keeps focus across resize"
    );
    assert_eq!(ui.get_ds_host(), "library.example.com");
    assert_eq!(ui.get_ds_prefix(), "/sounds");
    assert_eq!(*edits.borrow(), 3);
    ui.hide().unwrap();
}

#[test]
fn scaled_server_waveform_job_controls_remain_pointer_reachable() {
    use crate::ui_tests::click_at;
    use i_slint_backend_testing::ElementHandle;

    i_slint_backend_testing::init_no_event_loop();
    for (width, scale, chinese) in [(1080.0, 1.5, false), (1440.0, 2.0, true)] {
        let ui = window();
        ui.window().set_size(slint::LogicalSize::new(width, 900.0));
        ui.global::<crate::Theme>().set_ui_scale(scale);
        ui.set_chinese(chinese);
        ui.set_remote_mode(true);
        ui.set_sm_sources(ModelRc::new(VecModel::from(vec![SourceRow {
            name: "Waveform fixture".into(),
            kind: 1,
            active: true,
            ..Default::default()
        }])));
        ui.set_sm_local_count(0);
        ui.invoke_open_library(0);
        ui.set_sm_selected(0);
        ui.set_sm_page(3);
        ui.set_sm_wave_supported(true);
        ui.set_sm_wc_visible(true);
        ui.set_sm_wc_jobs(true);
        ui.set_sm_wc_can_manage(true);
        ui.set_sm_wc_offers_missing(true);
        ui.set_sm_wc_offers_failed(true);
        ui.set_sm_wc_offers_rebuild(true);
        ui.set_sm_wc_job_active(true);
        let observed = Rc::new(RefCell::new(Vec::new()));
        let callback = observed.clone();
        ui.on_sm_wc_control_requested(move |control| callback.borrow_mut().push(control));

        let scroll = ElementHandle::find_by_element_id(&ui, "AppWindow::server-database-scroll")
            .next()
            .expect("server database settings");
        scroll.scroll(0.0, -5000.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let actions = if chinese {
            ["暂停", "停止", "继续"]
        } else {
            ["Pause", "Stop", "Resume"]
        };
        for (label, control) in actions.into_iter().zip([0, 2, 1]) {
            if control == 1 {
                ui.set_sm_wc_paused(true);
            }
            let button = scroll
                .query_descendants()
                .match_predicate(move |element| {
                    element
                        .accessible_label()
                        .is_some_and(|value| value == label)
                })
                .find_first()
                .unwrap_or_else(|| panic!("missing {label} at {width}px and scale {scale}"));
            let origin = button.absolute_position();
            let size = button.size();
            click_at(
                &ui,
                slint::LogicalPosition::new(
                    origin.x + size.width / 2.0,
                    origin.y + size.height / 2.0,
                ),
            );
            assert_eq!(
                observed.borrow().last().copied(),
                Some(control),
                "{label} at {width}px and scale {scale} must accept a pointer click"
            );
        }
        assert_eq!(observed.borrow().as_slice(), &[0, 2, 1]);
        ui.hide().unwrap();
    }
}
