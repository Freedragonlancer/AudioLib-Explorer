//! Select the Windows renderer before Slint creates its event loop.
use crate::{AppWindow, SOFTWARE_RENDERER_FLAG};
use anyhow::{Result, ensure};
use slint::ComponentHandle;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(i32)]
enum Mode {
    Auto,
    Gpu,
    Software,
}

impl Mode {
    fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path).as_deref().map(str::trim) {
            Ok("auto") => Self::Auto,
            Ok("gpu") => Self::Gpu,
            Ok("software") => Self::Software,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && option_env!("AUDIOLIB_WINDOWS_PREVIEW").is_some() =>
            {
                Self::Auto
            }
            _ => Self::Software,
        }
    }

    // Keep this boot preference alongside settings.json, independent of library saves.
    fn save(self, path: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        file.write_all(match self {
            Self::Auto => b"auto",
            Self::Gpu => b"gpu",
            Self::Software => b"software",
        })?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

// Test an actual frame in a disposable child. A failed graphics driver must not
// take down the parent or acquire a lock on the user's library.
fn probe() -> Result<()> {
    let dir = tempfile::Builder::new()
        .prefix("audiolib-render-")
        .tempdir()?;
    let frame = dir.path().join("frame.png");
    let settings = serde_json::json!({
        "active_database":dir.path().join("library.db"),
        "playback":{"volume":0.0}, "allowed_scan_roots":[], "data_source":{"mode":"local"}
    });
    std::fs::write(dir.path().join("settings.json"), settings.to_string())?;
    let mut child = Command::new(std::env::current_exe()?)
        .env("AUDIOLIB_DATA_DIR", dir.path())
        .env("SLINT_BACKEND", "winit-femtovg")
        .args([
            "--smoke-ui",
            "--verify-gpu",
            "--smoke-delay-ms",
            "600",
            "--screenshot",
        ])
        .arg(&frame)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "GPU probe exited with {status}");
            break;
        }
        if start.elapsed() >= Duration::from_secs(12) {
            child.kill()?;
            child.wait()?;
            anyhow::bail!("GPU probe timed out");
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let pixels = image::open(frame)?.into_rgba8();
    ensure!(
        pixels
            .pixels()
            .step_by(97)
            .any(|p| p != pixels.get_pixel(0, 0)),
        "Empty GPU frame"
    );
    Ok(())
}

fn choose(
    mode: Mode,
    forced: bool,
    external: bool,
    detect: impl FnOnce() -> bool,
) -> Option<&'static str> {
    if forced {
        return Some("winit-software");
    }
    if external {
        return None;
    }
    Some(match mode {
        Mode::Auto if detect() => "winit-femtovg",
        Mode::Gpu => "winit-femtovg",
        _ => "winit-software",
    })
}

pub struct Selection {
    mode: Mode,
    overridden: bool,
}

pub fn select(settings: &Path, arguments: &[String]) -> (Selection, slint::BackendSelector) {
    let mode = Mode::load(&settings.with_file_name("renderer-mode.txt"));
    let forced = arguments.iter().any(|arg| arg == SOFTWARE_RENDERER_FLAG);
    let external = std::env::var("SLINT_BACKEND").is_ok_and(|name| !name.trim().is_empty());
    let name = choose(mode, forced, external, || {
        // Automated smoke tests must never launch another copy of themselves.
        if arguments.iter().any(|a| a == "--smoke-ui") {
            return false;
        }
        match probe() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "GPU unavailable, using software rendering");
                false
            }
        }
    });
    let selector = slint::BackendSelector::new();
    (
        Selection {
            mode,
            overridden: forced || external,
        },
        match name {
            Some(name) => selector.backend_name(name.into()),
            None => selector,
        },
    )
}

pub fn bind(ui: &AppWindow, settings: &Path, selection: &Selection) {
    bind_mode(ui, settings, selection.mode, selection.overridden);
}

fn bind_mode(ui: &AppWindow, settings: &Path, initial: Mode, overridden: bool) {
    let path = settings.with_file_name("renderer-mode.txt");
    ui.set_renderer_available(true);
    ui.set_renderer_index(initial as i32);
    ui.set_renderer_overridden(overridden);
    // Of the shipped winit renderers only FemtoVG supports native rendering
    // notifications. Inspect the window's renderer, not the saved preference.
    let accelerated = ui.window().set_rendering_notifier(|_, _| {}).is_ok();
    ui.set_renderer_gpu(accelerated);
    tracing::info!(?initial, accelerated, overridden, "Desktop renderer");
    let weak = ui.as_weak();
    let saved = std::cell::Cell::new(initial);
    ui.on_renderer_requested(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(&next) = [Mode::Auto, Mode::Gpu, Mode::Software].get(index as usize) else {
            return;
        };
        match next.save(&path) {
            Ok(()) => {
                saved.set(next);
                ui.set_renderer_save_error(false);
                ui.set_renderer_pending(next != initial);
            }
            Err(error) => {
                tracing::warn!(%error, "Could not save renderer preference");
                ui.set_renderer_save_error(true);
            }
        }
        ui.set_renderer_index(saved.get() as i32);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_falls_back_and_explicit_choices_skip_the_probe() {
        assert_eq!(
            choose(Mode::Auto, false, false, || false),
            Some("winit-software")
        );
        assert_eq!(
            choose(Mode::Auto, false, false, || true),
            Some("winit-femtovg")
        );
        let skip = || panic!("unexpected probe");
        assert_eq!(choose(Mode::Gpu, false, false, skip), Some("winit-femtovg"));
        assert_eq!(
            choose(Mode::Software, false, false, skip),
            Some("winit-software")
        );
        assert_eq!(choose(Mode::Auto, true, true, skip), Some("winit-software"));
        assert_eq!(choose(Mode::Software, false, true, skip), None);
    }

    #[test]
    fn settings_survive_restart_and_failed_writes_restore_the_saved_mode() {
        i_slint_backend_testing::init_no_event_loop();
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let path = settings.with_file_name("renderer-mode.txt");
        let ui = AppWindow::new().unwrap();
        bind_mode(&ui, &settings, Mode::Auto, false);
        for mode in [Mode::Gpu, Mode::Software, Mode::Auto] {
            ui.invoke_renderer_requested(mode as i32);
            assert_eq!(Mode::load(&path), mode);
            assert_eq!(ui.get_renderer_index(), mode as i32);
            assert_eq!(ui.get_renderer_pending(), mode != Mode::Auto);
            assert!(!ui.get_renderer_save_error());
        }
        std::fs::write(&path, "invalid").unwrap();
        assert_eq!(Mode::load(&path), Mode::Software);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        ui.set_renderer_index(1);
        ui.invoke_renderer_requested(1);
        assert!(ui.get_renderer_save_error());
        assert_eq!(ui.get_renderer_index(), Mode::Auto as i32);
    }
}
