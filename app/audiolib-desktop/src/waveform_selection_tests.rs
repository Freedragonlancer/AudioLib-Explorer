// app/audiolib-desktop/src/waveform_selection_tests.rs
//! Isolated selection identity, preparation and preview-admission regressions.
use super::*;
use std::io::{Read, Write};
use std::sync::mpsc;
#[path = "waveform_selection_version_tests.rs"]
mod version_tests;

const ROOT_ENV: &str = "AUDIOLIB_WAVE_SELECTION_TEST_ROOT";

fn isolated(child: &str) {
    let root = std::env::temp_dir().join(format!(
        "audiolib-wave-selection-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("controller::waveform_selection::integration_tests::{child}"),
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(ROOT_ENV, &root)
        .env("AUDIOLIB_DATA_DIR", root.join("preferences"))
        .output()
        .unwrap();
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    if root.exists() {
        let deadline = Instant::now() + Duration::from_secs(4);
        while let Err(error) = std::fs::remove_dir_all(&root) {
            if error.kind() == std::io::ErrorKind::NotFound {
                break;
            }
            if Instant::now() >= deadline {
                eprintln!("owned fixture retained at {}: {error}", root.display());
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{child}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Fixture {
    root: PathBuf,
    c: Arc<Controller>,
    ui: AppWindow,
    _engine: audiolib_audio::AudioEngine,
    a: AudioFile,
    b: AudioFile,
}

fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let size = u32::try_from(samples.len() * 2).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + size).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(b"\x02\0\x10\0data");
    bytes.extend_from_slice(&size.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn fixture() -> Fixture {
    i_slint_backend_testing::init_integration_test_with_system_time();
    let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("isolated parent root"));
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    let sounds = root.join("sounds");
    let preferences = root.join("preferences");
    std::fs::create_dir_all(&sounds).unwrap();
    std::fs::create_dir_all(&preferences).unwrap();
    let playback = PlaybackConfig {
        volume: 0.0,
        // A deterministic failure to open output verifies admission without
        // depending on an installed audio device or opening a real stream.
        device_id: Some("waveform-selection-test-no-such-output-device".into()),
        ..Default::default()
    };
    std::fs::write(
        preferences.join("settings.json"),
        serde_json::to_vec(&serde_json::json!({
            "active_database": preferences.join("library.db"),
            "language": "en", "audition_play_on_single_click": false,
            "slice_export_directory": root.join("exports"), "playback": playback,
        }))
        .unwrap(),
    )
    .unwrap();
    let mut config = AppConfig::load_in(preferences.clone()).unwrap();
    config.slice_export_directory = Some(root.join("exports"));
    config.allowed_scan_roots = vec![sounds.clone()];
    let provider = Arc::new(SqliteProvider::open(&config.paths.database).unwrap());
    let engine = audiolib_audio::AudioEngine::new(playback.clone()).unwrap();
    let ui = AppWindow::new().unwrap();
    let c = Controller::new(&ui, provider, engine.handle(), config, playback);
    let make_file = |id, name: &str, samples: Vec<i16>| {
        let path = sounds.join(name);
        let bytes = wav(&samples, 1000);
        std::fs::write(&path, &bytes).unwrap();
        AudioFile::from(audiolib_core::AudioFileData {
            id,
            file_path: path.display().to_string(),
            filename: name.into(),
            file_size: bytes.len() as u64,
            sample_rate: 1000,
            bit_depth: 16,
            channels: 1,
            duration: samples.len() as f64 / 1000.0,
            ..Default::default()
        })
    };
    let a = make_file(41, "Displayed A.wav", (0..1000).collect());
    let b = make_file(42, "Inspector B.wav", vec![-2000; 1000]);
    let fixture = Fixture {
        root,
        c,
        ui,
        _engine: engine,
        a,
        b,
    };
    let weak = fixture.ui.as_weak();
    wait_for(&fixture.ui, move || {
        weak.upgrade()
            .is_some_and(|ui| !ui.get_search_workspace_loading() && !ui.get_searching())
    });
    fixture
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.c.shutdown();
        self.ui.hide().unwrap();
    }
}

fn wait_for(ui: &AppWindow, ready: impl Fn() -> bool + 'static) {
    let started = Instant::now();
    let completed = std::rc::Rc::new(std::cell::Cell::new(false));
    let observed = completed.clone();
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(10),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            assert!(
                started.elapsed() < Duration::from_secs(12),
                "selection timed out: {}",
                ui.get_status()
            );
            if ready() && !observed.replace(true) {
                slint::quit_event_loop().unwrap();
            }
        },
    );
    ui.show().unwrap();
    slint::run_event_loop().unwrap();
    timer.stop();
    assert!(
        completed.get(),
        "event loop ended before selection completion"
    );
}

fn bind_displayed(f: &Fixture) -> WaveSource {
    // The Metadata inspector deliberately describes a different file. No editor
    // draft is dirty, so preview admission has no pending database writes.
    *f.c.selected.lock().unwrap() = Some(f.b.clone());
    f.ui.set_selected_id(f.b.id.to_string().into());
    f.ui.set_metadata_dirty(false);
    let mut source = WaveSource::capture(&f.c, &f.a);
    source.bind_local_version().unwrap();
    assert!(f.c.publish_wave_source(&f.ui, &source));
    f.ui.set_waveform_ready(true);
    source
}

fn selection(
    source: WaveSource,
    range: AudioFrameRange,
    revision: u64,
    generation: u64,
) -> Selection {
    Selection {
        timbre_pitch: None,
        source,
        range,
        revision,
        generation,
        cancel: Arc::new(AtomicBool::new(false)),
        render_cancel: Arc::new(AtomicBool::new(false)),
        preview_cancel: Arc::new(AtomicBool::new(false)),
    }
}

#[test]
fn displayed_waveform_drives_slice_and_preview_even_with_another_inspector() {
    isolated("child_displayed_source");
}

#[test]
#[ignore = "isolated Waveform selection source and exact slice regression"]
fn child_displayed_source() {
    let f = fixture();
    bind_displayed(&f);
    let starts = f.c.audio.subscribe_playback_starts();
    f.c.commit_wave_selection(0.2, 0.6);
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        let state = c.slice.lock().unwrap();
        state.ready.is_some() && state.workers == 0
    });
    let selected = f.c.slice.lock().unwrap().selection.clone().unwrap();
    assert_eq!(selected.source.file.id, f.a.id);
    let response =
        f.c.ipc(serde_json::json!({"command":"agent","action":"context"}));
    let range = &response["data"]["selection"];
    assert_eq!(range["range"], serde_json::json!(selected.range));
    assert_eq!(
        audiolib_ipc::asset_id(range["asset_ref"].as_str().unwrap()).unwrap(),
        f.a.id
    );
    assert_eq!(
        (selected.range.start_frame, selected.range.end_frame),
        (200, 600)
    );
    let ready = f.c.slice.lock().unwrap().ready.clone().unwrap();
    assert!(
        ready
            .export_directory
            .starts_with(f.root.canonicalize().unwrap())
    );
    let info = audiolib_audio::probe(&ready.path).unwrap();
    assert_eq!(
        (info.sample_rate, info.channels, info.bit_depth, info.frames),
        (1000, 1, 16, 400)
    );
    let bytes = std::fs::read(&ready.path).unwrap();
    let data = bytes
        .windows(4)
        .position(|part| part == b"data")
        .expect("WAV data chunk");
    let samples: Vec<i16> = bytes[data + 8..data + 8 + 800]
        .chunks_exact(2)
        .map(|sample| i16::from_le_bytes(sample.try_into().unwrap()))
        .collect();
    assert_eq!(samples, (200..600).collect::<Vec<i16>>());
    // PlayRange sets the source range before the deliberately invalid device
    // rejects output. These assertions prove the preview path actually ran.
    let status = f.c.audio.status();
    assert_eq!(status.file_path, Some(PathBuf::from(&f.a.file_path)));
    assert_eq!(status.playback_range, Some(selected.range));
    assert_eq!(status.state, PlaybackState::Error);
    assert!(status.error.is_some());
    assert!(starts.try_iter().next().is_none());
    f.c.enqueue_stop()
        .unwrap()
        .wait(Duration::from_secs(4))
        .unwrap();
    assert!(
        f.c.selection_current(&selected),
        "Stop invalidated the durable selection"
    );
    assert!(f.c.slice.lock().unwrap().ready.is_some());
    assert!(f.ui.get_wave_selection_active());
    let stopped = f.c.audio.status();
    f.c.audio
        .send_and_wait(AudioCommand::Synchronize, Duration::from_secs(4))
        .unwrap();
    assert_eq!(f.c.audio.status().state, PlaybackState::Stopped);
    assert_eq!(f.c.audio.status().play_session_id, stopped.play_session_id);
}

