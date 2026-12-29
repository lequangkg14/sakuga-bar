//! Minimal Win32 window helpers:
//! - `GlassWindow`: true 60/120Hz GPU-composited Windows 11 DWM Acrylic floating island.
//! - `LayeredWindow`: per-pixel alpha click-through overlay for Sakuga VFX bursts.
//! - `DwmThumbnail`: live GPU-composited window thumbnail preview.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmQueryThumbnailSourceSize,
    DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWMWA_CLOAKED, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
    InvalidateRect, MonitorFromWindow, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, GetAsyncKeyState, ReleaseCapture, SetActiveWindow, SetCapture, SetFocus,
    KEYEVENTF_KEYUP, VK_LBUTTON, VK_MENU, VK_RBUTTON,
};
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetClassNameW,
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, LoadCursorW,
    RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WNDCLASSEXW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};

pub const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
pub const WTS_SESSION_LOCK: usize = 0x7;
pub const WTS_SESSION_UNLOCK: usize = 0x8;
pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const PBT_APMRESUMESUSPEND: usize = 0x7;
pub const PBT_APMRESUMEAUTOMATIC: usize = 0x12;

/// Register `hwnd` to receive `WM_WTSSESSION_CHANGE` notifications (`WTS_SESSION_LOCK` / `UNLOCK`).
pub fn register_session_notifications(hwnd: HWND) {
    type WtsRegisterFn = unsafe extern "system" fn(HWND, u32) -> BOOL;
    unsafe {
        let hmod = LoadLibraryW(to_wide("wtsapi32.dll").as_ptr());
        if !hmod.is_null() {
            if let Some(p) = GetProcAddress(hmod, b"WTSRegisterSessionNotification\0".as_ptr()) {
                let f: WtsRegisterFn = std::mem::transmute(p);
                let _ = f(hwnd, 0); // NOTIFY_FOR_THIS_SESSION = 0
            }
        }
    }
}

/// Unregister `hwnd` from `WM_WTSSESSION_CHANGE` notifications.
pub fn unregister_session_notifications(hwnd: HWND) {
    type WtsUnregisterFn = unsafe extern "system" fn(HWND) -> BOOL;
    unsafe {
        let hmod = LoadLibraryW(to_wide("wtsapi32.dll").as_ptr());
        if !hmod.is_null() {
            if let Some(p) = GetProcAddress(hmod, b"WTSUnRegisterSessionNotification\0".as_ptr()) {
                let f: WtsUnregisterFn = std::mem::transmute(p);
                let _ = f(hwnd);
            }
        }
    }
}

