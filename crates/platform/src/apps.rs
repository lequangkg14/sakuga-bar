//! Top-level window enumeration, pinned taskbar shortcuts, icon extraction (RGBA), and Start trigger.

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN};
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumWindows, GetClassLongPtrW, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
    GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GW_OWNER, HICON, ICONINFO, ICON_SMALL2,
    SMTO_ABORTIFHUNG, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WM_GETICON,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use crate::window::to_wide;

#[derive(Debug, Clone)]
pub struct AppWindow {
    pub hwnd: isize,
    pub title: String,
    pub exe_name: String,
    pub is_active: bool,
    pub icon_w: u32,
    pub icon_h: u32,
    /// Premultiplied RGBA pixels if an icon was extracted.
    pub icon_rgba: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct PinnedApp {
    pub name: String,
    pub path: String,
    pub target_exe: String,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct StartApp {
    pub name: String,
    pub path: String,
}

struct EnumCtx<'a> {
    own_hwnds: &'a [isize],
    foreground: isize,
    windows: Vec<AppWindow>,
    icon_cache: Option<&'a mut HashMap<isize, (u32, u32, Option<Vec<u8>>)>>,
}

/// List visible taskbar-eligible top-level windows.
pub fn enumerate_windows(own_hwnds: &[isize]) -> Vec<AppWindow> {
    let fg = unsafe { GetForegroundWindow() as isize };
    let mut ctx = EnumCtx {
        own_hwnds,
        foreground: fg,
        windows: Vec::new(),
        icon_cache: None,
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
    }
    ctx.windows
}

/// List visible taskbar-eligible top-level windows, reusing cached icons by `HWND`.
pub fn enumerate_windows_cached(
    own_hwnds: &[isize],
    icon_cache: &mut HashMap<isize, (u32, u32, Option<Vec<u8>>)>,
) -> Vec<AppWindow> {
    let fg = unsafe { GetForegroundWindow() as isize };
    let mut ctx = EnumCtx {
        own_hwnds,
        foreground: fg,
        windows: Vec::new(),
        icon_cache: Some(icon_cache),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
    }
    let alive: HashSet<isize> = ctx.windows.iter().map(|w| w.hwnd).collect();
    if let Some(cache) = ctx.icon_cache {
        cache.retain(|k, _| alive.contains(k));
    }
    ctx.windows
}

/// Load Windows pinned taskbar `.lnk` shortcuts once at startup.
pub fn load_pinned_apps() -> Vec<PinnedApp> {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let path_str = path.to_string_lossy().to_string();
        let target_path = parse_lnk_target_exe(&path_str);
        let target_exe = target_path
            .as_deref()
            .and_then(|tp| std::path::Path::new(tp).file_name())
            .and_then(|f| f.to_str())
            .map(|f| f.to_lowercase())
            .unwrap_or_else(|| fallback_exe_for_name(&name));
        let icon_src = target_path.as_deref().unwrap_or(&path_str);
        let (icon_w, icon_h, icon_rgba) = extract_file_icon_rgba(icon_src);
        out.push(PinnedApp {
            name,
            path: path_str,
            target_exe,
            icon_w,
            icon_h,
            icon_rgba,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Open a `.lnk` shortcut or executable path via `ShellExecuteW`.
pub fn launch_path(path: &str) {
    let op = to_wide("open");
    let target = to_wide(path);
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Trigger the Windows Start menu via `VK_LWIN` tap.
pub fn trigger_start_menu() {
    unsafe {
        keybd_event(VK_LWIN as u8, 0, 0, 0);
        keybd_event(VK_LWIN as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

/// Request a window to close cleanly via `WM_CLOSE`.
pub fn close_window(hwnd_raw: isize) {
    unsafe {
        PostMessageW(hwnd_raw as HWND, WM_CLOSE, 0, 0);
    }
}

/// Lock the Windows workstation.
pub fn lock_workstation() {
    let op = to_wide("open");
    let exe = to_wide("rundll32.exe");
    let args = to_wide("user32.dll,LockWorkStation");
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Scan Windows Start Menu `.lnk` shortcuts (max depth 2), deduplicated and sorted by name.
pub fn scan_start_menu_apps() -> Vec<StartApp> {
    let mut roots = Vec::new();
    if let Some(p) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(p).join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    if let Some(p) = std::env::var_os("PROGRAMDATA") {
        roots.push(PathBuf::from(p).join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        collect_lnk_recursive(&root, 0, 2, &mut seen, &mut out);
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn collect_lnk_recursive(
    dir: &std::path::Path,
    depth: u8,
    max_depth: u8,
    seen: &mut HashSet<String>,
    out: &mut Vec<StartApp>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < max_depth {
                collect_lnk_recursive(&path, depth + 1, max_depth, seen, out);
            }
            continue;
        }
        let is_lnk = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false);
        if !is_lnk {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = stem.to_lowercase();
        if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
            continue;
        }
        if seen.insert(lower) {
            out.push(StartApp {
                name: stem.to_string(),
                path: path.to_string_lossy().to_string(),
            });
        }
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    let raw = hwnd as isize;
    if ctx.own_hwnds.contains(&raw) {
        return 1;
    }
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    // Filter out cloaked UWP/background windows (e.g. Settings/Store suspended hosts).
    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut _,
        std::mem::size_of::<u32>() as u32,
    );
    if hr == 0 && cloaked != 0 {
        return 1;
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let owner = GetWindow(hwnd, GW_OWNER);
    if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
        return 1;
    }
    if !owner.is_null() && (ex_style & WS_EX_APPWINDOW) == 0 {
        return 1;
    }

    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return 1;
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if copied <= 0 {
        return 1;
    }
    let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string();
    if title.is_empty() || title == "Program Manager" {
        return 1;
    }

    let (icon_w, icon_h, icon_rgba) = if let Some(cache) = ctx.icon_cache.as_deref_mut() {
        if let Some(cached) = cache.get(&raw) {
            cached.clone()
        } else {
            let extracted = extract_icon_rgba(hwnd);
            cache.insert(raw, extracted.clone());
            extracted
        }
    } else {
        extract_icon_rgba(hwnd)
    };
    let exe_name = get_window_exe_name(hwnd);
    ctx.windows.push(AppWindow {
        hwnd: raw,
        title,
        exe_name,
        is_active: raw == ctx.foreground,
        icon_w,
        icon_h,
        icon_rgba,
    });
    1
}

/// Resolve the lowercased executable filename (e.g. `"msedge.exe"`) for `hwnd`.
fn get_window_exe_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return String::new();
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 520];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .and_then(|f| f.to_str())
            .map(|f| f.to_lowercase())
            .unwrap_or_default()
    }
}

/// Extract an existing `X:\...\*.exe` path from a `.lnk` file's ASCII or UTF-16LE bytes.
/// Used both to merge pinned shortcuts with running windows and to load clean icons without shortcut arrows.
fn parse_lnk_target_exe(lnk_path: &str) -> Option<String> {
    let bytes = std::fs::read(lnk_path).ok()?;
    // 1. Scan UTF-16LE runs
    let mut u16_run = String::new();
    for pair in bytes.chunks_exact(2) {
        let ch = u16::from_le_bytes([pair[0], pair[1]]);
        if (0x20..=0x7E).contains(&ch) {
            u16_run.push(ch as u8 as char);
        } else {
            if let Some(found) = extract_exe_from_text(&u16_run) {
                return Some(found);
            }
            u16_run.clear();
        }
    }
    if let Some(found) = extract_exe_from_text(&u16_run) {
        return Some(found);
    }
    // 2. Scan ASCII runs
    let mut run = String::new();
    for &b in &bytes {
        if (0x20..=0x7E).contains(&b) {
            run.push(b as char);
        } else {
            if let Some(found) = extract_exe_from_text(&run) {
                return Some(found);
            }
            run.clear();
        }
    }
    extract_exe_from_text(&run)
}

fn extract_exe_from_text(s: &str) -> Option<String> {
    let lower = s.to_lowercase();
    let end = lower.find(".exe")? + 4;
    let prefix = &s[..end];
    let colon_pos = prefix.rfind(':')?;
    if colon_pos == 0 {
        return None;
    }
    let drive = prefix.as_bytes()[colon_pos - 1];
    if !drive.is_ascii_alphabetic() {
        return None;
    }
    let candidate = &prefix[colon_pos - 1..];
    if std::path::Path::new(candidate).exists() {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn fallback_exe_for_name(name: &str) -> String {
    let n = name.to_lowercase();
    if n.contains("edge") {
        "msedge.exe".to_string()
    } else if n.contains("explorer") {
        "explorer.exe".to_string()
    } else {
        String::new()
    }
}

/// Bring `hwnd` to the foreground without altering maximized/snapped/normal geometry.
/// Minimizes `hwnd` if it is already active; only calls `SW_RESTORE` when minimized (`IsIconic`).
pub fn activate_or_toggle(hwnd_raw: isize) {
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            focus_window_preserve(hwnd);
        } else if GetForegroundWindow() == hwnd {
            ShowWindow(hwnd, SW_MINIMIZE);
        } else {
            focus_window_preserve(hwnd);
        }
    }
}

unsafe fn focus_window_preserve(hwnd: HWND) {
    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if !fg.is_null() {
        GetWindowThreadProcessId(fg, null_mut())
    } else {
        0
    };
    let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    if attached {
        AttachThreadInput(cur_tid, fg_tid, 0);
    }
}

fn get_window_icon(hwnd: HWND) -> HICON {
    unsafe {
        let cls_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if cls_sm != 0 {
            return cls_sm as HICON;
        }
        let cls_big = GetClassLongPtrW(hwnd, GCLP_HICON);
        if cls_big != 0 {
            return cls_big as HICON;
        }
        let mut result: usize = 0;
        let ok = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            ICON_SMALL2 as usize,
            0,
            SMTO_ABORTIFHUNG,
            15,
            &mut result,
        );
        if ok != 0 && result != 0 {
            return result as HICON;
        }
        null_mut()
    }
}

pub fn extract_file_icon_rgba(path: &str) -> (u32, u32, Option<Vec<u8>>) {
    let wide = to_wide(path);
    unsafe {
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut sfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || sfi.hIcon.is_null() {
            return (0, 0, None);
        }
        let out = extract_hicon_rgba(sfi.hIcon);
        DestroyIcon(sfi.hIcon);
        out
    }
}

fn extract_icon_rgba(hwnd: HWND) -> (u32, u32, Option<Vec<u8>>) {
    let hicon = get_window_icon(hwnd);
    if hicon.is_null() {
        return (0, 0, None);
    }
    extract_hicon_rgba(hicon)
}

fn extract_hicon_rgba(hicon: HICON) -> (u32, u32, Option<Vec<u8>>) {
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if windows_sys::Win32::UI::WindowsAndMessaging::GetIconInfo(hicon, &mut info) == 0 {
            return (0, 0, None);
        }
        let result = if !info.hbmColor.is_null() {
            read_bitmap_rgba(info.hbmColor)
        } else {
            None
        };
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        match result {
            Some((w, h, data)) => (w, h, Some(data)),
            None => (0, 0, None),
        }
    }
}

unsafe fn read_bitmap_rgba(hbm: windows_sys::Win32::Graphics::Gdi::HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bmp: BITMAP = std::mem::zeroed();
    if GetObjectW(
        hbm,
        std::mem::size_of::<BITMAP>() as i32,
        &mut bmp as *mut BITMAP as *mut _,
    ) == 0
    {
        return None;
    }
    let w = bmp.bmWidth as u32;
    let h = bmp.bmHeight.unsigned_abs();
    if w == 0 || h == 0 || w > 256 || h > 256 {
        return None;
    }

    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let old = SelectObject(dc, hbm);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [std::mem::zeroed(); 1],
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        dc,
        hbm,
        0,
        h,
        pixels.as_mut_ptr() as *mut _,
        &mut bmi,
        DIB_RGB_COLORS,
    );
    SelectObject(dc, old);
    DeleteDC(dc);
    if lines == 0 {
        return None;
    }

    // Check if icon has any non-zero alpha; older icons leave alpha at 0.
    let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
    // Convert BGRA -> premultiplied RGBA.
    for px in pixels.chunks_exact_mut(4) {
        let b = px[0];
        let g = px[1];
        let r = px[2];
        let a = if has_alpha { px[3] } else { 255 };
        let af = a as f32 / 255.0;
        px[0] = (r as f32 * af) as u8;
        px[1] = (g as f32 * af) as u8;
        px[2] = (b as f32 * af) as u8;
        px[3] = a;
    }
    Some((w, h, pixels))
}

/// A background/tray desktop app that is still running with a hidden HWND
/// (e.g. Zalo, Gemini) even after its main window was closed.
#[derive(Clone)]
pub struct BackgroundApp {
    pub name: String,
    pub exe_name: String,
    pub exe_path: String,
    pub pids: Vec<u32>,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<Vec<u8>>,
}

const CREATE_NO_WINDOW_FLAGS: u32 = 0x0800_0000;

/// Terminate a background/tray app and its child processes cleanly via `taskkill.exe /IM <exe> /T /F`.
pub fn quit_background_app(exe_name: &str) {
    if exe_name.trim().is_empty() {
        return;
    }
    let _ = Command::new("taskkill.exe")
        .args(["/IM", exe_name, "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW_FLAGS)
        .status();
}

/// Enumerate user desktop apps currently running in the background (hidden HWND, no visible taskbar slot).
pub fn enumerate_background_apps(visible_exes: &HashSet<String>) -> Vec<BackgroundApp> {
    // 1. Collect all PIDs owning any top-level HWND (visible OR hidden — tray apps keep hidden HWNDs).
    let mut hwnd_pids: HashSet<u32> = HashSet::new();
    unsafe extern "system" fn collect_hwnd_pids(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let set = &mut *(lparam as *mut HashSet<u32>);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 {
            set.insert(pid);
        }
        1
    }
    unsafe {
        EnumWindows(
            Some(collect_hwnd_pids),
            &mut hwnd_pids as *mut HashSet<u32> as LPARAM,
        );
    }

    // 2. Snapshot running processes and group by lowercased exe filename.
    struct Group {
        exe_name: String,
        exe_path: String,
        pids: Vec<u32>,
        has_hwnd: bool,
    }
    let mut groups: HashMap<String, Group> = HashMap::new();

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap as isize == -1 {
        return Vec::new();
    }
    unsafe {
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let pid = entry.th32ProcessID;
                let has_hwnd = hwnd_pids.contains(&pid);
                if pid > 4 {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let raw_exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    let exe_lower = raw_exe.to_lowercase();
                    if !visible_exes.contains(&exe_lower) {
                        if let Some(g) = groups.get_mut(&exe_lower) {
                            g.pids.push(pid);
                            g.has_hwnd |= has_hwnd;
                        } else if has_hwnd {
                            if let Some(path) = get_pid_image_path(pid) {
                                groups.insert(
                                    exe_lower.clone(),
                                    Group {
                                        exe_name: raw_exe,
                                        exe_path: path,
                                        pids: vec![pid],
                                        has_hwnd: true,
                                    },
                                );
                            }
                        }
                    }
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }

    const EXCLUDED_EXES: &[&str] = &[
        "explorer.exe",
        "sakuga-bar.exe",
        "applicationframehost.exe",
        "textinputhost.exe",
        "startmenuexperiencehost.exe",
        "shellexperiencehost.exe",
        "searchhost.exe",
        "runtimebroker.exe",
        "lockapp.exe",
        "ctfmon.exe",
        "conhost.exe",
        "dllhost.exe",
        "sihost.exe",
        "taskhostw.exe",
        "msedgewebview2.exe",
        "node.exe",
        "python.exe",
        "pythonw.exe",
        "language_server.exe",
        "blender-mcp.exe",
        "lsb.exe",
        "zalocall.exe",
        "zalocap.exe",
        "widgetboard.exe",
        "widgetservice.exe",
        "phoneexperiencehost.exe",
        "crossdeviceservice.exe",
        "microsoftstartfeedprovider.exe",
    ];
    const EXCLUDED_PATH_PARTS: &[&str] = &[
        r"\windows\system32\",
        r"\windows\syswow64\",
        r"\windows\systemapps\",
        r"\windows\immersivecontrolpanel\",
        r"\windows\winsxs\",
        r"\windowsapps\microsoft",
        r"\edgewebview\",
        r"\vantageservice\",
    ];
    const EXCLUDED_STEM_PARTS: &[&str] = &[
        "crashpad",
        "helper",
        "updater",
        "launcher",
        "connector",
        "service",
        "broker",
        "addin",
        "webview",
    ];

    let mut out = Vec::new();
    for (exe_lower, g) in groups {
        if !g.has_hwnd {
            continue;
        }
        if EXCLUDED_EXES.contains(&exe_lower.as_str()) {
            continue;
        }
        let path_lower = g.exe_path.to_lowercase();
        if EXCLUDED_PATH_PARTS.iter().any(|p| path_lower.contains(p)) {
            continue;
        }
        let stem_lower = exe_lower.strip_suffix(".exe").unwrap_or(&exe_lower);
        if EXCLUDED_STEM_PARTS.iter().any(|p| stem_lower.contains(p)) {
            continue;
        }
        let name = g
            .exe_name
            .strip_suffix(".exe")
            .or_else(|| g.exe_name.strip_suffix(".EXE"))
            .unwrap_or(&g.exe_name)
            .to_string();
        let (icon_w, icon_h, icon_rgba) = extract_file_icon_rgba(&g.exe_path);
        out.push(BackgroundApp {
            name,
            exe_name: g.exe_name,
            exe_path: g.exe_path,
            pids: g.pids,
            icon_w,
            icon_h,
            icon_rgba,
        });
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn get_pid_image_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    }
}