#[test]
fn stop_cancels_deferred_preview_without_losing_selected_range_or_render() {
    isolated("child_stop_admission");
}

#[test]
#[ignore = "isolated Stop versus deferred selection preview admission regression"]
fn child_stop_admission() {
    let f = fixture();
    bind_displayed(&f);
    // Hold admission behind an owned artificial FIFO barrier. The metadata
    // worker has no job to complete it, so Stop necessarily wins the race.
    {
        let mut metadata = f.c.metadata.lock().unwrap();
        metadata.sequence += 1;
    }
    let starts = f.c.audio.subscribe_playback_starts();
    f.c.commit_wave_selection(0.1, 0.3);
    let selected = f.c.slice.lock().unwrap().selection.clone().unwrap();
    f.c.enqueue_stop()
        .unwrap()
        .wait(Duration::from_secs(4))
        .unwrap();
    {
        let mut metadata = f.c.metadata.lock().unwrap();
        metadata.completed = metadata.sequence;
    }
    f.c.metadata_wake.notify_all();
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        let state = c.slice.lock().unwrap();
        state.workers == 0 && state.ready.is_some()
    });
    assert!(selected.preview_cancel.load(Ordering::Acquire));
    assert!(!selected.cancel.load(Ordering::Acquire));
    assert!(!selected.render_cancel.load(Ordering::Acquire));
    assert!(f.c.selection_current(&selected));
    assert!(f.ui.get_wave_selection_active());
    let status = f.c.audio.status();
    assert!(
        status.file_path.is_none(),
        "a cancelled preview still loaded its file"
    );
    assert_eq!(status.play_session_id, 0);
    assert!(starts.try_iter().next().is_none());
}

#[test]
fn switching_source_retires_ranges_and_rejects_seek_until_new_peaks_arrive() {
    isolated("child_switch_before_peaks");
}

#[test]
#[ignore = "isolated source handoff with a delayed Waveform publication"]
fn child_switch_before_peaks() {
    let f = fixture();
    let source = bind_displayed(&f);
    let old = selection(
        source,
        AudioFrameRange::from_seconds(0.2, 0.6, 1000, 1000).unwrap(),
        7,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    f.c.slice.lock().unwrap().selection = Some(old.clone());
    f.ui.set_wave_selection_active(true);
    f.ui.set_wave_selection_preparing(true);
    assert!(!f.c.retire_wave_source(Some(&WaveSource::capture(&f.c, &f.a))));
    assert!(!old.cancel.load(Ordering::Acquire));
    *f.c.latest_selection.lock().unwrap() = Some(SelectionJob {
        id: f.b.id,
        playback: SelectionPlayback::Silent,
        generation: old.generation,
        barrier: 0,
        provider: f.c.provider(),
    });
    f.ui.invoke_seek_play_requested(0.4);
    f.ui.invoke_wave_selection_committed(0.1, 0.5);
    assert_eq!(
        f.c.latest_selection.lock().unwrap().take().unwrap().id,
        f.b.id
    );

    // Hold the event loop until after the click. The old source cannot be
    // reloaded even if the worker has already posted its replacement.
    f.c.queue_waveform(&f.b);
    f.ui.set_audio_ready(true);
    assert!(!f.ui.get_waveform_ready());
    assert!(f.ui.get_wave_selection_identity().is_empty());
    assert!(!f.ui.get_wave_selection_active());
    assert!(!f.ui.get_wave_selection_preparing());
    assert!(old.render_cancel.load(Ordering::Acquire));
    assert!(old.preview_cancel.load(Ordering::Acquire));
    assert!(f.c.slice.lock().unwrap().source.is_none());
    assert!(!f.c.play_wave_selection());
    let generation = f.c.selection_generation.load(Ordering::Acquire);
    f.ui.invoke_seek_play_requested(0.4);
    f.ui.invoke_wave_selection_committed(0.1, 0.5);
    assert_eq!(generation, f.c.selection_generation.load(Ordering::Acquire));
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || weak.unwrap().get_waveform_ready());
    assert!(f.ui.get_waveform_pending_path().is_empty());
    assert!(!f.ui.get_wave_selection_active());
    assert_eq!(
        f.c.slice.lock().unwrap().source.as_ref().unwrap().file.id,
        f.b.id
    );
    f.ui.invoke_wave_selection_committed(0.1, 0.5);
    assert_eq!(
        f.c.slice
            .lock()
            .unwrap()
            .selection
            .as_ref()
            .unwrap()
            .source
            .file
            .id,
        f.b.id
    );
}

#[test]
fn same_source_retains_selection_new_source_invalidates_and_workers_drain() {
    isolated("child_identity_and_workers");
}