/// Flush pending Desktop Window Manager composition updates so hidden thumbnails/overlays clear immediately.
pub fn dwm_flush() {
    unsafe {
        let _ = windows_sys::Win32::Graphics::Dwm::DwmFlush();
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Capture pointer input for `hwnd` so slider drags track smoothly even outside bounds.
pub fn capture_mouse(hwnd: HWND) {
    unsafe {
        SetCapture(hwnd);
    }
}

/// Explicitly activate and assign keyboard focus to `hwnd` on the current thread.
pub fn focus_hwnd(hwnd: HWND) {
    unsafe {
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

/// Detach the Windows IME context from `hwnd` so Vietnamese Telex IME never opens
/// a floating composition box at `(0, 0)` that swallows characters until `Space`.
pub fn disable_ime(hwnd: HWND) {
    type ImmAssociateContextFn =
        unsafe extern "system" fn(HWND, *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    unsafe {
        let imm = LoadLibraryW(to_wide("imm32.dll").as_ptr());
        if !imm.is_null() {
            if let Some(p) = GetProcAddress(imm, b"ImmAssociateContext\0".as_ptr()) {
                let f: ImmAssociateContextFn = std::mem::transmute(p);
                let _ = f(hwnd, null_mut());
            }
        }
    }
}

/// Release pointer capture held by the current thread.
pub fn release_mouse() {
    unsafe {
        let _ = ReleaseCapture();
    }
}

/// Enable per-monitor DPI awareness v2 (safe to call once at startup).
pub fn init_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Primary monitor dimensions in pixels.
pub fn primary_screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// Current mouse cursor position in screen pixels.
pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut pt: POINT = std::mem::zeroed();
        if GetCursorPos(&mut pt) != 0 {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

/// Returns `true` if the left or right mouse button is currently held down.
pub fn is_mouse_button_down() -> bool {
    unsafe {
        (GetAsyncKeyState(VK_LBUTTON as i32) < 0) || (GetAsyncKeyState(VK_RBUTTON as i32) < 0)
    }
}

type TimePeriodFn = unsafe extern "system" fn(u32) -> u32;

/// Request or release 1ms multimedia timer resolution for silky spring/VFX ticks.
pub fn set_timer_resolution_1ms(enable: bool) {
    static FNS: OnceLock<Option<(TimePeriodFn, TimePeriodFn)>> = OnceLock::new();
    let pair = FNS.get_or_init(|| unsafe {
        let hmod = LoadLibraryW(to_wide("winmm.dll").as_ptr());
        if hmod.is_null() {
            return None;
        }
        let begin = GetProcAddress(hmod, b"timeBeginPeriod\0".as_ptr())?;
        let end = GetProcAddress(hmod, b"timeEndPeriod\0".as_ptr())?;
        Some((std::mem::transmute(begin), std::mem::transmute(end)))
    });
    if let Some((begin_fn, end_fn)) = pair {
        unsafe {
            if enable {
                let _ = begin_fn(1);
            } else {
                let _ = end_fn(1);
            }
        }
    }
}

/// DPI scale factor for `hwnd` (e.g. `1.25` for 125% scaling), clamped to `1.0..=3.0`.
pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(1.0, 3.0)
        }
    }
}

/// Returns `true` if any visible, non-minimized normal application window reaches below `threshold_y`.
/// When `false`, the user is looking at the Desktop (or only small windows above the bar).
pub fn has_window_reaching_bottom(own_hwnds: &[isize], threshold_y: i32) -> bool {
    struct Ctx<'a> {
        own: &'a [isize],
        threshold_y: i32,
        found: bool,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut Ctx<'_>);
        let raw = hwnd as isize;
        if ctx.own.contains(&raw) {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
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
        if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
            return 1;
        }
        if GetWindowTextLengthW(hwnd) <= 0 {
            return 1;
        }
        let mut cls_buf = [0u16; 64];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return 1;
            }
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) != 0 {
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            if w > 120 && h > 80 && r.bottom > ctx.threshold_y {
                ctx.found = true;
                return 0;
            }
        }
        1
    }

    let mut ctx = Ctx {
        own: own_hwnds,
        threshold_y,
        found: false,
    };
    unsafe {
        EnumWindows(Some(cb), &mut ctx as *mut Ctx<'_> as LPARAM);
    }
    ctx.found
}

/// Returns `true` when the foreground application is an exclusive or borderless fullscreen
/// app/game (`Alt+Enter`, `F11`, D3D fullscreen). Normal maximized apps with title bars
/// (`WS_CAPTION` / `WS_THICKFRAME`) return `false`.
pub fn is_fullscreen_app_active(own_hwnds: &[isize]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || own_hwnds.contains(&(fg as isize)) {
            return false;
        }
        if IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return false;
        }
        let mut cls_buf = [0u16; 64];
        let clen = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "ApplicationManager_DesktopShellWindow"
            ) {
                return false;
            }
        }

        let mut quns: i32 = 0;
        // QUNS_BUSY = 2, QUNS_RUNNING_D3D_FULL_SCREEN = 3
        if SHQueryUserNotificationState(&mut quns) == 0 && (quns == 2 || quns == 3) {
            return true;
        }

        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return false;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(fg, &mut r) == 0 {
            return false;
        }
        let mr = mi.rcMonitor;
        let covers_monitor =
            r.left <= mr.left && r.top <= mr.top && r.right >= mr.right && r.bottom >= mr.bottom;
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        let borderless = (style & WS_CAPTION) != WS_CAPTION && (style & WS_THICKFRAME) == 0;
        covers_monitor && borderless
    }
}

/// Register a reusable window class once per process.
pub fn register_class(
    class_name: &str,
    wnd_proc: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
) -> bool {
    let name = to_wide(class_name);
    let hinstance = unsafe { GetModuleHandleW(null()) };
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: wnd_proc.or(Some(DefWindowProcW)),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
        hIconSm: null_mut(),
    };
    unsafe { RegisterClassExW(&wc) != 0 }
}

/// Live GPU-composited DWM Thumbnail handle bound inside a preview `GlassWindow`.
pub struct DwmThumbnail {
    handle: isize,
}

impl DwmThumbnail {
    pub fn register(dest_hwnd: HWND, src_hwnd: HWND) -> Option<Self> {
        let mut handle: isize = 0;
        let hr = unsafe { DwmRegisterThumbnail(dest_hwnd, src_hwnd, &mut handle) };
        if hr == 0 && handle != 0 {
            Some(Self { handle })
        } else {
            None
        }
    }

