// crates/audiolib-windows/src/gpu_menu.rs
//! Keep the OpenGL client surface visible while Slint updates the native menu.
//!
//! Slint 1.17.1 brackets a synchronous menu rebuild with WM_SETREDRAW and
//! finishes with DrawMenuBar. DefWindowProc would temporarily clear WS_VISIBLE,
//! which can expose a white client area between OpenGL presents. Defer only
//! the menu layout until the final DrawMenuBar. Swallowing WM_NCPAINT during
//! repeated updates can make DWM fall back to the legacy window frame.

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetMenu, GetWindowThreadProcessId, IsWindowVisible, NCCALCSIZE_PARAMS, WM_NCCALCSIZE,
            WM_NCDESTROY, WM_SETREDRAW,
        },
    },
};

const SUBCLASS_ID: usize = 0x414c_474d; // ALGM

/// Install once on the current thread's GPU-backed desktop HWND. Never subclass
/// a foreign window. The subclass owns no pointers and expires with the HWND.
pub fn install(handle: usize) -> bool {
    let hwnd = HWND(handle as *mut _);
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0;
    // SAFETY: The output is live and the subclass is attached only after
    // checking the owning process and UI thread. Its reference data is a flag.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid)) == GetCurrentThreadId()
            && pid == std::process::id()
            && SetWindowSubclass(hwnd, Some(menu_proc), SUBCLASS_ID, 0).as_bool()
    }
}

unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    paused: usize,
) -> LRESULT {
    // SAFETY: comctl32 calls us on the owning thread for this HWND. Updating
    // the same (procedure, id) changes only its per-window reference data.
    // No message pointers are retained. Forward all other messages.
    unsafe {
        match message {
            WM_SETREDRAW
                if paused != 0
                    || (wparam.0 == 0
                        && IsWindowVisible(hwnd).as_bool()
                        && !GetMenu(hwnd).0.is_null()) =>
            {
                let defer = usize::from(wparam.0 == 0);
                if SetWindowSubclass(hwnd, Some(menu_proc), id, defer).as_bool() {
                    return LRESULT(0);
                }
            }
            WM_NCCALCSIZE if paused != 0 && wparam.0 != 0 && lparam.0 != 0 => {
                // SAFETY: For WM_NCCALCSIZE with TRUE wParam, Windows supplies a
                // writable NCCALCSIZE_PARAMS for this call. Read only the input
                // rectangles and return the old client rect for a frame-only
                // update. Never hold a reference across DefSubclassProc.
                let layout = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let [proposed, previous, client] = layout.rgrc;
                if proposed == previous {
                    // Muda briefly removes the last menu item. Letting Windows
                    // reclaim that row stretches the surface over the menu.
                    layout.rgrc[0] = client;
                    return LRESULT(0);
                }
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(menu_proc), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateMenu, CreateWindowExW, DestroyWindow, DrawMenuBar, GetClientRect,
        GetMenuItemCount, MF_BYCOMMAND, MF_STRING, RemoveMenu, SendMessageW, SetMenu, WM_NCPAINT,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    use windows::core::w;

    thread_local! {
        static FRAME_PAINTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    unsafe extern "system" fn observe_frame(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if message == WM_NCPAINT {
            FRAME_PAINTS.set(FRAME_PAINTS.get() + 1);
        }
        // SAFETY: The test window owns this subclass. Forward every message unchanged.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    #[test]
    fn menu_rebuild_keeps_the_gpu_window_visible_and_accepts_new_items() {
        assert!(!install(0));
        // SAFETY: This thread owns the off-screen window and its menu. No user
        // window receives input or focus. DestroyWindow frees the attached menu.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                -32000,
                -32000,
                360,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let handle = hwnd.0 as usize;
            let redraw = |enable: bool| {
                SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(enable as usize)), None);
            };
            assert!(!std::thread::spawn(move || install(handle)).join().unwrap());
            assert!(SetWindowSubclass(hwnd, Some(observe_frame), 1, 0).as_bool());
            assert!(install(handle));
            // With no menu, DefWindowProc must still get the ordinary pair.
            redraw(false);
            assert!(!IsWindowVisible(hwnd).as_bool());
            redraw(true);
            assert!(IsWindowVisible(hwnd).as_bool());

            let menu = CreateMenu().unwrap();
            SetMenu(hwnd, Some(menu)).unwrap();
            AppendMenuW(menu, MF_STRING, 1, w!("Library")).unwrap();
            DrawMenuBar(hwnd).unwrap();
            let client_rect = || {
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect).unwrap();
                rect
            };
            let original = client_rect();
            for id in 1..=3 {
                redraw(false);
                assert!(IsWindowVisible(hwnd).as_bool());
                // The original frame handler must still receive paint requests
                // while the menu is paused, even on hosts without DWM composition.
                let paints = FRAME_PAINTS.get();
                SendMessageW(hwnd, WM_NCPAINT, Some(WPARAM(1)), None);
                assert!(FRAME_PAINTS.get() > paints);
                RemoveMenu(menu, id, MF_BYCOMMAND).unwrap();
                DrawMenuBar(hwnd).unwrap();
                assert_eq!(client_rect(), original);
                AppendMenuW(menu, MF_STRING, id as usize + 1, w!("Playback")).unwrap();
                redraw(true);
                DrawMenuBar(hwnd).unwrap();
                assert_eq!(GetMenuItemCount(Some(menu)), 1);
                assert!(IsWindowVisible(hwnd).as_bool());
                assert_eq!(client_rect(), original);
            }
            // The final unbatched refresh must pick up a real layout change.
            RemoveMenu(menu, 4, MF_BYCOMMAND).unwrap();
            DrawMenuBar(hwnd).unwrap();
            assert!(client_rect().bottom > original.bottom);
            DestroyWindow(hwnd).unwrap();
        }
    }
}