#[test]
#[ignore = "isolated selection identity, tiny representation and worker lifetime regression"]
fn child_identity_and_workers() {
    let f = fixture();
    let source = bind_displayed(&f);
    let range = AudioFrameRange {
        start_frame: 1,
        end_frame: 2,
        sample_rate: 192_000,
    };
    let selected = selection(
        source.clone(),
        range,
        7,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    {
        let mut state = f.c.slice.lock().unwrap();
        state.revision = 7;
        state.selection = Some(selected.clone());
    }
    f.ui.set_wave_selection_active(true);
    assert!(!f.c.publish_wave_source(&f.ui, &source));
    assert_eq!(
        f.c.slice
            .lock()
            .unwrap()
            .selection
            .as_ref()
            .unwrap()
            .revision,
        7
    );
    assert!(f.c.slice_needs_original(&f.a, 48_000));
    assert!(!f.c.slice_needs_original(&f.a, 192_000));
    assert!(!f.c.slice_needs_original(&f.b, 48_000));
    f.c.library_generation.fetch_add(1, Ordering::AcqRel);
    assert!(!f.c.selection_current(&selected));
    assert!(
        !f.c.publish_wave_source(&f.ui, &source),
        "stale source was republished"
    );
    let replacement = WaveSource::capture(&f.c, &f.b);
    assert!(f.c.publish_wave_source(&f.ui, &replacement));
    assert!(selected.cancel.load(Ordering::Acquire));
    assert!(f.c.slice.lock().unwrap().selection.is_none());
    assert!(!f.ui.get_wave_selection_active());

    let guard = Worker::new(&f.c);
    let (started, observed_start) = mpsc::sync_channel(1);
    let (finished, observed_finish) = mpsc::sync_channel(1);
    let c = f.c.clone();
    let waiter = std::thread::spawn(move || {
        started.send(()).unwrap();
        c.wait_slice_workers();
        finished.send(()).unwrap();
    });
    observed_start.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(
        observed_finish.recv_timeout(Duration::from_millis(60)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    drop(guard);
    observed_finish
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    waiter.join().unwrap();
    assert_eq!(f.c.slice.lock().unwrap().workers, 0);

    // Server auditions can retain A while a search task restores inspector B.
    // Transport refresh must keep A's selected Waveform, including after Stop,
    // but a confirmed source B must immediately take precedence.
    f.c.remote_mode.store(true, Ordering::Release);
    let mut remote_a = f.a.clone();
    remote_a.file_path = "/server/Sounds/Displayed A.wav".into();
    let mut remote_b = f.b.clone();
    remote_b.file_path = "/server/Sounds/Inspector B.wav".into();
    let path_a = f.root.join("mapped-a-preview.wav");
    let path_b = f.root.join("mapped-b-preview.wav");
    f.c.set_remote_wave_file_for_test(path_a.clone(), remote_a.clone());
    f.c.set_remote_wave_file_for_test(path_b.clone(), remote_b.clone());
    *f.c.selected.lock().unwrap() = Some(remote_b.clone());
    let source_a = WaveSource::capture(&f.c, &remote_a);
    assert!(source_a.remote);
    assert!(f.c.publish_wave_source(&f.ui, &source_a));
    let range = AudioFrameRange {
        start_frame: 200,
        end_frame: 600,
        sample_rate: 1000,
    };
    let current = selection(
        source_a,
        range,
        f.c.slice.lock().unwrap().revision,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    f.c.slice.lock().unwrap().selection = Some(current.clone());
    let status_a = audiolib_audio::PlaybackStatus {
        generation: 10,
        state: PlaybackState::Stopped,
        file_path: Some(path_a),
        sample_rate: 48_000,
        duration: 1.0,
        playback_range: Some(range),
        ..Default::default()
    };
    assert_eq!(
        f.c.waveform_file(&status_a).unwrap().file_path,
        remote_a.file_path
    );
    f.c.selection_generation.fetch_add(1, Ordering::AcqRel);
    assert_eq!(
        f.c.waveform_file(&status_a).unwrap().file_path,
        remote_a.file_path,
        "Stop's admission revision discarded the selected remote Waveform"
    );
    f.c.clear_wave_selection();
    assert_eq!(
        f.c.waveform_file(&status_a).unwrap().file_path,
        remote_b.file_path,
        "clearing a selection did not restore ordinary inspector precedence"
    );
    let active_a = selection(
        current.source.clone(),
        range,
        f.c.slice.lock().unwrap().revision,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    f.c.slice.lock().unwrap().selection = Some(active_a.clone());
    assert!(f.c.selection_current(&active_a));
    let status_b = audiolib_audio::PlaybackStatus {
        generation: 11,
        file_path: Some(path_b),
        playback_range: None,
        ..status_a
    };
    assert_eq!(
        f.c.waveform_file(&status_b).unwrap().file_path,
        remote_b.file_path,
        "a confirmed B source was incorrectly replaced with the old A selection"
    );
}

#[test]
fn source_change_cancels_delayed_original_download_and_refuses_old_ready() {
    isolated("child_remote_invalidation");
}

#[test]
fn same_length_original_change_invalidates_rendered_waveform_and_refuses_slice() {
    isolated("child_local_version_change");
}

#[test]
fn cancelled_completed_drag_copy_cannot_be_republished_by_its_delayed_callback() {
    isolated("child_cancelled_publication_callback");
}

#[test]
#[ignore = "isolated cancellation after copy completion but before UI publication regression"]
fn child_cancelled_publication_callback() {
    let f = fixture();
    bind_displayed(&f);
    f.c.commit_wave_selection(0.2, 0.6);
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        let state = c.slice.lock().unwrap();
        state.ready.is_some() && state.workers == 0
    });
    let (selected, directory) = {
        let mut state = f.c.slice.lock().unwrap();
        state.drag_requested = true;
        (
            state.selection.clone().unwrap(),
            state.ready.as_ref().unwrap().export_directory.clone(),
        )
    };
    f.c.publish_slice_drag(selected.clone());
    // Deliberately do not pump the event loop: the real numbered-file copy has
    // completed, but its UI publication callback is still queued behind Cancel.
    f.c.wait_slice_workers();
    assert!(f.c.drag_busy.load(Ordering::Acquire));
    let unpublished: Vec<_> = std::fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        })
        .collect();
    assert_eq!(
        unpublished.len(),
        1,
        "the real numbered copy was not prepared"
    );
    f.c.cancel_slice_preparation();
    assert!(selected.render_cancel.load(Ordering::Acquire));
    // The cancelled token is visible before any callback runs, so this test can
    // never enter native drag, irrespective of the real mouse button state.
    let c = f.c.clone();
    wait_for(&f.ui, move || !c.drag_busy.load(Ordering::Acquire));
    let state = f.c.slice.lock().unwrap();
    assert!(state.published.is_none());
    assert!(state.ready.is_none());
    assert!(!state.publishing);
    drop(state);
    assert!(
        unpublished.iter().all(|path| !path.exists()),
        "a cancelled delayed callback retained an unaccepted export"
    );
    assert!(std::fs::read_dir(&directory).unwrap().all(|entry| {
        let path = entry.unwrap().path();
        !path.is_file()
            || !path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    }));
    assert_eq!(
        std::fs::read(&f.a.file_path).unwrap(),
        wav(&(0..1000).collect::<Vec<i16>>(), 1000)
    );
}

#[test]
#[ignore = "isolated same-length original replacement versus rendered Waveform regression"]
fn child_local_version_change() {
    let f = fixture();
    let source = bind_displayed(&f);
    assert!(source.local_stamp.is_some());
    source.check_local_version().unwrap();
    let selected = selection(
        source.clone(),
        AudioFrameRange {
            start_frame: 200,
            end_frame: 600,
            sample_rate: 1000,
        },
        f.c.slice.lock().unwrap().revision,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    f.c.slice.lock().unwrap().selection = Some(selected.clone());
    let path = Path::new(&f.a.file_path);
    let old_size = std::fs::metadata(path).unwrap().len();
    let old_time = source.local_stamp.as_ref().unwrap().modified.unwrap();
    // Keep the duration, frame count and byte length identical. An explicit owned
    // timestamp change avoids relying on filesystem clock granularity or sleeps.
    std::fs::write(path, wav(&vec![-1234; 1000], 1000)).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old_time + Duration::from_secs(4))
        .unwrap();
    assert_eq!(std::fs::metadata(path).unwrap().len(), old_size);
    assert!(source.check_local_version().is_err());
    f.ui.set_wave_selection_active(true);
    f.ui.set_wave_selection_preparing(true);
    f.c.prepare_wave_slice(selected.clone());
    let c = f.c.clone();
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        c.slice.lock().unwrap().workers == 0
            && weak
                .upgrade()
                .is_some_and(|ui| !ui.get_wave_selection_preparing())
    });
    assert!(
        f.c.slice.lock().unwrap().ready.is_none(),
        "a slice was prepared from bytes newer than its displayed Waveform"
    );
    assert!(
        f.ui.get_wave_selection_progress()
            .contains("original changed")
    );
    assert!(f.c.audio.status().file_path.is_none());

    let mut refreshed = WaveSource::capture(&f.c, &f.a);
    refreshed.bind_local_version().unwrap();
    assert_ne!(source.key, refreshed.key);
    assert!(f.c.publish_wave_source(&f.ui, &refreshed));
    assert!(selected.cancel.load(Ordering::Acquire));
    assert!(f.c.slice.lock().unwrap().selection.is_none());
}

#[test]
#[ignore = "isolated source-bound delayed original-download cancellation regression"]
fn child_remote_invalidation() {
    let f = fixture();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (requested, observed_request) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    let bytes = wav(&(0..1000).collect::<Vec<i16>>(), 1000);
    let server = std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        Instant::now() < deadline,
                        "original HEAD was never requested"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("accept original request: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut header = Vec::new();
        let mut byte = [0_u8; 1];
        while !header.ends_with(b"\r\n\r\n") {
            assert!(header.len() < 16 * 1024);
            socket.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
        }
        let header = String::from_utf8(header).unwrap();
        assert!(
            header.starts_with("HEAD /api/v1/audio/41/stream?download=1 "),
            "{header}"
        );
        requested.send(()).unwrap();
        released.recv_timeout(Duration::from_secs(8)).unwrap();
        // Cancellation may already have closed the socket. The response merely
        // releases the mock; no original or preview is served after invalidation.
        let _ = write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nETag: \"owned-original\"\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
    });
    f.c.config.lock().unwrap().data_source.server_url = url.clone();
    f.c.remote_mode.store(true, Ordering::Release);
    f.c.remote.lock().unwrap().state = Some(audiolib_remote::CacheState {
        library_id: "wave-selection-library".into(),
        revision: 1,
        database_file: "wave-selection-r1.db".into(),
        server_url: url,
        ..Default::default()
    });
    let mut file = f.a.clone();
    file.file_path = "/sounds/Displayed A.wav".into();
    let mut source = WaveSource::capture(&f.c, &file);
    // The displayed Waveform already has its original identity. Block the export's
    // revalidation so this test cancels an actual in-flight original request.
    source.remote_version = Some(audiolib_remote::OriginalVersion {
        etag: "\"owned-original\"".into(),
        length: file.file_size,
        offline: false,
    });
    assert!(source.remote);
    assert!(f.c.publish_wave_source(&f.ui, &source));
    let selected = selection(
        source,
        AudioFrameRange {
            start_frame: 200,
            end_frame: 600,
            sample_rate: 1000,
        },
        1,
        f.c.selection_generation.load(Ordering::Acquire),
    );
    {
        let mut state = f.c.slice.lock().unwrap();
        state.revision = 1;
        state.selection = Some(selected.clone());
    }
    f.c.prepare_wave_slice(selected.clone());
    let observed_request = std::sync::Mutex::new(observed_request);
    wait_for(&f.ui, move || {
        observed_request.lock().unwrap().try_recv().is_ok()
    });
    f.c.source_generation.fetch_add(1, Ordering::AcqRel);
    f.c.cancel_all_slices();
    assert!(selected.cancel.load(Ordering::Acquire));
    assert!(
        selected.render_cancel.load(Ordering::Acquire),
        "source invalidation left an original download running"
    );
    assert!(!f.c.selection_current(&selected));
    release.send(()).unwrap();
    let c = f.c.clone();
    wait_for(&f.ui, move || c.slice.lock().unwrap().workers == 0);
    server.join().unwrap();
    assert!(f.c.slice.lock().unwrap().ready.is_none());
    assert!(f.c.slice.lock().unwrap().selection.is_none());
    assert!(!f.ui.get_wave_selection_active());
    assert_eq!(f.c.audio.status().play_session_id, 0);
}