    /// Aspect-fit the live thumbnail inside `dest` (dest-window client coords).
    pub fn update_fit(&self, dest_left: i32, dest_top: i32, dest_right: i32, dest_bottom: i32) {
        let box_w = (dest_right - dest_left).max(1) as f32;
        let box_h = (dest_bottom - dest_top).max(1) as f32;
        let mut src_size: SIZE = unsafe { std::mem::zeroed() };
        let (fit_l, fit_t, fit_r, fit_b) =
            if unsafe { DwmQueryThumbnailSourceSize(self.handle, &mut src_size) } == 0
                && src_size.cx > 0
                && src_size.cy > 0
            {
                let sw = src_size.cx as f32;
                let sh = src_size.cy as f32;
                let scale = (box_w / sw).min(box_h / sh);
                let tw = sw * scale;
                let th = sh * scale;
                let ox = dest_left as f32 + (box_w - tw) * 0.5;
                let oy = dest_top as f32 + (box_h - th) * 0.5;
                (ox as i32, oy as i32, (ox + tw) as i32, (oy + th) as i32)
            } else {
                (dest_left, dest_top, dest_right, dest_bottom)
            };

        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: fit_l,
                top: fit_t,
                right: fit_r,
                bottom: fit_b,
            },
            rcSource: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            opacity: 255,
            fVisible: 1,
            fSourceClientAreaOnly: 0,
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.handle, &props);
        }
    }
}

impl Drop for DwmThumbnail {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
            self.handle = 0;
        }
    }
}

/// Cached top-down 32bpp premultiplied BGRA DIB backing buffer.
struct DibBuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    w: u32,
    h: u32,
}

impl DibBuffer {
    fn empty() -> Self {
        Self {
            mem_dc: null_mut(),
            bitmap: null_mut(),
            bits: null_mut(),
            w: 0,
            h: 0,
        }
    }

    fn release(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
                self.bitmap = null_mut();
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
                self.mem_dc = null_mut();
            }
        }
        self.bits = null_mut();
        self.w = 0;
        self.h = 0;
    }

    fn ensure(&mut self, width: u32, height: u32) -> bool {
        if !self.bitmap.is_null() && self.w == width && self.h == height {
            return true;
        }
        self.release();
        unsafe {
            let mem_dc = CreateCompatibleDC(null_mut());
            if mem_dc.is_null() {
                return false;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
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
            let mut bits: *mut std::ffi::c_void = null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                return false;
            }
            SelectObject(mem_dc, bitmap);
            self.mem_dc = mem_dc;
            self.bitmap = bitmap;
            self.bits = bits as *mut u8;
            self.w = width;
            self.h = height;
            true
        }
    }

    fn write_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        let expected = (width as usize) * (height as usize) * 4;
        if rgba.len() < expected {
            return false;
        }
        if !self.ensure(width, height) {
            return false;
        }
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, expected);
            for (d, s) in dst.chunks_exact_mut(4).zip(rgba[..expected].chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        }
        true
    }
}

impl Drop for DibBuffer {
    fn drop(&mut self) {
        self.release();
    }
}

