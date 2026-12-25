// app/audiolib-desktop/src/result_rows_tests.rs
//! Native pointer gestures must survive Metadata refreshes without crossing row identities.
use super::*;
use crate::ui_tests::{click_at, result_row_position};
use std::{cell::RefCell, rc::Rc};

fn row(id: &str, name: &str) -> AudioRow {
    AudioRow {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    }
}

#[test]
fn metadata_refresh_and_append_preserve_native_double_click_for_existing_ids() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    let first = row("42", "Refresh target.wav");
    let other = row("43", "Other.wav");
    publish_audio_rows(&ui, vec![first.clone(), other.clone()]);
    let auditions = Rc::new(RefCell::new(Vec::new()));
    let observed = auditions.clone();
    ui.on_audition_requested(move |index| observed.borrow_mut().push(index));
    let weak = ui.as_weak();
    ui.on_row_clicked(move |index, _, _, play| {
        assert!(!play, "Default pointer clicks only select");
        weak.upgrade().unwrap().set_selected_row(index);
    });
    ui.show().unwrap();
    let position = result_row_position(&ui, "Refresh target.wav");
    click_at(&ui, position);
    assert_eq!(ui.get_selected_row(), 0);
    assert!(auditions.borrow().is_empty());
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(40));
    let mut refreshed = first;
    refreshed.tags = "new annotation".into();
    publish_audio_rows(&ui, vec![refreshed, other, row("44", "Appended.wav")]);
    assert_eq!(ui.get_rows().row_data(0).unwrap().tags, "new annotation");
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(60));
    click_at(&ui, position);
    assert_eq!(
        &*auditions.borrow(),
        &[0],
        "Refreshing Metadata and appending results must retain the double-click"
    );
    ui.hide().unwrap();
}

#[test]
fn refreshed_row_identity_order_count_and_missing_state_prevent_wrong_audition() {
    i_slint_backend_testing::init_no_event_loop();
    for change in ["different id", "reordered", "removed row", "missing"] {
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
        let first = row("42", "Original.wav");
        let other = row("43", "Other.wav");
        publish_audio_rows(&ui, vec![first.clone(), other.clone()]);
        let auditions = Rc::new(RefCell::new(Vec::new()));
        let observed = auditions.clone();
        ui.on_audition_requested(move |index| observed.borrow_mut().push(index));
        ui.show().unwrap();
        let position = result_row_position(&ui, "Original.wav");
        click_at(&ui, position);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(40));
        let replacement = match change {
            "different id" => vec![row("44", "Replacement.wav"), other],
            "reordered" => vec![other, first],
            "removed row" => vec![first],
            "missing" => vec![
                AudioRow {
                    missing: true,
                    ..first
                },
                other,
            ],
            _ => unreachable!(),
        };
        publish_audio_rows(&ui, replacement);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(60));
        click_at(&ui, position);
        assert!(
            auditions.borrow().is_empty(),
            "A refresh with {change} must not audition an obsolete click target"
        );
        ui.hide().unwrap();
    }
}