#[test]
fn timbre_sidebar_requires_confirmation_and_uses_the_context_file() {
    isolated("child_timbre_sidebar");
}

#[test]
#[ignore = "isolated sidebar and context menu integration"]
fn child_timbre_sidebar() {
    let f = fixture();
    let db = f.c.provider();
    let dir = f.root.join("sounds").join("animals");
    std::fs::create_dir_all(&dir).unwrap();
    let signal = wav(
        &(0..16000)
            .map(|i| (5000. * (i as f32 * 0.15).sin()) as i16)
            .collect::<Vec<_>>(),
        16000,
    );
    // Two distinct source tag spellings, plus one folder fallback with no album tag.
    for (name, library) in [
        ("bird", Some("Animal FX")),
        ("cat", Some("ANIMAL  FX")),
        ("dog", None),
    ] {
        let mut bytes = signal.clone();
        if let Some(tag) = library {
            let mut chunk = b"INFOIPRD".to_vec();
            chunk.extend(((tag.len() + 1) as u32).to_le_bytes());
            chunk.extend(tag.as_bytes());
            chunk.push(0);
            if !chunk.len().is_multiple_of(2) {
                chunk.push(0);
            }
            let mut list = b"LIST".to_vec();
            list.extend((chunk.len() as u32).to_le_bytes());
            list.extend(chunk);
            bytes.splice(36..36, list);
            let len = (bytes.len() - 8) as u32;
            bytes[4..8].copy_from_slice(&len.to_le_bytes());
        }
        std::fs::write(dir.join(format!("{name}.wav")), bytes).unwrap();
    }
    ScanService::new(db.clone())
        .scan(
            &dir,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let folder = db.find_folder_by_path(&dir).unwrap().unwrap();
    let id = || folder.id.to_string().into();
    let path = || folder.path.clone().into();
    let toggle = || f.ui.invoke_sidebar_index_request(false, id(), path());
    let state = || {
        f.ui.invoke_sidebar_index_state(false, id(), path(), f.ui.get_sidebar_index_epoch())
    };
    assert!(!f.ui.get_sidebar_index_enabled());
    toggle();
    assert!(f.ui.get_sidebar_index_prompt().is_empty());
    f.ui.set_sidebar_index_enabled(true);
    f.ui.invoke_sidebar_index_setting(true);
    assert!(f.ui.get_sidebar_index_allowed());
    toggle();
    assert!(f.ui.get_background_blocked());
    f.ui.invoke_sidebar_index_answer(0);
    assert_eq!(state(), 0);
    assert!(db.migrate_timbre(None).unwrap().is_none());
    toggle();
    f.ui.invoke_sidebar_index_answer(1);
    let weak = f.ui.as_weak();
    let current = db.clone();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_index_command_pending()
            && !ui.get_timbre_indexing()
            && current.migrate_timbre(None).unwrap().is_some_and(|idx| {
                let progress = idx.control(audiolib_core::timbre::Action::Status).unwrap();
                progress.folder_id == Some(folder.id) && !progress.running && progress.indexed == 3
            })
    });
    assert_eq!(state(), 1);
    assert!(f.ui.get_timbre_scoped());
    f.ui.invoke_timbre_action(40, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        weak.unwrap().get_timbre_overview().state == 1
    });
    let summary = f.ui.get_timbre_overview();
    assert_eq!(summary.files, "3");
    assert_eq!(summary.folders, "1");
    let scope = f.ui.get_timbre_scopes().row_data(0).unwrap();
    assert!(scope.folder && !scope.inherited);
    f.ui.invoke_manage_timbre_scope(scope.clone(), true);
    assert_eq!(f.ui.get_sidebar_index_prompt().as_str(), folder.path);
    f.ui.invoke_sidebar_index_answer(0);
    assert_eq!(state(), 1);
    assert_eq!(f.ui.get_sidebar_index_target().as_str(), folder.path);
    f.ui.invoke_timbre_action(39, 0);
    assert_eq!(f.ui.get_sidebar_index_target().as_str(), folder.path);
    let sub = dir.join("nested").display().to_string();
    assert_eq!(
        f.ui.invoke_sidebar_index_state(false, "876".into(), sub.clone().into(), 0),
        2
    );
    f.ui.invoke_sidebar_index_request(false, "876".into(), sub.into());
    assert!(f.ui.get_sidebar_index_prompt().is_empty());

    let files = db
        .timbre_sources(None)
        .unwrap()
        .into_iter()
        .map(|s| db.get_audio(s.id).unwrap())
        .collect::<Vec<_>>();
    f.c.replace_result_records(files.clone());
    *f.c.selected.lock().unwrap() = Some(files[0].clone());
    f.ui.set_selected_folder_id(id());
    f.ui.set_selected_folder_path(path());
    f.ui.invoke_file_action_requested(files[1].id.to_string().into(), 30);
    assert!(f.ui.get_sidebar_index_target().is_empty());
    assert!(f.ui.get_timbre_visible() && f.ui.get_timbre_scoped() && !f.ui.get_timbre_only());
    assert!(f.ui.get_timbre_hybrid() && !f.ui.get_timbre_style());
    assert_eq!(f.c.match_context(&f.ui)["query"]["channel"], "auto");
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().kind, 0);
    assert!(
        f.ui.get_timbre_references()
            .row_data(0)
            .unwrap()
            .name
            .contains(&files[1].filename)
    );
    assert_eq!(
        f.c.selected.lock().unwrap().as_ref().unwrap().id,
        files[0].id
    );
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    assert!(
        f.ui.get_timbre_rows().row_count() > 0,
        "{}",
        f.ui.get_timbre_message()
    );
    let located_id = f.ui.get_timbre_rows().row_data(0).unwrap().id;
    let task_count = f.ui.get_search_tasks().row_count();
    f.ui.invoke_timbre_locate_path(located_id.clone());
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        ui.get_search_tasks().row_count() > task_count
            && ui.get_selected_id() == located_id
            && ui.get_selected_row() >= 0
            && !ui.get_searching()
            && !ui.get_task_restoring()
            && ui.get_selected_folder() >= 0
            && !ui.get_folder_counts_pending()
    });
    assert_eq!(f.ui.get_selected_folder_path(), folder.path);
    assert!(!f.ui.get_timbre_visible() && f.ui.get_timbre_tab_open());
    let located_path = f.ui.get_selected_path().to_string();
    f.ui.invoke_audition_requested(f.ui.get_selected_row());
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        c.audio.status().file_path.as_deref() == Some(std::path::Path::new(&located_path))
    });
    f.ui.invoke_stop_requested();
    // Reference preview belongs to the sound tab. A hidden tab must not hijack playback.
    f.ui.invoke_timbre_action(0, 0);
    assert!(f.ui.get_timbre_visible());
    let count = f.ui.get_timbre_total();
    assert!(count > 0);
    let target = files[1].file_path.clone();
    f.ui.invoke_timbre_action(41, 0);
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        c.audio.status().file_path.as_deref() == Some(std::path::Path::new(&target))
    });
    assert_eq!(f.ui.get_timbre_total(), count);
    f.ui.invoke_timbre_action(24, 0);
    let hit = f.ui.get_timbre_rows().row_data(0).unwrap();
    assert!(
        f.ui.get_timbre_folders()
            .iter()
            .any(|r| r.id == id() && r.count == count.to_string())
    );
    f.ui.invoke_timbre_browse(1, id());
    assert_eq!(f.ui.get_timbre_filter(), folder.name);
    f.ui.invoke_timbre_browse(0, "".into());
    f.ui.invoke_timbre_action(39, 0);
    assert!(!f.ui.get_timbre_visible() && f.ui.get_timbre_tab_open());
    f.ui.invoke_timbre_action(0, 0);
    assert_eq!(f.ui.get_timbre_rows().row_data(0).unwrap().id, hit.id);
    f.ui.invoke_theme_apply(
        2,
        "single".into(),
        hit.id.clone(),
        "".into(),
        "Sound matches".into(),
        false,
    );
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_library_busy());
    assert!(f.ui.get_timbre_visible());
    assert!(f.ui.get_timbre_rows().row_data(0).unwrap().favorite);
    assert!(db.get_audio(hit.id.parse().unwrap()).unwrap().favorite);
    f.ui.invoke_manage_timbre_scope(scope.clone(), false);
    assert_eq!(f.ui.get_timbre_scopes().row_count(), 0);
    f.ui.invoke_manage_timbre_scope(scope, true);
    assert!(f.ui.get_sidebar_index_prompt().is_empty());
    f.ui.invoke_index_scope_action(3, "".into());
    assert!(f.ui.get_sidebar_index_prompt().is_empty());
    f.ui.invoke_index_scope_action(4, "".into());
    assert!(f.ui.get_index_all_warning());
    f.ui.invoke_sidebar_index_answer(0);
    assert!(!f.ui.get_index_command_pending());
    for kind in [1, 2] {
        f.ui.invoke_index_scope_action(kind, "".into());
        let weak = f.ui.as_weak();
        wait_for(&f.ui, move || {
            weak.unwrap().get_index_candidates().row_count() > 0
        });
        let candidates = f.ui.get_index_candidates();
        assert_eq!(candidates.row_count(), 1);
        let row = candidates.row_data(0).unwrap();
        if kind == 2 {
            assert_eq!(row.name.to_lowercase(), "animal fx");
            assert_eq!(row.count.as_str(), "2");
        }
        assert!(!row.covered);
        f.ui.invoke_add_index_scope(0);
        assert!(f.ui.get_index_candidates().row_data(0).unwrap().covered);
        assert!(!f.ui.get_index_command_pending());
    }
    f.ui.invoke_index_scope_action(0, "".into());
    assert_eq!(f.ui.get_timbre_scopes().row_count(), 3);
    f.ui.invoke_index_scope_action(3, "".into());
    assert!(!f.ui.get_sidebar_index_prompt().is_empty());
    assert!(!f.ui.get_index_all_warning());
    f.ui.invoke_sidebar_index_answer(1);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_index_command_pending() && !ui.get_timbre_indexing()
    });
    let progress = db
        .timbre(None)
        .unwrap()
        .control(audiolib_core::timbre::Action::Status)
        .unwrap();
    assert_eq!(
        (progress.scope_count, progress.checked, progress.updated),
        (3, 3, 0)
    );
    let rows = f.ui.get_timbre_scopes().iter().collect::<Vec<_>>();
    for row in rows {
        f.ui.invoke_manage_timbre_scope(row, false);
    }
    f.ui.invoke_timbre_action(1, 0);
    assert_eq!(state(), 0);
    assert_eq!(
        db.timbre(None)
            .unwrap()
            .control(audiolib_core::timbre::Action::Status)
            .unwrap()
            .indexed,
        3
    );

    let album = db.get_album(files[0].album_id.unwrap()).unwrap();
    f.ui.invoke_sidebar_index_request(true, album.id.to_string().into(), album.name.clone().into());
    f.ui.invoke_sidebar_index_answer(1);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_index_command_pending() && !ui.get_timbre_indexing()
    });
    assert_eq!(
        f.ui.invoke_sidebar_index_state(true, album.id.to_string().into(), album.name.into(), 0),
        1
    );
    assert_eq!(state(), 0);
    assert!(f.ui.get_timbre_album_scope());
    let album_scope = f.ui.get_timbre_scopes().row_data(0).unwrap();
    assert!(!album_scope.folder);
    f.ui.invoke_manage_timbre_scope(album_scope, false);
    assert!(f.ui.get_sidebar_index_target().is_empty());
    assert!(!f.ui.get_timbre_album_scope());
    f.ui.invoke_timbre_action(1, 0);
    toggle();
    f.c.set_sidebar_library(&f.ui, "another-library".into());
    assert_eq!(f.ui.get_timbre_scopes().row_count(), 0);
    f.ui.invoke_sidebar_index_answer(1);
    assert!(!f.ui.get_timbre_visible());
    assert!(!f.ui.get_index_command_pending());
}