/// Native Windows 11 floating glass window.
/// - `create_layered(...)`: pure per-pixel 256-level alpha via `UpdateLayeredWindow`
///   (zero rectangular DWM blur box, razor-smooth anti-aliased rounded corners).
/// - `create(...)`: DWM blur-behind HWND for `preview_win` embedding live `DwmThumbnail`.
pub struct GlassWindow {
    hwnd: HWND,
    dib: DibBuffer,
    visible: bool,
    layered: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl GlassWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn create_layered(
        class_name: &str,
        title: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        focusable: bool,
    ) -> Option<Self> {
        let cls = to_wide(class_name);
        let ttl = to_wide(title);
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let mut ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if !focusable {
            ex_style |= WS_EX_NOACTIVATE;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                cls.as_ptr(),
                ttl.as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        Some(Self {
            hwnd,
            dib: DibBuffer::empty(),
            visible: false,
            layered: true,
            x,
            y,
            w: w.max(0) as u32,
            h: h.max(0) as u32,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create(
        class_name: &str,
        title: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        focusable: bool,
        dark_mode: bool,
        _opacity_pct: u8,
    ) -> Option<Self> {
        let cls = to_wide(class_name);
        let ttl = to_wide(title);
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let mut ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if !focusable {
            ex_style |= WS_EX_NOACTIVATE;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                cls.as_ptr(),
                ttl.as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        apply_dwm_preview(hwnd, dark_mode);
        Some(Self {
            hwnd,
            dib: DibBuffer::empty(),
            visible: false,
            layered: false,
            x,
            y,
            w: w.max(0) as u32,
            h: h.max(0) as u32,
        })
    }

    pub fn bring_to_topmost(&self) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn x(&self) -> i32 {
        self.x
    }

    pub fn y(&self) -> i32 {
        self.y
    }

    pub fn width(&self) -> u32 {
        self.w
    }

    pub fn height(&self) -> u32 {
        self.h
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_pos(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.x = x;
        self.y = y;
        self.w = w.max(0) as u32;
        self.h = h.max(0) as u32;
        unsafe {
            SetWindowPos(self.hwnd, null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    pub fn set_border_color(&self, rgb: (u8, u8, u8)) {
        const DWMWA_BORDER_COLOR: u32 = 34;
        let colorref: u32 = (rgb.0 as u32) | ((rgb.1 as u32) << 8) | ((rgb.2 as u32) << 16);
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_BORDER_COLOR,
                &colorref as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub fn show(&mut self) {
        if !self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }
    }

    pub fn show_and_focus(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            let fg = GetForegroundWindow();
            let fg_tid = if !fg.is_null() {
                GetWindowThreadProcessId(fg, null_mut())
            } else {
                0
            };
            let cur_tid = GetCurrentThreadId();
            let attached = fg_tid != 0 && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let _ = BringWindowToTop(self.hwnd);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetActiveWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, 0);
            }
            if GetForegroundWindow() != self.hwnd {
                // Break Windows foreground lock when invoked from a NOACTIVATE taskbar/hook.
                keybd_event(VK_MENU as u8, 0, 0, 0);
                keybd_event(0xE8, 0, 0, 0);
                keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
                let _ = BringWindowToTop(self.hwnd);
                let _ = SetForegroundWindow(self.hwnd);
                let _ = SetActiveWindow(self.hwnd);
                let _ = SetFocus(self.hwnd);
            }
        }
        self.visible = true;
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn release_buffer(&mut self) {
        self.dib.release();
    }

    pub fn update_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> bool {
        if !self.dib.write_rgba(rgba, width, height) {
            return false;
        }
        if self.layered {
            unsafe {
                let dst_pos = POINT { x: self.x, y: self.y };
                let size = SIZE {
                    cx: width as i32,
                    cy: height as i32,
                };
                let src_pos = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let ok = windows_sys::Win32::UI::WindowsAndMessaging::UpdateLayeredWindow(
                    self.hwnd,
                    null_mut(),
                    &dst_pos,
                    &size,
                    self.dib.mem_dc,
                    &src_pos,
                    COLORREF::default(),
                    &blend,
                    ULW_ALPHA,
                );
                ok != 0
            }
        } else {
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
            true
        }
    }

    pub fn paint(&self, hdc: HDC) {
        if self.dib.bitmap.is_null() || self.dib.mem_dc.is_null() {
            return;
        }
        unsafe {
            BitBlt(
                hdc,
                0,
                0,
                self.dib.w as i32,
                self.dib.h as i32,
                self.dib.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }
}

impl Drop for GlassWindow {
    fn drop(&mut self) {
        self.dib.release();
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
    }
}

fn apply_dwm_preview(hwnd: HWND, dark_mode: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;

    let dark: i32 = if dark_mode { 1 } else { 0 };
    let border: u32 = if dark_mode { 0x00_80_74_78 } else { 0x00_E2_E8_F0 };

    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &DWMWCP_ROUND as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Per-pixel alpha layered popup window used for the click-through Sakuga VFX overlay.
pub struct LayeredWindow {
    hwnd: HWND,
    dib: DibBuffer,
    visible: bool,
    x: i32,
    y: i32,
}

impl LayeredWindow {
    pub fn create(
        class_name: &str,
        title: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        click_through: bool,
    ) -> Option<Self> {
        let cls = to_wide(class_name);
        let ttl = to_wide(title);
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let mut ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if click_through {
            ex_style |= WS_EX_TRANSPARENT;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                cls.as_ptr(),
                ttl.as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        Some(Self {
            hwnd,
            dib: DibBuffer::empty(),
            visible: false,
            x,
            y,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn set_pos(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.x = x;
        self.y = y;
        unsafe {
            SetWindowPos(self.hwnd, null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    pub fn show(&mut self) {
        if !self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }
        self.bring_to_topmost();
    }

    pub fn bring_to_topmost(&self) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn release_buffer(&mut self) {
        self.dib.release();
    }

    pub fn present_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> bool {
        if !self.dib.write_rgba(rgba, width, height) {
            return false;
        }
        unsafe {
            let dst_pos = POINT { x: self.x, y: self.y };
            let size = SIZE {
                cx: width as i32,
                cy: height as i32,
            };
            let src_pos = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = windows_sys::Win32::UI::WindowsAndMessaging::UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &dst_pos,
                &size,
                self.dib.mem_dc,
                &src_pos,
                COLORREF::default(),
                &blend,
                ULW_ALPHA,
            );
            ok != 0
        }
    }

    pub fn rect(&self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.dib.w as i32,
            bottom: self.y + self.dib.h as i32,
        }
    }
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        self.dib.release();
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
    }
}
