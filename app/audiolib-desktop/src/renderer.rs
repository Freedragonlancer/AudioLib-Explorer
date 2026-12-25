// app/audiolib-desktop/src/renderer.rs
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

// Use a dedicated child so a driver crash cannot take the desktop down. Never
// enter the application startup path, acquire a profile lock or show a window.
pub const PROBE_FLAG: &str = "--probe-gpu";

fn probe() -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut child = Command::new(std::env::current_exe()?)
        .arg(PROBE_FLAG)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "GPU probe exited with {status}");
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(12) {
            child.kill()?;
            child.wait()?;
            anyhow::bail!("GPU probe timed out");
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

slint::slint! {
    export component ProbeWindow inherits Window { width: 64px; height: 64px; }
}

/// Exercise the context created by Slint without ever showing the probe window.
pub fn verify_gpu() -> Result<()> {
    use slint::winit_030::{
        WinitWindowAccessor,
        winit::{dpi::PhysicalSize, platform::windows::WindowAttributesExtWindows},
    };
    slint::BackendSelector::new()
        .backend_name("winit-femtovg".into())
        .with_winit_window_attributes_hook(|attrs| {
            attrs
                .with_visible(false)
                .with_active(false)
                .with_skip_taskbar(true)
                .with_decorations(false)
                .with_inner_size(PhysicalSize::new(64, 64))
        })
        .select()?;
    let ui = ProbeWindow::new()?;
    let passed = std::rc::Rc::new(std::cell::Cell::new(false));
    let result = passed.clone();
    let _task = slint::spawn_local(async move {
        let window = ui.window();
        if let Ok(native) = window.winit_window().await
            && native.is_visible() == Some(false)
            && !native.has_focus()
            && window.set_rendering_notifier(|_, _| {}).is_ok()
            && verify_frame()
        {
            result.set(native.is_visible() == Some(false) && !native.has_focus());
        }
        let _ = slint::quit_event_loop();
    })?;
    slint::run_event_loop_until_quit()?;
    ensure!(passed.get(), "Hidden GPU frame verification failed");
    Ok(())
}

// Winit skips redraw requests for hidden windows. Draw a two-colour frame on
// the current FemtoVG context and check the back buffer before any swap.
fn verify_frame() -> bool {
    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglGetCurrentContext() -> *mut std::ffi::c_void;
        fn glClearColor(red: f32, green: f32, blue: f32, alpha: f32);
        fn glClear(mask: u32);
        fn glEnable(cap: u32);
        fn glScissor(x: i32, y: i32, width: i32, height: i32);
        fn glReadPixels(
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            format: u32,
            ty: u32,
            data: *mut u8,
        );
        fn glGetError() -> u32;
    }
    const COLOR_BUFFER_BIT: u32 = 0x4000;
    const SCISSOR_TEST: u32 = 0x0c11;
    const RGBA: u32 = 0x1908;
    const UNSIGNED_BYTE: u32 = 0x1401;
    let mut pixels = [0u8; 8];
    // SAFETY: This child owns a fresh context on the event loop thread. Only
    // read two RGBA8 pixels into eight bytes with default pixel packing. No
    // other rendering or pixel transfer buffers are used in this process.
    unsafe {
        if wglGetCurrentContext().is_null() {
            return false;
        }
        glEnable(SCISSOR_TEST);
        glScissor(0, 0, 1, 1);
        glClearColor(1., 0., 0., 1.);
        glClear(COLOR_BUFFER_BIT);
        glScissor(1, 0, 1, 1);
        glClearColor(0., 0., 1., 1.);
        glClear(COLOR_BUFFER_BIT);
        glReadPixels(0, 0, 2, 1, RGBA, UNSIGNED_BYTE, pixels.as_mut_ptr());
        glGetError() == 0 && pixels[..3] == [255, 0, 0] && pixels[4..7] == [0, 0, 255]
    }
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

/// Only the shipped FemtoVG backend supports rendering notifications. Install
/// the native menu guard once the real HWND exists, including after recreation.
pub(super) fn install_gpu_menu_guard(ui: &AppWindow) -> bool {
    let weak = ui.as_weak();
    ui.window()
        .set_rendering_notifier(move |state, _| {
            if matches!(state, slint::RenderingState::RenderingSetup)
                && let Some(ui) = weak.upgrade()
                && !audiolib_windows::gpu_menu::install(crate::dialogs::owner_handle(ui.window()))
            {
                tracing::warn!("Could not install the GPU menu redraw guard");
            }
        })
        .is_ok()
}

fn bind_mode(ui: &AppWindow, settings: &Path, initial: Mode, overridden: bool) {
    let path = settings.with_file_name("renderer-mode.txt");
    ui.set_renderer_available(true);
    ui.set_renderer_index(initial as i32);
    ui.set_renderer_overridden(overridden);
    let accelerated = install_gpu_menu_guard(ui);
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
    fn read_only_preference_restores_the_visible_combo_value() {
        use i_slint_backend_testing::ElementHandle;
        i_slint_backend_testing::init_no_event_loop();
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let path = settings.with_file_name("renderer-mode.txt");
        Mode::Software.save(&path).unwrap();
        let writable = std::fs::metadata(&path).unwrap().permissions();
        let mut readonly = writable.clone();
        readonly.set_readonly(true);
        std::fs::set_permissions(&path, readonly).unwrap();

        let ui = AppWindow::new().unwrap();
        bind_mode(&ui, &settings, Mode::load(&path), false);
        ui.window().set_size(slint::LogicalSize::new(1600., 1000.));
        ui.show().unwrap();
        ui.invoke_open_global_settings(1);
        ui.invoke_scroll_main_to_end();
        let combo = ElementHandle::find_by_element_id(&ui, "AppWindow::appearance-renderer")
            .next()
            .unwrap();
        let value = || combo.accessible_value().unwrap();
        let previous = value();
        assert!(!previous.is_empty());
        let choose_gpu = || {
            let pos = combo.absolute_position();
            let size = combo.size();
            crate::ui_tests::click_at(
                &ui,
                slint::LogicalPosition::new(pos.x + size.width / 2., pos.y + size.height / 2.),
            );
            crate::ui_tests::send_keys(&ui, &[slint::platform::Key::UpArrow.into()]);
            crate::ui_tests::send_keys(&ui, &[slint::platform::Key::Return.into()]);
        };
        choose_gpu();
        std::fs::set_permissions(&path, writable).unwrap();
        assert!(ui.get_renderer_save_error());
        assert_eq!(ui.get_renderer_index(), Mode::Software as i32);
        assert_eq!(value(), previous);
        assert_eq!(Mode::load(&path), Mode::Software);
        assert!(!ui.get_renderer_pending());

        choose_gpu();
        assert!(!ui.get_renderer_save_error());
        assert_eq!(ui.get_renderer_index(), Mode::Gpu as i32);
        assert_ne!(value(), previous);
        assert_eq!(Mode::load(&path), Mode::Gpu);
        assert!(ui.get_renderer_pending());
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
