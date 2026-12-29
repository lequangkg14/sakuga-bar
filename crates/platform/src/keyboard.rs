//! Low-level `WH_KEYBOARD_LL` hook that intercepts solo `Win` key taps
//! to toggle `SakugaStartMenu` while leaving all `Win+<key>` shortcuts native.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, GetAsyncKeyState, KEYEVENTF_KEYUP, VK_LWIN, VK_RWIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, WH_KEYBOARD_LL, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const WM_APP_TOGGLE_START: u32 = 0x8001;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static START_HWND: AtomicIsize = AtomicIsize::new(0);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_COMBO: AtomicBool = AtomicBool::new(false);

/// Track whether `SakugaStartMenu` is currently visible so keyboard typing
/// never leaks to background apps even if Windows Foreground Lock blocks focus.
pub fn set_start_menu_open(hwnd: Option<HWND>) {
    START_HWND.store(hwnd.map(|h| h as isize).unwrap_or(0), Ordering::SeqCst);
}

pub struct WinKeyHook {
    handle: HHOOK,
}

impl WinKeyHook {
    pub fn install(target_hwnd: HWND) -> Option<Self> {
        TARGET_HWND.store(target_hwnd as isize, Ordering::SeqCst);
        let handle = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd_proc), null_mut(), 0) };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle })
        }
    }
}

impl Drop for WinKeyHook {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.handle);
            }
            self.handle = null_mut();
        }
        TARGET_HWND.store(0, Ordering::SeqCst);
        START_HWND.store(0, Ordering::SeqCst);
    }
}

fn map_fallback_char(vk: u32, shift: bool) -> Option<char> {
    match vk {
        0x41..=0x5A => {
            let b = vk as u8;
            Some(if shift { b as char } else { (b + 32) as char })
        }
        0x30..=0x39 if !shift => Some(vk as u8 as char),
        0x20 => Some(' '),
        0xBD => Some(if shift { '_' } else { '-' }),
        0xBE if !shift => Some('.'),
        _ => None,
    }
}

unsafe extern "system" fn ll_kbd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        if (kb.flags & LLKHF_INJECTED) == 0 {
            let vk = kb.vkCode;
            let is_win = vk == VK_LWIN as u32 || vk == VK_RWIN as u32;
            let msg = wparam as u32;
            if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                if is_win {
                    if !WIN_DOWN.swap(true, Ordering::SeqCst) {
                        WIN_COMBO.store(false, Ordering::SeqCst);
                    }
                } else if WIN_DOWN.load(Ordering::SeqCst) {
                    WIN_COMBO.store(true, Ordering::SeqCst);
                } else {
                    let start = START_HWND.load(Ordering::SeqCst) as HWND;
                    if !start.is_null() && GetForegroundWindow() != start {
                        let ctrl = (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0;
                        let alt = (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0;
                        if !ctrl && !alt {
                            if matches!(vk, 0x08 | 0x0D | 0x1B) {
                                let _ = PostMessageW(start, WM_KEYDOWN, vk as usize, 0);
                                return 1;
                            }
                            let shift = (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0;
                            if let Some(ch) = map_fallback_char(vk, shift) {
                                let _ = PostMessageW(start, WM_CHAR, ch as usize, 0);
                                return 1;
                            }
                        }
                    }
                }
            } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP) && is_win {
                let was_down = WIN_DOWN.swap(false, Ordering::SeqCst);
                let was_combo = WIN_COMBO.swap(false, Ordering::SeqCst);
                if was_down && !was_combo {
                    // Cancel Explorer's native Start Menu activation on solo Win release.
                    keybd_event(0xE8, 0, 0, 0);
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    let target = TARGET_HWND.load(Ordering::SeqCst) as HWND;
                    if !target.is_null() {
                        let _ = PostMessageW(target, WM_APP_TOGGLE_START, 0, 0);
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}