#[test]
fn row_updates_preserve_unrelated_tags_and_loaded_waveforms() {
    i_slint_backend_testing::init_no_event_loop();
    let root = tempfile::tempdir().unwrap();
    let config = AppConfig::load_in(root.path().to_path_buf()).unwrap();
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider, engine.handle(), config, playback);
    let make = |id: i64| {
        AudioFile::from(audiolib_core::AudioFileData {
            id,
            file_path: format!("sample-{id}.wav"),
            tags: "room".into(),
            ..Default::default()
        })
    };
    let mut files = (1..=200).map(make).collect::<Vec<_>>();
    controller.publish_result_records(&ui, files.clone(), false);
    let baseline = ui.get_rows();
    let model = baseline
        .as_any()
        .downcast_ref::<result_rows::ResultModel>()
        .unwrap();
    let before = model.rendered_count();
    assert!(before < 200);
    ui.invoke_check_page_requested(true);
    let cell = ListWaveformCell::Ready(
        audiolib_core::ListWaveform::new(64, [-8192, 8192].repeat(128)).unwrap(),
    );
    model.set_waveform(199, 200, cell.clone());
    assert_eq!(model.rendered_count(), before);
    let last = baseline.row_data(199).unwrap();
    assert!(last.checked && last.wave_state == 1);
    let count = model.rendered_count();
    model.mark_played(199, 200, "old-name.wav");
    assert!(!baseline.row_data(199).unwrap().played);
    model.mark_played(199, 200, "sample-200.wav");
    model.mark_played(180, 181, "sample-181.wav");
    assert!(baseline.row_data(199).unwrap().played);
    model.clear_played();
    assert_eq!(count, model.rendered_count());
    assert_eq!(baseline.row_data(199).unwrap(), last);
    assert!(!baseline.row_data(180).unwrap().played);
    model.set_waveform(199, 200, cell.clone());
    assert_eq!(baseline.row_data(199).unwrap().wave, last.wave);
    model.set_waveform(198, 199, cell);
    let rendered = model.rendered_count();
    let change_scale = |scale_factor| {
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor });
        slint::platform::update_timers_and_animations();
    };
    change_scale(2.0);
    assert_eq!(model.rendered_count(), rendered);
    assert_eq!(
        baseline.row_data(198).unwrap().wave.size().width,
        2 * last.wave.size().width
    );
    assert_eq!(
        baseline.row_data(199).unwrap().wave.size().width,
        2 * last.wave.size().width
    );
    assert_eq!(ui.get_rows(), baseline);
    change_scale(1.0);
    assert_eq!(
        baseline.row_data(199).unwrap().wave.size(),
        last.wave.size()
    );
    ui.invoke_check_page_requested(false);
    let labels: Vec<_> = baseline.iter().map(|row| row.tag_preview).collect();
    controller.publish_result_records(&ui, files.clone(), false);
    assert!(
        baseline
            .iter()
            .zip(&labels)
            .all(|(row, tags)| row.tag_preview == *tags)
    );
    let thumbnail = Image::from_rgba8(SharedPixelBuffer::new(8, 4));
    let mut first = baseline.row_data(0).unwrap();
    first.wave = thumbnail.clone();
    first.wave_state = 1;
    first.played = true;
    baseline.set_row_data(0, first);

    ui.invoke_check_page_requested(true);
    assert_eq!(ui.get_checked_count(), 200);
    controller.publish_favorite_row(&ui, 1, true);
    let first = baseline.row_data(0).unwrap();
    assert!(first.checked && first.favorite && first.played);
    assert_eq!(first.wave, thumbnail);
    assert!(
        baseline
            .iter()
            .zip(&labels)
            .all(|(row, tags)| row.tag_preview == *tags)
    );

    files[0].favorite = true;
    files[0].tags = "exterior".into();
    controller.publish_saved_row(&ui, &files[0]);
    let saved = baseline.row_data(0).unwrap();
    assert_eq!(saved.tag_preview.row_data(0).unwrap(), "exterior");
    assert!(saved.checked && saved.favorite && saved.played);
    assert_eq!(saved.wave, thumbnail);
    files.push(make(201));
    controller.publish_result_records(&ui, files, true);
    assert_eq!(ui.get_rows(), baseline);
    assert_eq!(baseline.row_count(), 201);
    assert_eq!(baseline.row_data(0).unwrap(), saved);
    assert!(!baseline.row_data(200).unwrap().checked);
    assert!(
        baseline
            .iter()
            .skip(1)
            .zip(labels.iter().skip(1))
            .all(|(row, tags)| row.tag_preview == *tags)
    );
    update_result_row(&baseline, 0, 201, |row| row.favorite = false);
    assert!(baseline.row_data(0).unwrap().favorite);
    let mut revised = controller.records.lock().unwrap().clone();
    revised[1].attributes = serde_json::json!({"wav_metadata":{"fields":{
        "keywords":"Room, Chain; Foley", "category":"Metal, heavy"}}});
    revised[1].tags = " room , Interior ".into();
    revised[1].filename = "Updated.wav".into();
    let expected = audiolib_core::display_tags(&revised[1].tags, &revised[1].attributes);
    controller.publish_result_records(&ui, revised, false);
    let row = baseline.row_data(1).unwrap();
    assert_eq!(row.name, "Updated.wav");
    assert_eq!(row.tags.as_str(), expected);
    assert_eq!(row.tag_preview.row_data(2).unwrap(), "Chain");
    assert_eq!(row.tag_extra, 2);
    controller.shutdown();
}

