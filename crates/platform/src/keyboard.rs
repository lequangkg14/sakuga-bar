//! Low-level `WH_KEYBOARD_LL` hook using a deterministic **Swallow-Until-Combo**
//! state machine: solo `Win` keydowns and keyups (even rapid double-taps) are
//! completely swallowed so Windows 11's native Start Menu can never trigger, while
//! `Win+<key>` shortcuts are re-emitted atomically via `SendInput` (and `Win+L`
//! dispatches `WM_APP_LOCK_WORKSTATION` to the main thread).

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, VK_LWIN, VK_RWIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, WH_KEYBOARD_LL, WM_CHAR, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const WM_APP_TOGGLE_START: u32 = 0x8001;
pub const WM_APP_LOCK_WORKSTATION: u32 = 0x8002;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static START_HWND: AtomicIsize = AtomicIsize::new(0);
static WIN_HELD: AtomicBool = AtomicBool::new(false);
static WIN_SENT_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_VK: AtomicU32 = AtomicU32::new(0);

/// Track whether `SakugaStartMenu` is currently visible so keyboard typing
/// never leaks to background apps even if Windows Foreground Lock blocks focus.
pub fn set_start_menu_open(hwnd: Option<HWND>) {
    START_HWND.store(hwnd.map(|h| h as isize).unwrap_or(0), Ordering::SeqCst);
}

/// Clear tracked Win key state (e.g. after `Win+L` locks the session before `WM_KEYUP` arrives).
pub fn reset_win_key_state() {
    WIN_HELD.store(false, Ordering::SeqCst);
    WIN_SENT_DOWN.store(false, Ordering::SeqCst);
    WIN_VK.store(0, Ordering::SeqCst);
}

pub struct WinKeyHook {
    handle: HHOOK,
}

impl WinKeyHook {
    pub fn install(target_hwnd: HWND) -> Option<Self> {
        reset_win_key_state();
        TARGET_HWND.store(target_hwnd as isize, Ordering::SeqCst);
        let handle = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd_proc), null_mut(), 0) };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle })
        }
    }

    /// Reinstall the `WH_KEYBOARD_LL` hook after session unlock / sleep resume.
    pub fn reinstall(&mut self, target_hwnd: HWND) -> bool {
        if !self.handle.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.handle);
            }
            self.handle = null_mut();
        }
        reset_win_key_state();
        TARGET_HWND.store(target_hwnd as isize, Ordering::SeqCst);
        let handle = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd_proc), null_mut(), 0) };
        if handle.is_null() {
            false
        } else {
            self.handle = handle;
            true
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

unsafe fn send_combo_down(win_vk: u16, key_vk: u16, key_scan: u16, key_extended: bool) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: win_vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key_vk,
                    wScan: key_scan,
                    dwFlags: if key_extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    let _ = SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        std::mem::size_of::<INPUT>() as i32,
    );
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
                    if !WIN_HELD.swap(true, Ordering::SeqCst) {
                        WIN_VK.store(vk, Ordering::SeqCst);
                        WIN_SENT_DOWN.store(false, Ordering::SeqCst);
                    }
                    if !WIN_SENT_DOWN.load(Ordering::SeqCst) {
                        // Swallow physical Win keydown until a combo key is actually pressed.
                        return 1;
                    }
                } else if WIN_HELD.load(Ordering::SeqCst) {
                    if !WIN_SENT_DOWN.load(Ordering::SeqCst) {
                        let ctrl = (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0;
                        let alt = (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0;
                        let shift = (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0;
                        if vk == 0x4C && !ctrl && !alt && !shift {
                            // Windows ignores injected Win+L; trigger LockWorkStation directly on UI thread.
                            WIN_HELD.store(false, Ordering::SeqCst);
                            WIN_SENT_DOWN.store(false, Ordering::SeqCst);
                            let target = TARGET_HWND.load(Ordering::SeqCst) as HWND;
                            if !target.is_null() {
                                let _ = PostMessageW(target, WM_APP_LOCK_WORKSTATION, 0, 0);
                            }
                            return 1;
                        }
                        WIN_SENT_DOWN.store(true, Ordering::SeqCst);
                        let win_vk = WIN_VK.load(Ordering::SeqCst) as u16;
                        send_combo_down(
                            if win_vk == 0 { VK_LWIN } else { win_vk },
                            vk as u16,
                            kb.scanCode as u16,
                            (kb.flags & LLKHF_EXTENDED) != 0,
                        );
                        return 1;
                    }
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
                let was_held = WIN_HELD.swap(false, Ordering::SeqCst);
                let was_sent = WIN_SENT_DOWN.swap(false, Ordering::SeqCst);
                if was_sent {
                    // Let WM_KEYUP pass through so Windows cleanly releases the injected Win key.
                    return CallNextHookEx(null_mut(), code, wparam, lparam);
                }
                if was_held {
                    let target = TARGET_HWND.load(Ordering::SeqCst) as HWND;
                    if !target.is_null() {
                        let _ = PostMessageW(target, WM_APP_TOGGLE_START, 0, 0);
                    }
                }
                // Swallow solo Win keyup: Windows never sees a solo Win tap even on rapid double-taps.
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}
