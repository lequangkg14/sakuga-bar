//! Minimal Win32 platform layer for `sakuga-bar`.

pub mod apps;
pub mod autostart;
pub mod clipboard;
pub mod keyboard;
pub mod media;
pub mod network;
pub mod notifications;
pub mod power;
pub mod sysinfo;
pub mod taskbar;
pub mod window;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Return local time formatted as `"HH:MM"`.
pub fn local_clock_hh_mm() -> String {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}