/// Measure publication through Slint's software frame, without OS presentation,
/// provider I/O or audio. Run alone with --release --ignored --nocapture.
#[test]
#[ignore = "interactive refresh profile, not a timing assertion"]
fn gui_refresh_profile() {
    use slint::platform::software_renderer::{
        MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
    };
    struct Platform(Rc<MinimalSoftwareWindow>);
    impl slint::platform::Platform for Platform {
        fn create_window_adapter(
            &self,
        ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    slint::platform::set_platform(Box::new(Platform(window.clone()))).unwrap();
    let root = tempfile::tempdir().unwrap();
    let config = AppConfig::load_in(root.path().to_path_buf()).unwrap();
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider, engine.handle(), config, playback);
    ui.on_result_window_changed(|_, _| {});
    ui.window().set_size(slint::PhysicalSize::new(1600, 900));
    if let Ok(theme) = std::env::var("AUDIOLIB_GUI_BENCHMARK_THEME") {
        crate::theme::apply_theme(&ui, &theme);
    }
    ui.show().unwrap();
    let files = profile_files();
    let mut buffer = vec![PremultipliedRgbaColor::default(); 1600 * 900];
    let mut measure = |name: &str, action: &mut dyn FnMut(usize)| {
        let mut publish = Vec::new();
        let mut total = Vec::new();
        let mut damage = Vec::new();
        for i in 0..55 {
            let start = Instant::now();
            action(i);
            let cpu = start.elapsed();
            slint::platform::update_timers_and_animations();
            let mut pixels = 0usize;
            window.draw_if_needed(|renderer| {
                pixels = renderer
                    .render(&mut buffer, 1600)
                    .iter()
                    .map(|(_, size)| (size.width * size.height) as usize)
                    .sum();
            });
            if i >= 5 {
                publish.push(cpu.as_micros());
                total.push(start.elapsed().as_micros());
                damage.push(pixels);
            }
        }
        publish.sort_unstable();
        total.sort_unstable();
        damage.sort_unstable();
        println!(
            "{name} publish_us={} frame_us={} p95_us={} pixels={} over_60hz={}",
            publish[24],
            total[24],
            total[47],
            damage[24],
            total.iter().filter(|&&us| us > 16_667).count()
        );
    };
    for count in [200, 1000] {
        measure(&format!("page_{count}"), &mut |i| {
            let start = (i % 2) * count;
            controller.publish_result_records(&ui, files[start..start + count].to_vec(), false);
        });
        measure(&format!("refresh_{count}"), &mut |_| {
            controller.publish_result_records(&ui, files[..count].to_vec(), false);
        });
    }
    measure("detail", &mut |i| {
        let index = i % 8;
        ui.set_selected_row(index as i32);
        present_file(&ui, &files[index]);
    });
    measure("scroll", &mut |i| {
        ui.invoke_restore_result_window_viewport(-(i as f32) * ui.get_task_result_row_height());
    });
    assert!(ui.get_task_result_scroll_y() < -500.0);
    controller.profile_match_refresh(&ui, &files, &mut measure);
    controller.shutdown();
    ui.hide().unwrap();
    let data = audiolib_audio::WaveformData {
        sample_rate: 48000,
        channels: 2,
        frames: 204800,
        samples_per_pixel: 100,
        peaks: vec![
            (0..2048)
                .map(|x| {
                    let level = 0.6 + 0.38 * (x as f32 * 0.08).sin();
                    audiolib_audio::WaveformPeak {
                        min: -level,
                        max: level,
                        rms: level * 0.5,
                        dominant_hz: 619.0,
                        tonality: 0.55,
                        ..Default::default()
                    }
                })
                .collect();
            2
        ],
    };
    for studio in [true, false] {
        measure(if studio { "wave_mask" } else { "wave" }, &mut |_| {
            std::hint::black_box(render_waveform_layers(
                &data,
                2048,
                256,
                WaveView::default(),
                studio,
            ));
        });
    }
}

fn profile_files() -> Vec<AudioFile> {
    (1..=2000)
        .map(|id| {
            AudioFile::from(audiolib_core::AudioFileData {
                id,
                filename: format!("Metal chain on concrete {id:04}.wav"),
                file_path: format!("C:/Fixtures/Metal/Metal chain on concrete {id:04}.wav"),
                tags: "Metal, Field recording".into(),
                attributes: serde_json::json!({"wav_metadata":{"fields":{
                    "keywords":"metal, Chain, Foley", "category":"Metal, heavy"}}}),
                sample_rate: 48000,
                channels: 2,
                bit_depth: 24,
                duration: id as f64 * 0.123,
                ..Default::default()
            })
        })
        .collect::<Vec<_>>()
}

/// Compare native Windows redraw intervals using the same optimized test binary.
/// Run alone with --ignored --nocapture and explicitly select each SLINT_BACKEND:
/// winit-software and winit-femtovg. An unset backend uses software rendering.
/// This includes event dispatch and presentation waits, but excludes database I/O.
#[cfg(windows)]
#[test]
#[ignore = "opens a native benchmark window"]
fn native_result_redraw_profile() {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};

    const WARMUP: usize = 10;
    const SAMPLES: usize = 100;
    const PHASE: usize = WARMUP + SAMPLES;
    crate::windows_backend(false).select().unwrap();
    let root = tempfile::tempdir().unwrap();
    let config = AppConfig::load_in(root.path().to_path_buf()).unwrap();
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    let playback = PlaybackConfig::default();
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let controller = Controller::new(&ui, provider, engine.handle(), config, playback);
    ui.on_result_window_changed(|_, _| {});
    ui.window().set_size(slint::PhysicalSize::new(1600, 900));
    if let Ok(theme) = std::env::var("AUDIOLIB_GUI_BENCHMARK_THEME") {
        crate::theme::apply_theme(&ui, &theme);
    }

    let files = profile_files();
    let intervals = Rc::new(RefCell::new(Vec::new()));
    let samples = intervals.clone();
    let weak = ui.as_weak();
    let publisher = controller.clone();
    let mut previous = None;
    ui.window().on_winit_window_event(move |_, event| {
        if !matches!(event, WindowEvent::RedrawRequested) {
            return EventResult::Propagate;
        }
        let now = Instant::now();
        if let Some(last) = previous.replace(now) {
            samples
                .borrow_mut()
                .push(now.duration_since(last).as_micros());
        }
        let i = samples.borrow().len();
        let ui = weak.upgrade().unwrap();
        if i < PHASE {
            let start = (i % 2) * 1000;
            publisher.publish_result_records(&ui, files[start..start + 1000].to_vec(), false);
        } else if i < 2 * PHASE {
            let y = -((i - PHASE + 1) as f32) * ui.get_task_result_row_height();
            ui.invoke_restore_result_window_viewport(y);
        } else {
            slint::quit_event_loop().unwrap();
            return EventResult::Propagate;
        }
        let next = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = next.upgrade() {
                ui.window().request_redraw();
            }
        });
        EventResult::Propagate
    });
    slint::Timer::single_shot(Duration::from_secs(45), || {
        slint::quit_event_loop().unwrap()
    });
    ui.run().unwrap();
    controller.shutdown();
    assert!(ui.get_task_result_scroll_y() < -500.0);
    assert!(intervals.borrow().len() >= 2 * PHASE);
    for (phase, name) in ["page_1000", "scroll"].iter().enumerate() {
        let start = phase * PHASE + WARMUP;
        let mut times = intervals.borrow()[start..start + SAMPLES].to_vec();
        times.sort_unstable();
        println!(
            "{name} median_us={} p95_us={} over_60hz={}/{}",
            times[SAMPLES / 2],
            times[SAMPLES * 95 / 100 - 1],
            times.iter().filter(|&&us| us > 16_667).count(),
            SAMPLES
        );
    }
}
