//! Per-user Windows auto-start management via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! No administrator privileges required.

use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};

use crate::window::to_wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "SakugaBar";
const ERROR_FILE_NOT_FOUND: u32 = 2;

/// Permanent per-user install location: `%LOCALAPPDATA%\SakugaBar\sakuga-bar.exe`.
pub fn installed_exe_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("SakugaBar").join("sakuga-bar.exe"))
}

/// Check whether `SakugaBar` is currently registered in `HKCU\...\Run`.
pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide(RUN_KEY);
    let name = to_wide(VALUE_NAME);
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut data_type: u32 = 0;
        let mut data_len: u32 = 0;
        let rc = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            null(),
            &mut data_type,
            null_mut(),
            &mut data_len,
        );
        RegCloseKey(hkey);
        rc == 0 && data_len > 2
    }
}

/// Enable or disable per-user Windows sign-in auto-start.
/// When enabling, copies the current executable to `%LOCALAPPDATA%\SakugaBar\sakuga-bar.exe`
/// if it is running from a different directory (e.g., build `target\release`).
pub fn set_autostart_enabled(enable: bool) -> bool {
    let subkey = to_wide(RUN_KEY);
    let name = to_wide(VALUE_NAME);

    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) != 0 {
            return false;
        }
        let ok = if enable {
            let target_path = if let Some(inst) = installed_exe_path() {
                if let Some(parent) = inst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(cur) = std::env::current_exe() {
                    let same = cur
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&inst.to_string_lossy());
                    if !same {
                        let _ = std::fs::copy(&cur, &inst);
                    }
                }
                if inst.exists() {
                    inst
                } else {
                    match std::env::current_exe() {
                        Ok(p) => p,
                        Err(_) => {
                            RegCloseKey(hkey);
                            return false;
                        }
                    }
                }
            } else {
                match std::env::current_exe() {
                    Ok(p) => p,
                    Err(_) => {
                        RegCloseKey(hkey);
                        return false;
                    }
                }
            };

            let cmd = format!("\"{}\"", target_path.to_string_lossy());
            let wide = to_wide(&cmd);
            let byte_len = (wide.len() * 2) as u32;
            RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            ) == 0
        } else {
            let rc = RegDeleteValueW(hkey, name.as_ptr());
            rc == 0 || rc == ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(hkey);
        ok
    }
}