#[test]
fn timbre_locate_reveals_nested_folder_and_later_pages() {
    isolated("child_timbre_locate");
}

#[test]
#[ignore = "isolated sound tab navigation"]
fn child_timbre_locate() {
    let f = fixture();
    let db = f.c.provider();
    let sounds = f.root.join("sounds");
    let dir = sounds.join("Z-Pack").join("Fire").join("Spells");
    std::fs::create_dir_all(&dir).unwrap();
    let signal = wav(
        &(0..16000)
            .map(|i| (5000. * (i as f32 * 0.15).sin()) as i16)
            .collect::<Vec<_>>(),
        16000,
    );
    let target = dir.join("Magic.wav");
    let reference = f.root.join("reference.wav");
    for path in [&target, &reference] {
        std::fs::write(path, &signal).unwrap();
    }
    let scan = || {
        ScanService::new(db.clone())
            .scan(
                &sounds,
                &ScanOptions::default(),
                &ScanCancellation::default(),
                |_| {},
            )
            .unwrap()
    };
    scan();
    db.timbre(None)
        .unwrap()
        .build(
            db.as_ref(),
            |s| Ok(std::fs::File::open(&s.path)?),
            &AtomicBool::new(false),
        )
        .unwrap();
    // Keep the acoustic index tiny while making the target land below the fold in both panes.
    let clip = wav(&[0; 128], 16000);
    for n in 0..275 {
        std::fs::write(dir.join(format!("A-{n:03}.wav")), &clip).unwrap();
    }
    for n in 0..32 {
        let sibling = sounds.join(format!("A-{n:02}"));
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(sibling.join("Magic.wav"), &clip).unwrap();
    }
    scan();
    let folder = db.find_folder_by_path(&dir).unwrap().unwrap();
    let file = db.find_audio_by_path(&target).unwrap().unwrap();
    f.ui.window().set_size(slint::LogicalSize::new(1300., 800.));
    f.ui.invoke_timbre_drop(reference.display().to_string().into());
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    let id = slint::SharedString::from(file.id.to_string());
    assert!(
        f.ui.get_timbre_rows().iter().any(|r| r.id == id),
        "{}",
        f.ui.get_timbre_message()
    );
    let count = f.ui.get_search_tasks().row_count();
    for (i, paged) in [true, false].into_iter().enumerate() {
        {
            let mut table = f.c.audio_table.lock().unwrap();
            table.pagination_enabled = paged;
            table.page_size = 100;
            table.order_by = SortOrder::Filename;
            table.descending = false;
        }
        f.ui.set_pagination_enabled(paged);
        f.ui.invoke_timbre_locate_path(id.clone());
        let weak = f.ui.as_weak();
        // As in the paging tests, the system-time backend does not draw. Measure
        // both virtual lists on publication so the viewport restore can complete.
        let measured = std::cell::Cell::new((0, 0));
        let start = Instant::now();
        wait_for(&f.ui, move || {
            let ui = weak.unwrap();
            let counts = (ui.get_rows().row_count(), ui.get_folders().row_count());
            if !ui.get_timbre_visible() && measured.replace(counts) != counts {
                for key in ["AppWindow::result-list", "AppWindow::folder-list"] {
                    let _ = i_slint_backend_testing::ElementHandle::find_by_element_id(&ui, key)
                        .next()
                        .map(|list| list.size());
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(11),
                "paged={paged} counts={counts:?} selected=({}, {}) restoring={} tree-ready={} pending={} status={}",
                ui.get_selected_row(),
                ui.get_selected_folder(),
                ui.get_task_restoring(),
                ui.get_can_locate_folder(),
                ui.get_locate_match_task(),
                ui.get_status()
            );
            !ui.get_timbre_visible()
                && !ui.get_searching()
                && !ui.get_task_restoring()
                && !ui.get_folder_counts_pending()
                && ui.get_selected_folder() >= 0
                && ui.get_selected_row() >= 0
                && ui.get_locate_match_task().is_empty()
        });
        assert_eq!(f.ui.get_search_tasks().row_count(), count + i + 1);
        assert_eq!(f.ui.get_selected_folder_path(), folder.path);
        assert_eq!(f.ui.get_selected_id(), id);
        assert_eq!(f.ui.get_selected_row(), 75);
        assert_eq!(f.c.request.lock().unwrap().offset, 200);
        assert_eq!(f.ui.get_rows().row_data(75).unwrap().id, id);
        assert!(f.ui.get_task_result_scroll_y() < 0.);
        assert!(f.ui.get_task_folder_scroll_y() < 0.);
        assert!(
            f.ui.get_folders()
                .iter()
                .any(|r| r.name == "Fire" && r.expanded)
        );
        f.ui.invoke_timbre_action(0, 0);
        assert!(f.ui.get_timbre_visible());
        assert!(f.ui.get_timbre_rows().iter().any(|r| r.id == id));
    }
}

#[test]
fn timbre_defaults_to_hybrid_but_keeps_daw_and_manual_choices() {
    isolated("child_timbre_channels");
}

#[test]
#[ignore = "isolated acoustic channel selection"]
fn child_timbre_channels() {
    use audiolib_core::timbre::{DIMS, Feature};

    let f = fixture();
    let ui = &f.ui;
    let descriptor = Feature {
        values: vec![255; DIMS],
        tone: [255; 8],
        duration_ms: 1000,
        peak_hz: 0,
    };
    f.c.timbre_import(ui, vec![descriptor]).unwrap();
    assert_eq!(f.c.match_context(ui)["query"]["channel"], "dsp384");
    ui.invoke_timbre_action(1, 0);
    ui.invoke_timbre_action(0, 0);
    assert!(ui.get_timbre_hybrid() && !ui.get_timbre_style());

    for channel in [0, 1] {
        ui.invoke_timbre_action(30, channel);
        ui.invoke_timbre_action(39, 0);
        ui.invoke_timbre_action(0, 0);
        assert!(!ui.get_timbre_hybrid());
        assert_eq!(ui.get_timbre_style(), channel == 1);
        ui.invoke_timbre_action(1, 0);
        ui.invoke_timbre_action(0, 0);
        assert!(ui.get_timbre_hybrid() && !ui.get_timbre_style());
    }
}

#[test]
fn timbre_search_selects_a_variant_and_prepares_the_exact_slice() {
    isolated("child_timbre_search");
}
#[test]
#[ignore = "isolated acoustic selection / desktop Waveform integration"]
fn child_timbre_search() {
    let f = fixture();
    let sounds = f.root.join("sounds");
    let reference = f.root.join("reference.wav");
    let signal = |n: usize| -> Vec<i16> {
        (0..n * 24000)
            .map(|i| {
                if (2000..13500).contains(&(i % 24000)) {
                    let hz = if i / 24000 == 1 { 880. } else { 442. };
                    (5000. * (i as f32 * std::f32::consts::TAU * hz / 16000.).sin()) as i16
                } else {
                    0
                }
            })
            .collect()
    };
    std::fs::write(&reference, wav(&signal(1), 16000)).unwrap();
    std::fs::write(sounds.join("variations.wav"), wav(&signal(3), 16000)).unwrap();
    let db = f.c.provider();
    ScanService::new(db.clone())
        .scan(
            &sounds,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    f.ui.invoke_timbre_drop(reference.display().to_string().into());
    assert!(f.ui.get_timbre_visible());
    assert!(f.ui.get_timbre_hybrid());
    assert!(f.ui.get_timbre_references().row_count() > 0);
    // The tab stays visible behind the favorite dialog, which owns input.
    let references = f.ui.get_timbre_references().row_count();
    f.ui.set_theme_stage(1);
    f.ui.invoke_timbre_drop(sounds.join("variations.wav").display().to_string().into());
    assert_eq!(f.ui.get_timbre_references().row_count(), references);
    f.ui.set_theme_stage(0);
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().kind, 2);
    f.ui.invoke_timbre_action(41, 0);
    let c = f.c.clone();
    let file = reference.clone();
    wait_for(&f.ui, move || {
        c.audio.status().file_path.as_ref() == Some(&file)
    });
    f.ui.invoke_timbre_action(24, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        !weak.upgrade().unwrap().get_timbre_coverage().is_empty()
    });
    f.ui.invoke_timbre_action(11, 0);
    let idx = db.timbre(None).unwrap();
    wait_for(&f.ui, move || {
        let p = idx.control(audiolib_core::timbre::Action::Status).unwrap();
        !p.running && p.indexed == 3
    });
    // The three events of one source appear as three rows, but count only once.
    f.ui.set_timbre_grouped(false);
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    let clips = f.ui.get_timbre_rows();
    assert_eq!(
        clips.iter().filter(|r| r.name == "variations.wav").count(),
        3
    );
    let files = clips
        .iter()
        .map(|r| r.id.to_string())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(f.ui.get_timbre_total() as usize, files.len());
    let folder = db.find_folder_by_path(&sounds).unwrap().unwrap();
    assert!(
        f.ui.get_timbre_folders()
            .iter()
            .any(|r| r.id == folder.id.to_string() && r.count == files.len().to_string())
    );
    f.ui.set_timbre_grouped(true);
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.upgrade().unwrap().get_timbre_busy());
    let row =
        f.ui.get_timbre_rows()
            .row_data(0)
            .unwrap_or_else(|| panic!("{}", f.ui.get_timbre_message()));
    assert_eq!(row.name, "variations.wav");
    f.ui.invoke_timbre_action(31, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.upgrade().unwrap().get_timbre_busy());
    let n = f.ui.get_timbre_rows().row_count();
    assert_eq!(
        f.ui.get_timbre_stars().row_count(),
        n,
        "{}",
        f.ui.get_timbre_message()
    );
    let prior_stars = f.ui.get_timbre_stars();
    let prior_links = f.ui.get_timbre_links();
    f.ui.invoke_timbre_rotate(0.8, 0.3);
    let stars = f.ui.get_timbre_stars();
    assert_eq!(stars, prior_stars);
    assert_eq!(prior_links, f.ui.get_timbre_links());
    assert_eq!(prior_links.row_count(), n);
    for star in stars.iter() {
        for edge in prior_links.row_data(star.row as usize).unwrap().iter() {
            assert_eq!((edge.x1, edge.y1), (star.px, star.py));
            assert!(
                stars.iter().any(
                    |other| other.row != star.row && (edge.x2, edge.y2) == (other.px, other.py)
                )
            );
        }
    }
    let first = (0..n)
        .filter_map(|i| stars.row_data(i))
        .find(|s| s.row == 0)
        .unwrap();
    assert!(first.px.is_finite() && first.py.is_finite());
    f.ui.invoke_timbre_action(20, first.row);
    assert_eq!(f.ui.get_timbre_variants(), 3);
    let c = f.c.clone();
    wait_for(&f.ui, move || {
        let s = c.slice.lock().unwrap();
        s.ready.is_some() && s.workers == 0
    });
    let first = f.c.slice.lock().unwrap().selection.clone().unwrap();
    assert_eq!(first.source.file.filename, "variations.wav");
    assert_eq!(f.ui.get_selected_name(), "variations.wav");
    let s = f.c.slice.lock().unwrap().ready.clone().unwrap();
    let audio = audiolib_audio::probe(&s.path).unwrap();
    assert_eq!(
        audio.frames,
        first.range.end_frame - first.range.start_frame
    );
    assert_eq!(f.c.audio.status().playback_range, Some(first.range));
    let playing = f.c.audio.status();
    f.ui.invoke_timbre_action(39, 0);
    f.ui.invoke_timbre_action(0, 0);
    assert_eq!(f.ui.get_selected_name(), "variations.wav");
    assert_eq!(f.ui.get_timbre_selected(), 0);
    assert_eq!(f.c.audio.status().generation, playing.generation);
    assert_eq!(f.c.audio.status().play_session_id, playing.play_session_id);
    assert_eq!(f.c.audio.status().playback_range, Some(first.range));
    f.ui.invoke_timbre_action(22, 0);
    let c = f.c.clone();
    let rev = first.revision;
    wait_for(&f.ui, move || {
        let state = c.slice.lock().unwrap();
        state.selection.as_ref().is_some_and(|s| s.revision > rev)
            && state.ready.is_some()
            && state.workers == 0
    });
    let next = f.c.slice.lock().unwrap().selection.clone().unwrap();
    assert_ne!(next.range, first.range);
    f.ui.set_timbre_mode(5);
    f.ui.set_timbre_transpose(true);
    f.ui.invoke_timbre_action(26, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.upgrade().unwrap().get_timbre_busy());
    assert!(f.ui.get_timbre_back());
    assert!(
        f.ui.get_timbre_references()
            .row_data(0)
            .unwrap()
            .name
            .contains("variations.wav")
    );
    assert!(
        (0..f.ui.get_timbre_rows().row_count()).all(|i| f
            .ui
            .get_timbre_rows()
            .row_data(i)
            .unwrap()
            .name
            != "variations.wav")
    );
    f.ui.invoke_timbre_action(27, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.upgrade().unwrap().get_timbre_busy());
    assert!(
        f.ui.get_timbre_references()
            .row_data(0)
            .unwrap()
            .name
            .contains("reference.wav")
    );
    assert!(!f.ui.get_timbre_back());
    assert_eq!(
        f.ui.get_timbre_rows().row_data(0).unwrap().name,
        "variations.wav"
    );
    f.ui.invoke_timbre_action(28, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.upgrade().unwrap().get_timbre_busy());
    assert!(f.ui.get_timbre_back());
    f.ui.invoke_timbre_action(30, 1);
    assert!(f.ui.get_timbre_style());
    assert_eq!(f.ui.get_timbre_stars().row_count(), 0);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    assert!(f.ui.get_timbre_references().row_count() > 0);
    f.ui.invoke_timbre_action(30, 0);
    f.ui.invoke_timbre_action(5, 0);
    f.ui.invoke_timbre_action(4, 0);
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().kind, 1);
    f.ui.invoke_timbre_action(41, 0);
    let c = f.c.clone();
    let expected = next.range;
    wait_for(&f.ui, move || {
        c.audio.status().playback_range == Some(expected)
    });
    assert!(f.ui.get_timbre_references().row_count() > 0);
    f.ui.invoke_timbre_action(6, 0);
    f.ui.invoke_timbre_action(7, 0);
    assert!(!f.ui.get_timbre_busy());
    for i in 0..16 {
        f.ui.invoke_timbre_drop(
            sounds
                .join(format!("sample-{i}.wav"))
                .display()
                .to_string()
                .into(),
        );
    }
    assert_eq!(f.ui.get_timbre_references().row_count(), 16);
    f.ui.invoke_timbre_action(42, 0);
    assert_eq!(f.ui.get_timbre_references().row_count(), 15);
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().kind, 2);
    f.ui.invoke_timbre_action(42, 15);
    assert_eq!(f.ui.get_timbre_references().row_count(), 15);
    // Read the same index through Library Manager, with no search tab ownership.
    f.c.reset_timbre();
    assert!(f.ui.get_timbre_references().row_count() == 0);
    assert!(!f.ui.get_timbre_visible());
    f.ui.set_library_visible(true);
    f.ui.set_sm_selected(0);
    f.ui.set_sm_local_page(0);
    assert!(f.ui.get_index_manager_open());
    f.ui.invoke_index_management(0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_inventory_loading() && ui.get_index_inventory().folders.row_count() > 0
    });
    assert!(
        f.ui.get_index_inventory()
            .folders
            .iter()
            .any(|r| r.path == folder.path.as_str())
    );
    f.ui.set_sm_local_page(1);
    f.ui.invoke_index_management(0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_inventory_loading() && ui.get_index_inventory().cached
    });
    let before = db.timbre_inventory(None, &[]).unwrap().coverage;
    assert!(before.files > 0);
    f.ui.invoke_index_management(1);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_inventory_loading());
    let report = f.ui.get_index_inventory();
    assert!(report.error.is_empty() && !report.cached);
    assert_eq!(db.timbre_inventory(None, &[]).unwrap().coverage, before);
    assert!(!f.ui.get_timbre_visible());
}

