//! Windows power & update actions (Lock, Sleep, Hibernate, Sign out, Restart,
//! Shut down, Update & Restart/Shut down, and Windows Update status/settings).

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};

use crate::apps::launch_path;
use crate::window::to_wide;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type SetSuspendStateFn = unsafe extern "system" fn(u8, u8, u8) -> u8;

fn call_suspend_state(hibernate: bool) {
    unsafe {
        let hmod = LoadLibraryW(to_wide("powrprof.dll").as_ptr());
        if hmod.is_null() {
            return;
        }
        if let Some(p) = GetProcAddress(hmod, b"SetSuspendState\0".as_ptr()) {
            let f: SetSuspendStateFn = std::mem::transmute(p);
            let _ = f(if hibernate { 1 } else { 0 }, 0, 0);
        }
    }
}

fn run_shutdown(args: &[&str]) {
    let _ = Command::new("shutdown.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Put the PC into low-power Sleep mode.
pub fn sleep_pc() {
    call_suspend_state(false);
}

/// Hibernate the PC (saves session to disk and powers off).
pub fn hibernate_pc() {
    call_suspend_state(true);
}

/// Sign out of the current Windows user session.
pub fn sign_out_user() {
    run_shutdown(&["/l"]);
}

/// Restart Windows immediately.
pub fn restart_pc() {
    run_shutdown(&["/r", "/t", "0"]);
}

/// Shut down Windows immediately.
pub fn shutdown_pc() {
    run_shutdown(&["/s", "/t", "0"]);
}

/// Restart Windows to install pending OS updates (`p:2:17` = planned OS service pack/update).
pub fn update_and_restart_pc() {
    run_shutdown(&["/r", "/t", "0", "/d", "p:2:17"]);
}

/// Shut down Windows after queuing pending OS updates.
pub fn update_and_shutdown_pc() {
    run_shutdown(&["/s", "/t", "0", "/d", "p:2:17"]);
}

/// Open the Windows Update Settings page.
pub fn open_windows_update() {
    launch_path("ms-settings:windowsupdate");
}

/// Check standard read-only HKLM registry keys to detect whether Windows has a pending update reboot.
pub fn has_pending_windows_update() -> bool {
    const KEYS: [&str; 3] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Orchestrator\RebootRequired",
    ];
    for key in KEYS {
        let wide = to_wide(key);
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc == 0 && !hkey.is_null() {
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            return true;
        }
    }
    false
}
