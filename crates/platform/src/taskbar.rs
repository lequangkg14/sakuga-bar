//! Safe Windows taskbar hiding/restoring with AppBar auto-hide reclamation
//! plus full suppression (`SW_HIDE` + `EnableWindow(0)` + offscreen parking)
//! so Explorer never leaves a 1-2px white strip at the bottom edge,
//! and a tiny watchdog guard process.

use std::path::PathBuf;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, APPBARDATA};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowRect, IsWindowVisible, SetWindowPos, ShowWindow,
    SystemParametersInfoW, SPIF_SENDCHANGE, SPI_SETWORKAREA, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
};

use crate::window::{primary_screen_size, to_wide};

const ABS_AUTOHIDE: usize = 0x1;

fn state_file_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("SakugaBar").join("taskbar_state.txt"))
}

fn find_taskbar_windows() -> Vec<HWND> {
    let mut out = Vec::new();
    for class_name in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let cls = to_wide(class_name);
        let hwnd = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
        if !hwnd.is_null() {
            out.push(hwnd);
        }
    }
    out
}

fn suppress_tray_hwnd(hwnd: HWND, sh: i32) {
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
        EnableWindow(hwnd, 0);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            sh + 200,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
        );
    }
}

fn appbar_get_state(tray: HWND) -> usize {
    unsafe {
        let mut abd: APPBARDATA = std::mem::zeroed();
        abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        abd.hWnd = tray;
        SHAppBarMessage(ABM_GETSTATE, &mut abd)
    }
}

fn appbar_set_state(tray: HWND, state: usize) {
    unsafe {
        let mut abd: APPBARDATA = std::mem::zeroed();
        abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        abd.hWnd = tray;
        abd.lParam = state as isize;
        let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Reserve `reserve_px` at the bottom of the primary monitor.
pub fn set_work_area_bottom(reserve_px: i32) {
    let (sw, sh) = primary_screen_size();
    if sw <= 0 || sh <= 0 {
        return;
    }
    let bottom = (sh - reserve_px.max(0)).max(200);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: sw,
        bottom,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            &mut rect as *mut RECT as *mut _,
            SPIF_SENDCHANGE,
        );
    }
}

/// Hide the Windows taskbar. When `reclaim_fullscreen` is `true`, sets AppBar auto-hide
/// first (saving the original state to `taskbar_state.txt`) so Windows gives apps 100% full screen.
pub fn hide_windows_taskbar(reclaim_fullscreen: bool) {
    let (_, sh) = primary_screen_size();
    let cls = to_wide("Shell_TrayWnd");
    let tray = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
    if reclaim_fullscreen && !tray.is_null() {
        if let Some(path) = state_file_path() {
            if !path.exists() {
                let orig = appbar_get_state(tray);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&path, orig.to_string());
            }
        }
        appbar_set_state(tray, ABS_AUTOHIDE);
    }
    for hwnd in find_taskbar_windows() {
        suppress_tray_hwnd(hwnd, sh);
    }
}

/// Re-assert `SW_HIDE`, disable input, and park Explorer taskbars offscreen if Windows
/// tries to show or slide the 1-2px auto-hide strip back into view (`r.top < sh`).
/// Returns `true` if any Explorer taskbar window had to be re-suppressed.
pub fn ensure_taskbar_hidden() -> bool {
    let (_, sh) = primary_screen_size();
    if sh <= 0 {
        return false;
    }
    let mut suppressed = false;
    for hwnd in find_taskbar_windows() {
        let mut need_suppress = unsafe { IsWindowVisible(hwnd) != 0 };
        if !need_suppress {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            if unsafe { GetWindowRect(hwnd, &mut r) } != 0 && r.top < sh {
                need_suppress = true;
            }
        }
        if need_suppress {
            suppress_tray_hwnd(hwnd, sh);
            suppressed = true;
        }
    }
    suppressed
}

/// Restore the Windows taskbar and its original AppBar auto-hide state.
pub fn restore_windows_taskbar() {
    for hwnd in find_taskbar_windows() {
        unsafe {
            EnableWindow(hwnd, 1);
        }
    }

    let cls = to_wide("Shell_TrayWnd");
    let tray = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
    let saved_state: usize = state_file_path()
        .and_then(|p| std::fs::read_to_string(&p).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);

    if !tray.is_null() {
        appbar_set_state(tray, saved_state);
    }
    if let Some(path) = state_file_path() {
        let _ = std::fs::remove_file(path);
    }

    for hwnd in find_taskbar_windows() {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
        }
    }

    if saved_state == 0 && !tray.is_null() {
        let mut tray_h = 0i32;
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(tray, &mut r) != 0 {
                tray_h = (r.bottom - r.top).max(0);
            }
        }
        if tray_h > 0 {
            set_work_area_bottom(tray_h);
        }
    }
}

/// Spawn a tiny copy of this executable with `--guard <parent_pid>`.
pub fn spawn_guard_process() -> std::io::Result<std::process::Child> {
    let exe = std::env::current_exe()?;
    let pid = std::process::id();
    std::process::Command::new(exe)
        .args(["--guard", &pid.to_string()])
        .spawn()
}

/// Wait until `parent_pid` exits, then unconditionally restore the Windows taskbar and AppBar state.
pub fn run_guard(parent_pid: u32) {
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_pid) };
    if handle != null_mut() {
        unsafe {
            WaitForSingleObject(handle, INFINITE);
            windows_sys::Win32::Foundation::CloseHandle(handle);
        }
    }
    restore_windows_taskbar();
}