#[test]
#[ignore = "requires an explicitly configured local Style 128 encoder"]
fn joint_timbre_build_pauses_and_resumes_the_selected_folder() {
    isolated("child_joint_timbre_build");
}

#[test]
#[ignore = "isolated child, CUDA/CPU style pack required"]
fn child_joint_timbre_build() {
    let f = fixture();
    let db = f.c.provider();
    let folder = f.root.join("sounds").join("joint");
    std::fs::create_dir_all(&folder).unwrap();
    let wave = wav(
        &(0..48000)
            .map(|i| (2000. * (i as f32 * 0.17).sin()) as i16)
            .collect::<Vec<_>>(),
        16000,
    );
    for i in 0..4 {
        std::fs::write(folder.join(format!("test-{i}.wav")), &wave).unwrap();
    }
    ScanService::new(db.clone())
        .scan(
            &folder,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let id = db.find_folder_by_path(&folder).unwrap().unwrap().id;
    f.ui.invoke_timbre_action(0, 0);
    f.ui.set_selected_folder_id(id.to_string().into());
    f.ui.set_selected_folder_path(folder.display().to_string().into());
    f.ui.set_timbre_scoped(true);
    f.ui.invoke_timbre_action(32, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || weak.unwrap().get_style_indexing());
    f.ui.invoke_timbre_action(12, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        ui.get_style_paused() && !ui.get_index_command_pending()
    });
    f.ui.invoke_timbre_action(1, 0);
    f.ui.invoke_timbre_action(0, 0);
    assert!(f.ui.get_style_paused());
    f.ui.invoke_timbre_action(13, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || {
        let ui = weak.unwrap();
        !ui.get_style_indexing() && !ui.get_timbre_indexing()
    });
    let index = db.timbre(None).unwrap();
    let p = index
        .control(audiolib_core::timbre::Action::Status)
        .unwrap();
    assert_eq!(p.folder_id, Some(id));
    assert_eq!((p.total, p.checked, p.indexed), (4, 4, 4));
    assert_eq!(
        index.style_status().unwrap().indexed,
        4,
        "{}",
        f.ui.get_style_coverage()
    );
    assert_eq!(f.ui.get_timbre_fraction(), 1.);
    assert_eq!(f.ui.get_style_fraction(), 1.);
    // Leave an incomplete custom DSP preset, then switch to Style with a folder filter.
    f.ui.set_timbre_mode(5);
    f.ui.set_timbre_overall_weight(0.);
    f.ui.set_timbre_colour_weight(0.);
    f.ui.set_timbre_movement_weight(0.);
    f.ui.set_timbre_envelope_weight(0.);
    f.ui.set_timbre_pitch_weight(0.);
    f.ui.invoke_timbre_action(30, 1);
    f.ui.invoke_timbre_drop(folder.join("test-0.wav").display().to_string().into());
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    assert_eq!(
        f.ui.get_timbre_rows().row_count(),
        4,
        "{}",
        f.ui.get_timbre_message()
    );
    f.c.reset_timbre();
}

#[test]
fn timbre_scan_opt_in_hybrid_album_and_feedback() {
    isolated("child_assisted_timbre");
}
#[test]
#[ignore = "isolated child"]
fn child_assisted_timbre() {
    let f = fixture();
    let dir = f.root.join("sounds").join("opt");
    std::fs::create_dir_all(&dir).unwrap();
    let signal = wav(
        &(0..16000)
            .map(|i| (5000. * (i as f32 * 0.15).sin()) as i16)
            .collect::<Vec<_>>(),
        16000,
    );
    for name in ["water", "tone", "sound"] {
        std::fs::write(dir.join(format!("{name}.wav")), &signal).unwrap();
    }
    let db = f.c.provider();
    f.ui.invoke_prepare_scan(0, dir.display().to_string().into());
    assert!(!f.ui.get_scan_dsp() && !f.ui.get_scan_style());
    f.ui.invoke_scan_requested(f.ui.get_scan_path());
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_scanning());
    assert!(db.migrate_timbre(None).unwrap().is_none());
    f.ui.invoke_prepare_scan(0, dir.display().to_string().into());
    f.ui.set_scan_dsp(true);
    f.ui.invoke_scan_requested(f.ui.get_scan_path());
    let db2 = db.clone();
    wait_for(&f.ui, move || {
        db2.migrate_timbre(None).unwrap().is_some_and(|idx| {
            idx.control(audiolib_core::timbre::Action::Status)
                .unwrap()
                .indexed
                == 3
        })
    });
    assert!(f.ui.get_timbre_visible() && !f.ui.get_scan_dsp());
    let file = db
        .timbre_sources(None)
        .unwrap()
        .into_iter()
        .find(|s| s.path.ends_with("water.wav"))
        .unwrap();
    let album = db.get_audio(file.id).unwrap().album_id.unwrap();
    f.ui.set_album_filter_id(album.to_string().into());
    f.ui.set_album_filter(db.get_album(album).unwrap().name.into());
    f.ui.set_timbre_album_scope(true);
    f.ui.set_timbre_only(true);
    f.ui.set_timbre_keyword("water".into());
    f.ui.invoke_timbre_action(30, 2);
    f.ui.invoke_timbre_drop(dir.join("tone.wav").display().to_string().into());
    f.ui.invoke_timbre_action(2, 0);
    assert!(f.ui.get_reference_dialog());
    for name in ["a.wav", "b.wav", "a.wav"] {
        f.ui.invoke_timbre_drop(dir.join(name).display().to_string().into());
    }
    f.ui.invoke_reference_edit(7, 1);
    assert_eq!(f.ui.get_reference_draft().row_count(), 3);
    assert_eq!(f.ui.get_reference_draft().row_data(0).unwrap().role, 0);
    assert_eq!(f.ui.get_reference_draft().row_data(2).unwrap().role, 1);
    f.ui.invoke_reference_edit(4, 1);
    assert_eq!(f.ui.get_reference_draft().row_data(1).unwrap().role, -1);
    f.ui.invoke_timbre_drop(dir.join("c.wav").display().to_string().into());
    f.ui.invoke_reference_edit(7, -1);
    assert_eq!(f.ui.get_reference_draft().row_data(2).unwrap().role, 1);
    assert_eq!(f.ui.get_reference_draft().row_data(3).unwrap().role, -1);
    f.ui.invoke_reference_edit(0, 0);
    assert_eq!(f.ui.get_timbre_references().row_count(), 1);
    f.ui.invoke_timbre_action(2, 0);
    f.ui.invoke_reference_edit(4, 0);
    f.ui.invoke_reference_edit(2, 0);
    assert!(f.ui.get_reference_dialog());
    f.ui.invoke_reference_edit(6, 0);
    f.ui.invoke_reference_edit(2, 0);
    assert!(!f.ui.get_reference_dialog());
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().role, 1);
    f.ui.invoke_timbre_action(43, 0);
    assert_eq!(f.ui.get_timbre_references().row_data(0).unwrap().role, 0);
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    assert_eq!(
        f.ui.get_timbre_rows().row_count(),
        3,
        "{}",
        f.ui.get_timbre_message()
    );
    assert_eq!(
        f.ui.get_timbre_rows().row_data(0).unwrap().name,
        "water.wav"
    );
    let ctx = || {
        f.c.ipc(serde_json::json!({"command":"agent","action":"context"}))["data"].clone()
    };
    let before = ctx();
    assert_eq!(before["active_view"], "similarity");
    assert_eq!(before["similarity"]["query"]["scope"]["album_id"], album);
    assert_eq!(before["similarity"]["query"]["keyword"], "water");
    assert_eq!(before["similarity"]["visible_count"], 3);
    assert!(!before["similarity"].to_string().contains("tone.wav"));
    f.ui.invoke_timbre_browse(3, album.to_string().into());
    f.ui.set_match_filter_draft(crate::MatchFilterInput {
        channels: 2,
        ..Default::default()
    });
    f.ui.invoke_match_filter_applied(false);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    assert_eq!(f.ui.get_timbre_total(), 3);
    let scoped = ctx();
    assert_eq!(scoped["similarity"]["result_scope"]["album_id"], album);
    assert_eq!(scoped["similarity"]["filters"]["channels"], 2);
    assert_eq!(scoped["request"], before["request"]);
    f.ui.set_match_filter_draft(crate::MatchFilterInput {
        minimum: "2".into(),
        maximum: "1".into(),
        ..Default::default()
    });
    f.ui.invoke_match_filter_applied(false);
    assert!(!f.ui.get_match_filter_error().is_empty());
    assert_eq!(ctx()["similarity"]["filters"]["channels"], 2);
    f.ui.invoke_match_filter_applied(true);
    f.ui.invoke_timbre_browse(0, "".into());
    assert_eq!(f.ui.get_timbre_rows().row_count(), 3);
    let original_ids =
        f.ui.get_timbre_rows()
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>();
    let first_id =
        f.ui.get_timbre_rows()
            .row_data(0)
            .unwrap()
            .id
            .parse()
            .unwrap();
    f.ui.set_match_filter_draft(crate::MatchFilterInput {
        favorites: true,
        ..Default::default()
    });
    f.ui.invoke_match_filter_applied(false);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    f.c.publish_favorite_row(&f.ui, first_id, true);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 1);
    f.c.publish_favorite_row(&f.ui, first_id, false);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    let batch = original_ids
        .iter()
        .map(|id| (id.parse::<i64>().unwrap(), true))
        .collect();
    f.c.publish_match_favorites(&f.ui, &batch);
    let applied = f.ui.get_timbre_rows();
    assert_eq!(
        applied.iter().map(|row| row.id).collect::<Vec<_>>(),
        original_ids
    );
    assert!(applied.iter().all(|row| row.favorite));
    f.c.publish_match_favorites(&f.ui, &batch);
    assert_eq!(applied, f.ui.get_timbre_rows());
    let removed = original_ids
        .iter()
        .map(|id| (id.parse::<i64>().unwrap(), false))
        .collect();
    f.c.publish_match_favorites(&f.ui, &removed);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    f.ui.invoke_match_filter_applied(true);
    assert_eq!(
        f.ui.get_timbre_rows().row_data(0).unwrap().name,
        "water.wav"
    );
    f.ui.set_timbre_selected(0);
    f.ui.invoke_timbre_action(2, 0);
    f.ui.invoke_reference_edit(2, 0);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 3);
    f.ui.invoke_timbre_action(35, 1);
    assert_eq!(f.ui.get_timbre_result_roles().row_data(1), Some(1));
    f.ui.invoke_timbre_action(36, 1);
    assert_eq!(f.ui.get_timbre_result_roles().row_data(1), Some(-1));
    f.ui.invoke_timbre_action(36, 1);
    assert_eq!(f.ui.get_timbre_references().row_count(), 1);
    f.ui.invoke_timbre_action(36, 0);
    assert!(!f.ui.get_timbre_feedback().is_empty());
    f.ui.invoke_timbre_action(6, 0);
    let weak = f.ui.as_weak();
    wait_for(&f.ui, move || !weak.unwrap().get_timbre_busy());
    assert_eq!(f.ui.get_timbre_rows().row_count(), 2);
    f.ui.invoke_timbre_action(37, 0);
    assert!(f.ui.get_timbre_feedback().is_empty());
    // A valid but different album cannot silently retarget the search or build.
    f.ui.invoke_timbre_action(39, 0);
    f.ui.set_album_filter_id((album + 1).to_string().into());
    f.ui.invoke_timbre_action(0, 0);
    assert!(f.ui.get_match_scope_changed());
    f.ui.invoke_timbre_action(6, 0);
    assert!(!f.ui.get_timbre_busy());
    f.ui.invoke_timbre_action(11, 0);
    assert!(!f.ui.get_index_command_pending());
    f.ui.invoke_timbre_action(39, 0);
    f.ui.set_album_filter_id(album.to_string().into());
    f.ui.set_album_filter_unavailable(true);
    f.ui.invoke_timbre_action(0, 0);
    assert!(f.ui.get_timbre_album_scope() && f.ui.get_timbre_only());
    f.ui.invoke_timbre_action(6, 0);
    assert!(!f.ui.get_timbre_busy());
    assert_eq!(f.ui.get_timbre_rows().row_count(), 2);
    f.ui.invoke_timbre_action(11, 0);
    assert!(!f.ui.get_index_command_pending());
    f.ui.set_timbre_album_scope(false);
    f.ui.set_timbre_scoped(true);
    f.ui.set_selected_folder_id("".into());
    f.ui.invoke_timbre_action(39, 0);
    f.ui.invoke_timbre_action(0, 0);
    f.ui.invoke_timbre_action(6, 0);
    assert!(f.ui.get_timbre_scoped() && !f.ui.get_timbre_busy());
    // A hidden favorite refresh must not start a projection or lose the drop
    // which reopens the tab. The old results are discarded by that drop.
    f.ui.set_match_filter_draft(crate::MatchFilterInput {
        favorites: true,
        ..Default::default()
    });
    f.ui.invoke_match_filter_applied(false);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    f.ui.invoke_timbre_action(31, 0);
    assert!(f.ui.get_timbre_map());
    f.ui.invoke_timbre_action(39, 0);
    f.c.publish_match_favorites(&f.ui, &batch);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 2);
    assert!(!f.ui.get_timbre_busy());
    let incoming = f.root.join("next-reference.wav");
    std::fs::write(&incoming, &signal).unwrap();
    let references = f.ui.get_timbre_references().row_count();
    f.ui.invoke_timbre_drop(incoming.display().to_string().into());
    assert_eq!(f.ui.get_timbre_references().row_count(), references + 1);
    assert_eq!(f.ui.get_timbre_rows().row_count(), 0);
    f.ui.invoke_timbre_action(1, 0);
    f.ui.invoke_prepare_scan(0, dir.display().to_string().into());
    assert!(!f.ui.get_scan_dsp() && !f.ui.get_scan_style());
    f.c.reset_timbre();
}
