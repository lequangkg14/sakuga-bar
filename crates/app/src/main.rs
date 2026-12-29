#![windows_subsystem = "windows"]

mod config;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use motion::Spring;
use platform::apps::{
    activate_or_toggle, close_window, enumerate_background_apps, enumerate_windows_cached,
    extract_file_icon_rgba, launch_path, load_pinned_apps, lock_workstation, quit_background_app,
    scan_start_menu_apps, AppWindow, BackgroundApp, PinnedApp, StartApp,
};
use platform::autostart::{is_autostart_enabled, set_autostart_enabled};
use platform::clipboard::{
    cleanup_legacy_bmp_clips, clipboard_sequence, init_ole, read_clipboard_text,
    save_clipboard_image_if_any, scan_recent_media_clips, start_file_drag, write_clipboard_media,
    write_clipboard_text, MediaClip,
};
use platform::keyboard::{
    reset_win_key_state, set_start_menu_open, WinKeyHook, WM_APP_LOCK_WORKSTATION,
    WM_APP_TOGGLE_START,
};
use platform::media::{
    get_audio_state, media_next, media_play_pause, media_prev, set_master_volume_pct,
    toggle_master_mute,
};
use platform::network::{
    bt_status_summary, is_bt_enabled, is_wifi_enabled, scan_bluetooth_devices, scan_wifi_networks,
    set_bt_enabled, set_wifi_enabled, trigger_wifi_scan, wifi_connect, wifi_disconnect,
    wifi_status_summary, BtDevice, WifiNetwork,
};
use platform::notifications::{read_windows_notifications, NotificationItem};
use platform::power::{
    has_pending_windows_update, hibernate_pc, open_windows_update, restart_pc, shutdown_pc,
    sign_out_user, sleep_pc, update_and_restart_pc, update_and_shutdown_pc,
};
use platform::sysinfo::{
    list_drives, local_date_short, local_datetime, sample_battery, sample_nvidia_gpu_once,
    top_ram_processes, BatteryStatus, CpuSampler, GpuSampler, ProcessUsage, SystemMetrics,
    ThermalSampler, ThermalStats,
};
use platform::taskbar::{
    ensure_taskbar_hidden, hide_windows_taskbar, restore_windows_taskbar, run_guard,
    set_work_area_bottom, spawn_guard_process,
};
use platform::window::{
    capture_mouse, cursor_pos, disable_ime, dwm_flush, focus_hwnd, has_window_reaching_bottom,
    init_dpi_awareness, is_fullscreen_app_active, is_mouse_button_down, primary_screen_size,
    register_class, register_session_notifications, release_mouse, set_timer_resolution_1ms,
    unregister_session_notifications, window_dpi_scale, DwmThumbnail, GlassWindow, LayeredWindow,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use render::{
    BarAction, BarItem, BarRenderer, BarVisibility, BtRowView, CalendarAction, CalendarHitTarget,
    ContextAction, ContextHitTarget, HitTarget, HomeAction, HomeHitTarget, HomeTab, HomeView,
    InspectorKind, InspectorRow, ItemRect, MediaClipView, NotificationView, PreviewCardHit,
    PreviewCardView, StartAction, StartHitTarget, StartMenuItem, StartView, TrayAction,
    TrayAppView, TrayHitTarget, WifiRowView,
};
use tiny_skia::{Color, Pixmap};
use vfx::FxEngine;
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, PostQuitMessage, SetTimer,
    TranslateMessage, MSG, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_TIMER,
};

const TIMER_SLOW: usize = 1; // 1500ms clock, telemetry sync, clipboard & taskbar guard tick
const TIMER_ANIM: usize = 2; // 10ms (~100fps) ONLY while springs/VFX/auto-hide/hover lift are active
const TIMER_HOVER: usize = 3; // 40ms cursor/edge/outside-click check
const VK_BACK: usize = 0x08;
const VK_RETURN: usize = 0x0D;
const VK_ESCAPE: usize = 0x1B;
const MAX_CLIPS: usize = 5;

#[derive(Clone)]
struct WindowEntry {
    hwnd: isize,
    title: String,
    is_active: bool,
    icon_w: u32,
    icon_h: u32,
    icon_rgba: Option<Vec<u8>>,
}

enum SlotKind {
    Running {
        hwnd: isize,
        title: String,
        exe_name: String,
        is_active: bool,
        is_pinned: bool,
        icon_w: u32,
        icon_h: u32,
        icon_rgba: Option<Vec<u8>>,
        windows: Vec<WindowEntry>,
    },
    Pinned {
        name: String,
        path: String,
        target_exe: String,
        icon_w: u32,
        icon_h: u32,
        icon_rgba: Option<Vec<u8>>,
    },
}

impl SlotKind {
    fn key(&self) -> isize {
        match self {
            SlotKind::Running { hwnd, .. } => *hwnd,
            SlotKind::Pinned { path, .. } => {
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in path.as_bytes() {
                    h ^= *b as u64;
                    h = h.wrapping_mul(0x1000_0000_01b3);
                }
                -((h & 0x3fff_ffff) as isize + 1)
            }
        }
    }

    fn title(&self) -> &str {
        match self {
            SlotKind::Running { title, .. } => title,
            SlotKind::Pinned { name, .. } => name,
        }
    }

    fn exe_key(&self) -> String {
        match self {
            SlotKind::Running { exe_name, title, .. } => {
                if !exe_name.is_empty() {
                    exe_name.to_lowercase()
                } else {
                    strip_zw(title).to_lowercase()
                }
            }
            SlotKind::Pinned { target_exe, name, .. } => {
                if !target_exe.is_empty() {
                    target_exe.to_lowercase()
                } else {
                    strip_zw(name).to_lowercase()
                }
            }
        }
    }

    fn is_active(&self) -> bool {
        matches!(self, SlotKind::Running { is_active: true, .. })
    }

    fn is_running(&self) -> bool {
        matches!(self, SlotKind::Running { .. })
    }

    fn is_pinned(&self) -> bool {
        match self {
            SlotKind::Running { is_pinned, .. } => *is_pinned,
            SlotKind::Pinned { .. } => true,
        }
    }

    fn hwnd(&self) -> Option<isize> {
        match self {
            SlotKind::Running { hwnd, .. } => Some(*hwnd),
            SlotKind::Pinned { .. } => None,
        }
    }

    fn icon(&self) -> (u32, u32, Option<&[u8]>) {
        match self {
            SlotKind::Running { icon_w, icon_h, icon_rgba, .. } => (*icon_w, *icon_h, icon_rgba.as_deref()),
            SlotKind::Pinned { icon_w, icon_h, icon_rgba, .. } => (*icon_w, *icon_h, icon_rgba.as_deref()),
        }
    }

    fn windows(&self) -> &[WindowEntry] {
        match self {
            SlotKind::Running { windows, .. } => windows.as_slice(),
            SlotKind::Pinned { .. } => &[],
        }
    }

    fn window_count(&self) -> usize {
        self.windows().len()
    }
}

struct TelemetrySnapshot {
    metrics: SystemMetrics,
    thermal: ThermalStats,
    cpu_top: Vec<ProcessUsage>,
    gpu_top: Vec<ProcessUsage>,
    nvml_pending: bool,
    version: u64,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            metrics: SystemMetrics::default(),
            thermal: ThermalStats::default(),
            cpu_top: Vec::new(),
            gpu_top: Vec::new(),
            nvml_pending: false,
            version: 0,
        }
    }
}

struct TelemetryControl {
    bar_visible: AtomicBool,
    thermal_inspector_open: AtomicBool,
    cpu_inspector_open: AtomicBool,
    gpu_inspector_open: AtomicBool,
    wake_now: AtomicBool,
    stop: AtomicBool,
}

fn spawn_telemetry_worker(
    shared: Arc<Mutex<TelemetrySnapshot>>,
    ctrl: Arc<TelemetryControl>,
) {
    let _ = std::thread::Builder::new()
        .name("sakuga-telemetry".to_string())
        .spawn(move || {
            let mut cpu_sampler = CpuSampler::new();
            let mut gpu_sampler = GpuSampler::new();
            let mut thermal_sampler = ThermalSampler::new();

            let mut last_bar = Instant::now() - Duration::from_secs(10);
            let mut last_ssd = Instant::now() - Duration::from_secs(30);
            let mut last_nvml = Instant::now() - Duration::from_secs(10);
            let mut last_thermal = ThermalStats::default();
            let mut version = 0u64;

            while !ctrl.stop.load(Ordering::Relaxed) {
                let wake = ctrl.wake_now.swap(false, Ordering::Relaxed);
                let bar_vis = ctrl.bar_visible.load(Ordering::Relaxed);
                let th_open = ctrl.thermal_inspector_open.load(Ordering::Relaxed);
                let cpu_open = ctrl.cpu_inspector_open.load(Ordering::Relaxed);
                let gpu_open = ctrl.gpu_inspector_open.load(Ordering::Relaxed);

                let any_active = bar_vis || th_open || cpu_open || gpu_open;
                if !any_active {
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }

                let mut updated = false;
                let mut next_metrics = None;
                let mut next_cpu_top = None;
                let mut next_gpu_top = None;

                if wake || last_bar.elapsed() >= Duration::from_millis(2500) {
                    last_bar = Instant::now();
                    next_metrics = Some(cpu_sampler.sample_all(&mut gpu_sampler));
                    let ssd_due = last_ssd.elapsed() >= Duration::from_secs(10);
                    if ssd_due {
                        last_ssd = Instant::now();
                    }
                    last_thermal = thermal_sampler.sample_passive(ssd_due, &last_thermal);
                    if cpu_open {
                        next_cpu_top = Some(cpu_sampler.top_cpu_processes(6));
                    }
                    if gpu_open {
                        next_gpu_top = Some(gpu_sampler.top_gpu_processes(6));
                    }
                    updated = true;
                }

                let mut nvml_done = false;
                if th_open && (wake || last_nvml.elapsed() >= Duration::from_secs(3)) {
                    last_nvml = Instant::now();
                    let (gc, gname, gpwr, gused, gtot) = sample_nvidia_gpu_once();
                    last_thermal.gpu_c = gc;
                    if !gname.is_empty() {
                        last_thermal.gpu_name = gname;
                    }
                    last_thermal.gpu_power_w = gpwr;
                    last_thermal.gpu_vram_used_mb = gused;
                    last_thermal.gpu_vram_total_mb = gtot;
                    nvml_done = true;
                    updated = true;
                }

                if updated {
                    if let Ok(mut snap) = shared.lock() {
                        if let Some(m) = next_metrics {
                            snap.metrics = m;
                        }
                        snap.thermal = last_thermal.clone();
                        if let Some(c) = next_cpu_top {
                            snap.cpu_top = c;
                        }
                        if let Some(g) = next_gpu_top {
                            snap.gpu_top = g;
                        }
                        if nvml_done {
                            snap.nvml_pending = false;
                        }
                        version = version.wrapping_add(1);
                        snap.version = version;
                    }
                }

                std::thread::sleep(Duration::from_millis(200));
            }
        });
}

#[derive(Clone, Copy)]
enum ActiveSlider {
    Volume(ItemRect),
    Opacity(ItemRect),
}

struct CtxTarget {
    exe_key: String,
    hwnd: Option<isize>,
    is_pinned: bool,
    is_running: bool,
}

struct AppState {
    cfg: config::Config,
    pins: config::PinOverrides,
    autostart_enabled: bool,
    try_mode: bool,
    // 8 independent native Windows 11 GPU-composited Liquid Glass islands
    cpu_win: GlassWindow,
    ram_win: GlassWindow,
    gpu_win: GlassWindow,
    disk_win: GlassWindow,
    temp_win: GlassWindow,
    pill_win: GlassWindow,
    apps_win: GlassWindow,
    status_win: GlassWindow,
    // Click-through Sakuga VFX overlay & lazy popup panels
    vfx_win: LayeredWindow,
    start_win: GlassWindow,
    home_win: GlassWindow,
    inspector_win: GlassWindow,
    ctx_win: GlassWindow,
    calendar_win: GlassWindow,
    preview_win: GlassWindow,
    tray_win: GlassWindow,
    renderer: BarRenderer,
    fx: FxEngine,
    telemetry_shared: Arc<Mutex<TelemetrySnapshot>>,
    telemetry_ctrl: Arc<TelemetryControl>,
    last_telemetry_ver: u64,
    metrics: SystemMetrics,
    thermal: ThermalStats,
    cpu_top: Vec<ProcessUsage>,
    gpu_top: Vec<ProcessUsage>,
    nvml_pending: bool,
    battery: BatteryStatus,
    base_pinned: Vec<PinnedApp>,
    slots: Vec<SlotKind>,
    scales: Vec<Spring>,
    island_lift: [Spring; 8],
    hovered_island_idx: Option<usize>,
    apps_targets: Vec<HitTarget>,
    status_targets: Vec<HitTarget>,
    hovered: Option<BarAction>,
    hovered_island: Option<InspectorKind>,
    last_active_hwnd: Option<isize>,
    active_title: String,
    clock: String,
    date_str: String,
    dpi_scale: f32,
    island_h: u32,
    bar_x: i32,
    bar_y: i32,
    bar_total_w: i32,
    last_reserved_bottom: i32,
    icon_cache: HashMap<isize, (u32, u32, Option<Vec<u8>>)>,
    anim_running: bool,
    last_frame: Instant,
    prev_mouse_down: bool,
    // Cached persistent island pixmaps (zero per-frame heap allocs during hover/VFX)
    island_pixmaps: [Option<Pixmap>; 8],
    vfx_pixmap: Option<Pixmap>,
    // Custom Start Menu state (lazy-loaded & freed when closed)
    start_apps: Vec<StartApp>,
    start_icons: HashMap<String, (u32, u32, Option<Vec<u8>>)>,
    start_query: String,
    start_filtered: Vec<usize>,
    start_targets: Vec<StartHitTarget>,
    start_hovered: Option<StartAction>,
    start_view: StartView,
    start_update_pending: bool,
    start_power_confirm: Option<StartAction>,
    start_pixmap: Option<Pixmap>,
    start_w: u32,
    start_h: u32,
    // Expandable Home Panel state
    home_view: HomeView,
    home_tab: HomeTab,
    home_targets: Vec<HomeHitTarget>,
    home_hovered: Option<HomeAction>,
    home_hover_anim: Spring,
    home_fx: FxEngine,
    home_pixmap: Option<Pixmap>,
    home_w: u32,
    home_h: u32,
    wifi_on: bool,
    wifi_signal: u8,
    wifi_ssid: Option<String>,
    bt_on: bool,
    bt_connected: bool,
    radio_poll_counter: u8,
    radio_sync_at: Option<Instant>,
    audio_vol: u8,
    audio_muted: bool,
    active_slider: Option<ActiveSlider>,
    vol_frac_smooth: f32,
    slider_knob_scale: Spring,
    slider_glow: Spring,
    notifications: Vec<NotificationItem>,
    notif_dismissed: HashSet<i64>,
    notif_scroll: usize,
    clip_seq: u32,
    clips: Vec<String>,
    media_clips: Vec<MediaClip>,
    pending_drag: Option<(String, f32, f32)>,
    is_dragging: bool,
    clip_feedback: Option<(String, Instant)>,
    wifi_nets: Vec<WifiNetwork>,
    wifi_scroll: usize,
    wifi_scan_at: Option<Instant>,
    wifi_scan_pass: u8,
    bt_devices: Vec<BtDevice>,
    // Telemetry / Quota Inspector popup
    inspector_kind: Option<InspectorKind>,
    inspector_pixmap: Option<Pixmap>,
    inspector_w: u32,
    inspector_h: u32,
    // Dedicated Calendar popup
    cal_year: i32,
    cal_month: u32,
    cal_targets: Vec<CalendarHitTarget>,
    cal_hovered: Option<CalendarAction>,
    cal_pixmap: Option<Pixmap>,
    cal_w: u32,
    cal_h: u32,
    // App right-click Context Menu
    ctx_target: Option<CtxTarget>,
    ctx_targets: Vec<ContextHitTarget>,
    ctx_hovered: Option<ContextAction>,
    ctx_pixmap: Option<Pixmap>,
    ctx_w: u32,
    // Live DWM hover window preview (supports multi-window grouped strips)
    preview_items: Vec<WindowEntry>,
    preview_thumbs: Vec<Option<DwmThumbnail>>,
    preview_hits: Vec<PreviewCardHit>,
    preview_hovered_card: Option<usize>,
    preview_hovered_close: Option<usize>,
    preview_pixmap: Option<Pixmap>,
    preview_w: u32,
    preview_h: u32,
    preview_leave_at: Option<Instant>,
    // Hidden tray / background apps overflow popup
    tray_apps: Vec<BackgroundApp>,
    tray_targets: Vec<TrayHitTarget>,
    tray_hovered: Option<TrayAction>,
    tray_scroll: usize,
    tray_pixmap: Option<Pixmap>,
    tray_w: u32,
    tray_h: u32,
    win_hook: Option<WinKeyHook>,
    hover_tick_count: u32,
    unlock_rehide_at: Option<Instant>,
    unlock_rehide_pass: u8,
    // Smart auto-hide spring state
    bar_reveal: Spring,
    bar_hidden: bool,
    desktop_obstructed: bool,
    fullscreen_suppressed: bool,
    hide_grace_since: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--restore") {
        restore_windows_taskbar();
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--guard") {
        if let Some(pid_str) = args.get(pos + 1) {
            if let Ok(pid) = pid_str.parse::<u32>() {
                run_guard(pid);
            }
        }
        return;
    }

    let try_mode = args.iter().any(|a| a == "--try");
    let cfg = config::Config::load_or_default();
    let pins = config::PinOverrides::load();
    let dark = cfg.is_dark();
    let opacity = cfg.glass_opacity;

    init_dpi_awareness();
    init_ole();
    cleanup_legacy_bmp_clips();

    let _guard = if !try_mode {
        hide_windows_taskbar(cfg.auto_hide);
        spawn_guard_process().ok()
    } else {
        None
    };

    register_class("SakugaGlassIsland", Some(island_wnd_proc));
    register_class("SakugaStartMenu", Some(start_wnd_proc));
    register_class("SakugaHomePanel", Some(home_wnd_proc));
    register_class("SakugaInspector", Some(inspector_wnd_proc));
    register_class("SakugaContextMenu", Some(ctx_wnd_proc));
    register_class("SakugaCalendar", Some(calendar_wnd_proc));
    register_class("SakugaTrayPopup", Some(tray_wnd_proc));
    register_class("SakugaPreview", Some(preview_wnd_proc));
    register_class("SakugaVfxOverlay", None);

    let mk_island = |title: &str| {
        GlassWindow::create_layered("SakugaGlassIsland", title, 0, 0, 100, 56, false)
    };
    let (
        Some(cpu_win),
        Some(ram_win),
        Some(gpu_win),
        Some(disk_win),
        Some(temp_win),
        Some(pill_win),
        Some(apps_win),
        Some(status_win),
    ) = (
        mk_island("SakugaCPU"),
        mk_island("SakugaRAM"),
        mk_island("SakugaGPU"),
        mk_island("SakugaDisk"),
        mk_island("SakugaTemp"),
        mk_island("SakugaPill"),
        mk_island("SakugaApps"),
        mk_island("SakugaStatus"),
    ) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    // Pure per-pixel layered glass for all islands & popups (zero rectangular DWM box!).
    // Only Start Menu is focusable on open so typing starts immediately after tapping Win key.
    // All other popups use WS_EX_NOACTIVATE so clicking outside apps works on CLICK #1!
    let Some(start_win) = GlassWindow::create_layered("SakugaStartMenu", "SakugaStart", 0, 0, 560, 440, true) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    disable_ime(start_win.hwnd());
    let Some(home_win) = GlassWindow::create_layered("SakugaHomePanel", "SakugaHome", 0, 0, 460, 535, false) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(inspector_win) = GlassWindow::create_layered("SakugaInspector", "SakugaInspector", 0, 0, 340, 334, false) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(ctx_win) = GlassWindow::create_layered("SakugaContextMenu", "SakugaContext", 0, 0, 196, 92, false) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(calendar_win) = GlassWindow::create_layered("SakugaCalendar", "SakugaCalendar", 0, 0, 320, 346, false) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(tray_win) = GlassWindow::create_layered("SakugaTrayPopup", "SakugaTray", 0, 0, 310, 340, false) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(preview_win) = GlassWindow::create("SakugaPreview", "SakugaPreview", 0, 0, 270, 184, false, dark, opacity) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };
    let Some(vfx_win) = LayeredWindow::create("SakugaVfxOverlay", "SakugaVfx", 0, 0, 900, 260, true) else {
        if !try_mode { restore_windows_taskbar(); }
        return;
    };

    let dpi_scale = window_dpi_scale(cpu_win.hwnd());

    let island_h = ((cfg.bar_height.clamp(38, 72) + 6) as f32 * dpi_scale).round().clamp(44.0, 156.0) as u32;
    let start_w = (560.0 * dpi_scale).round() as u32;
    let start_h = (440.0 * dpi_scale).round() as u32;
    let home_w = (460.0 * dpi_scale).round() as u32;
    let home_h = (525.0 * dpi_scale).round() as u32;
    let inspector_w = (340.0 * dpi_scale).round() as u32;
    let inspector_h = (334.0 * dpi_scale).round() as u32;
    let cal_w = (320.0 * dpi_scale).round() as u32;
    let cal_h = (346.0 * dpi_scale).round() as u32;
    let tray_w = (310.0 * dpi_scale).round() as u32;
    let tray_h = (340.0 * dpi_scale).round() as u32;
    let ctx_w = (196.0 * dpi_scale).round() as u32;
    let preview_w = (270.0 * dpi_scale).round() as u32;
    let preview_h = (184.0 * dpi_scale).round() as u32;

    let win_hook = if !try_mode {
        WinKeyHook::install(apps_win.hwnd())
    } else {
        None
    };

    let telemetry_shared = Arc::new(Mutex::new(TelemetrySnapshot::default()));
    let telemetry_ctrl = Arc::new(TelemetryControl {
        bar_visible: AtomicBool::new(true),
        thermal_inspector_open: AtomicBool::new(false),
        cpu_inspector_open: AtomicBool::new(false),
        gpu_inspector_open: AtomicBool::new(false),
        wake_now: AtomicBool::new(true),
        stop: AtomicBool::new(false),
    });
    spawn_telemetry_worker(Arc::clone(&telemetry_shared), Arc::clone(&telemetry_ctrl));
    let metrics = SystemMetrics::default();
    let thermal = ThermalStats::default();
    let battery = sample_battery();
    let (cal_year, cal_month, _, _, _, _) = local_datetime();
    let (audio_vol, audio_muted) = get_audio_state();
    let (wifi_on, wifi_signal, wifi_ssid) = wifi_status_summary();
    let (bt_on, bt_connected) = bt_status_summary();
    let base_pinned = load_pinned_apps();
    let init_seq = clipboard_sequence();
    let mut init_clips = Vec::new();
    if let Some(txt) = read_clipboard_text() {
        init_clips.push(txt);
    }

    let mut state = AppState {
        cfg,
        pins,
        autostart_enabled: is_autostart_enabled(),
        try_mode,
        cpu_win,
        ram_win,
        gpu_win,
        disk_win,
        temp_win,
        pill_win,
        apps_win,
        status_win,
        vfx_win,
        start_win,
        home_win,
        inspector_win,
        ctx_win,
        calendar_win,
        tray_win,
        preview_win,
        renderer: BarRenderer::new(),
        fx: FxEngine::new(),
        telemetry_shared,
        telemetry_ctrl,
        last_telemetry_ver: 0,
        metrics,
        thermal,
        cpu_top: Vec::new(),
        gpu_top: Vec::new(),
        nvml_pending: false,
        battery,
        base_pinned,
        slots: Vec::new(),
        scales: Vec::new(),
        island_lift: [Spring::snappy(0.0); 8],
        hovered_island_idx: None,
        apps_targets: Vec::new(),
        status_targets: Vec::new(),
        hovered: None,
        hovered_island: None,
        last_active_hwnd: None,
        active_title: String::new(),
        clock: platform::local_clock_hh_mm(),
        date_str: local_date_short(),
        dpi_scale,
        island_h,
        bar_x: 0,
        bar_y: 0,
        bar_total_w: 1120,
        last_reserved_bottom: -1,
        icon_cache: HashMap::new(),
        anim_running: false,
        last_frame: Instant::now(),
        prev_mouse_down: false,
        island_pixmaps: [None, None, None, None, None, None, None, None],
        vfx_pixmap: None,
        start_apps: Vec::new(),
        start_icons: HashMap::new(),
        start_query: String::new(),
        start_filtered: Vec::new(),
        start_targets: Vec::new(),
        start_hovered: None,
        start_view: StartView::Apps,
        start_update_pending: false,
        start_power_confirm: None,
        start_pixmap: None,
        start_w,
        start_h,
        home_view: HomeView::Main,
        home_tab: HomeTab::Notifications,
        home_targets: Vec::new(),
        home_hovered: None,
        home_hover_anim: Spring::snappy(0.0),
        home_fx: FxEngine::new(),
        home_pixmap: None,
        home_w,
        home_h,
        wifi_on,
        wifi_signal,
        wifi_ssid,
        bt_on,
        bt_connected,
        radio_poll_counter: 0,
        radio_sync_at: None,
        audio_vol,
        audio_muted,
        active_slider: None,
        vol_frac_smooth: audio_vol as f32 / 100.0,
        slider_knob_scale: Spring::snappy(1.0),
        slider_glow: Spring::snappy(0.0),
        notifications: Vec::new(),
        notif_dismissed: HashSet::new(),
        notif_scroll: 0,
        clip_seq: init_seq,
        clips: init_clips,
        media_clips: Vec::new(),
        pending_drag: None,
        is_dragging: false,
        clip_feedback: None,
        wifi_nets: Vec::new(),
        wifi_scroll: 0,
        wifi_scan_at: None,
        wifi_scan_pass: 0,
        bt_devices: Vec::new(),
        inspector_kind: None,
        inspector_pixmap: None,
        inspector_w,
        inspector_h,
        cal_year,
        cal_month,
        cal_targets: Vec::new(),
        cal_hovered: None,
        cal_pixmap: None,
        cal_w,
        cal_h,
        ctx_target: None,
        ctx_targets: Vec::new(),
        ctx_hovered: None,
        ctx_pixmap: None,
        ctx_w,
        preview_items: Vec::new(),
        preview_thumbs: Vec::new(),
        preview_hits: Vec::new(),
        preview_hovered_card: None,
        preview_hovered_close: None,
        preview_pixmap: None,
        preview_w,
        preview_h,
        preview_leave_at: None,
        tray_apps: Vec::new(),
        tray_targets: Vec::new(),
        tray_hovered: None,
        tray_scroll: 0,
        tray_pixmap: None,
        tray_w,
        tray_h,
        win_hook,
        hover_tick_count: 0,
        unlock_rehide_at: None,
        unlock_rehide_pass: 0,
        bar_reveal: Spring::snappy(1.0),
        bar_hidden: false,
        desktop_obstructed: false,
        fullscreen_suppressed: false,
        hide_grace_since: None,
    };

    state.refresh_all();
    state.layout_and_render_all();
    let vis_flags: [bool; 8] = std::array::from_fn(|i| state.island_enabled(i));
    for (i, win) in [
        &mut state.cpu_win,
        &mut state.ram_win,
        &mut state.gpu_win,
        &mut state.disk_win,
        &mut state.temp_win,
        &mut state.pill_win,
        &mut state.apps_win,
        &mut state.status_win,
    ]
    .into_iter()
    .enumerate()
    {
        if vis_flags[i] {
            win.show();
        }
    }

    let timer_hwnd = state.apps_win.hwnd();
    STATE.with(|s| {
        *s.borrow_mut() = Some(state);
    });

    register_session_notifications(timer_hwnd);
    unsafe {
        SetTimer(timer_hwnd, TIMER_SLOW, 1500, None);
        SetTimer(timer_hwnd, TIMER_HOVER, 50, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    unregister_session_notifications(timer_hwnd);

    STATE.with(|s| {
        if let Ok(b) = s.try_borrow() {
            if let Some(st) = b.as_ref() {
                st.telemetry_ctrl.stop.store(true, Ordering::Relaxed);
            }
        }
    });
    set_timer_resolution_1ms(false);
    if !try_mode {
        restore_windows_taskbar();
    }
}

impl AppState {
    fn island_enabled(&self, idx: usize) -> bool {
        match idx {
            0 => self.cfg.show_cpu,
            1 => self.cfg.show_ram,
            2 => self.cfg.show_gpu,
            3 => self.cfg.show_disk,
            4 => self.cfg.show_temp,
            5 => self.cfg.show_pill,
            _ => true,
        }
    }

    fn bar_visibility(&self) -> BarVisibility {
        BarVisibility {
            cpu: self.cfg.show_cpu,
            ram: self.cfg.show_ram,
            gpu: self.cfg.show_gpu,
            disk: self.cfg.show_disk,
            temp: self.cfg.show_temp,
            pill: self.cfg.show_pill,
            battery: self.cfg.show_battery,
            auto_hide: self.cfg.auto_hide,
            start_with_windows: self.autostart_enabled,
        }
    }

    fn own_hwnds(&self) -> [isize; 16] {
        [
            self.cpu_win.hwnd() as isize,
            self.ram_win.hwnd() as isize,
            self.gpu_win.hwnd() as isize,
            self.disk_win.hwnd() as isize,
            self.temp_win.hwnd() as isize,
            self.pill_win.hwnd() as isize,
            self.apps_win.hwnd() as isize,
            self.status_win.hwnd() as isize,
            self.start_win.hwnd() as isize,
            self.home_win.hwnd() as isize,
            self.inspector_win.hwnd() as isize,
            self.ctx_win.hwnd() as isize,
            self.calendar_win.hwnd() as isize,
            self.tray_win.hwnd() as isize,
            self.preview_win.hwnd() as isize,
            self.vfx_win.hwnd() as isize,
        ]
    }

    fn vfx_pad(&self) -> (i32, i32, i32) {
        let s = self.dpi_scale;
        (
            (130.0 * s).round() as i32,
            (180.0 * s).round() as i32,
            (32.0 * s).round() as i32,
        )
    }

    fn vfx_origin_for(&self, screen_x: f32, screen_y: f32) -> (f32, f32) {
        let (pad_x, pad_top, _) = self.vfx_pad();
        (
            screen_x - (self.bar_x - pad_x) as f32,
            screen_y - (self.bar_y - pad_top) as f32,
        )
    }

    fn close_all_popups(&mut self) {
        self.close_start_menu();
        self.close_home_panel();
        self.close_inspector();
        self.close_ctx_menu();
        self.close_calendar();
        self.close_tray_popup();
        self.close_preview();
    }

    fn any_popup_open(&self) -> bool {
        self.start_win.is_visible()
            || self.home_win.is_visible()
            || self.inspector_win.is_visible()
            || self.ctx_win.is_visible()
            || self.calendar_win.is_visible()
            || self.tray_win.is_visible()
    }

    fn point_in_open_popup(&self, cx: i32, cy: i32) -> bool {
        let hit = |w: &GlassWindow| {
            w.is_visible()
                && cx >= w.x()
                && cx <= w.x() + w.width() as i32
                && cy >= w.y()
                && cy <= w.y() + w.height() as i32
        };
        hit(&self.start_win)
            || hit(&self.home_win)
            || hit(&self.inspector_win)
            || hit(&self.ctx_win)
            || hit(&self.calendar_win)
            || hit(&self.tray_win)
    }

    fn apply_bar_reveal_pos(&mut self) {
        let (_, sh) = primary_screen_size();
        let hide_y = sh + 6;
        let show_y = self.bar_y;
        let base_y = (hide_y as f32 + (show_y - hide_y) as f32 * self.bar_reveal.pos).round() as i32;

        if self.bar_reveal.pos <= 0.01 && self.bar_reveal.target == 0.0 {
            if !self.bar_hidden {
                self.bar_hidden = true;
                self.telemetry_ctrl.bar_visible.store(self.inspector_win.is_visible(), Ordering::Relaxed);
                self.close_preview();
                for w in [
                    &mut self.cpu_win,
                    &mut self.ram_win,
                    &mut self.gpu_win,
                    &mut self.disk_win,
                    &mut self.temp_win,
                    &mut self.pill_win,
                    &mut self.apps_win,
                    &mut self.status_win,
                ] {
                    w.hide();
                }
                if !self.try_mode {
                    ensure_taskbar_hidden();
                }
            }
            return;
        }

        let vis_flags: [bool; 8] = std::array::from_fn(|i| self.island_enabled(i));
        if self.bar_hidden {
            self.bar_hidden = false;
            self.telemetry_ctrl.bar_visible.store(true, Ordering::Relaxed);
            self.telemetry_ctrl.wake_now.store(true, Ordering::Relaxed);
            self.sync_telemetry_from_worker();
            self.clock = platform::local_clock_hh_mm();
            self.date_str = local_date_short();
            self.battery = sample_battery();
            self.render_all_islands();
            for (i, w) in [
                &mut self.cpu_win,
                &mut self.ram_win,
                &mut self.gpu_win,
                &mut self.disk_win,
                &mut self.temp_win,
                &mut self.pill_win,
                &mut self.apps_win,
                &mut self.status_win,
            ]
            .into_iter()
            .enumerate()
            {
                if vis_flags[i] {
                    w.show();
                    w.bring_to_topmost();
                }
            }
        }

        let lifts: [f32; 8] = std::array::from_fn(|i| self.island_lift[i].pos);
        let lift_px = 4.0 * self.dpi_scale;
        let wins = [
            &mut self.cpu_win,
            &mut self.ram_win,
            &mut self.gpu_win,
            &mut self.disk_win,
            &mut self.temp_win,
            &mut self.pill_win,
            &mut self.apps_win,
            &mut self.status_win,
        ];
        for (i, w) in wins.into_iter().enumerate() {
            if !vis_flags[i] {
                continue;
            }
            let x = w.x();
            let width = w.width() as i32;
            let height = w.height() as i32;
            let iy = base_y - (lift_px * lifts[i]).round() as i32;
            w.set_pos(x, iy, width, height);
            w.bring_to_topmost();
        }
    }

    fn hide_bar_immediately(&mut self) {
        self.close_all_popups();
        self.fx.clear();
        self.vfx_win.hide();
        self.vfx_win.release_buffer();
        self.vfx_pixmap = None;
        self.hovered = None;
        self.hovered_island = None;
        self.hovered_island_idx = None;
        self.bar_reveal.pos = 0.0;
        self.bar_reveal.vel = 0.0;
        self.bar_reveal.target = 0.0;
        self.bar_hidden = true;
        self.telemetry_ctrl.bar_visible.store(false, Ordering::Relaxed);
        self.hide_grace_since = None;
        for w in [
            &mut self.cpu_win,
            &mut self.ram_win,
            &mut self.gpu_win,
            &mut self.disk_win,
            &mut self.temp_win,
            &mut self.pill_win,
            &mut self.apps_win,
            &mut self.status_win,
        ] {
            w.hide();
        }
        self.stop_anim_timer();
    }

    fn on_session_lock(&mut self) {
        self.close_all_popups();
        self.fx.clear();
        self.vfx_win.hide();
        self.vfx_win.release_buffer();
        self.vfx_pixmap = None;
        reset_win_key_state();
        dwm_flush();
    }

    fn on_session_unlock(&mut self) {
        self.close_all_popups();
        self.fx.clear();
        self.vfx_win.hide();
        self.vfx_win.release_buffer();
        self.vfx_pixmap = None;
        reset_win_key_state();
        if !self.try_mode {
            if let Some(h) = self.win_hook.as_mut() {
                h.reinstall(self.apps_win.hwnd());
            } else {
                self.win_hook = WinKeyHook::install(self.apps_win.hwnd());
            }
            hide_windows_taskbar(self.cfg.auto_hide);
            let _ = ensure_taskbar_hidden();
            self.unlock_rehide_at = Some(Instant::now());
            self.unlock_rehide_pass = 0;
        }
        self.refresh_all();
        self.layout_and_render_all();
        dwm_flush();
    }

    fn on_hover_tick(&mut self) {
        self.hover_tick_count = self.hover_tick_count.wrapping_add(1);
        if !self.try_mode {
            if let Some(t) = self.unlock_rehide_at {
                let elapsed = t.elapsed().as_millis();
                if self.unlock_rehide_pass == 0 && elapsed >= 800 {
                    self.unlock_rehide_pass = 1;
                    hide_windows_taskbar(self.cfg.auto_hide);
                    let _ = ensure_taskbar_hidden();
                    if let Some(h) = self.win_hook.as_mut() {
                        h.reinstall(self.apps_win.hwnd());
                    }
                } else if self.unlock_rehide_pass == 1 && elapsed >= 2200 {
                    self.unlock_rehide_at = None;
                    hide_windows_taskbar(self.cfg.auto_hide);
                    let _ = ensure_taskbar_hidden();
                    if let Some(h) = self.win_hook.as_mut() {
                        h.reinstall(self.apps_win.hwnd());
                    }
                }
            }
        }
        let own = self.own_hwnds();
        let slow_poll = self.hover_tick_count % 5 == 0;
        if !self.try_mode && slow_poll {
            let fs = is_fullscreen_app_active(&own);
            if fs {
                if !self.fullscreen_suppressed || !self.bar_hidden || self.any_popup_open() {
                    self.fullscreen_suppressed = true;
                    self.hide_bar_immediately();
                }
                return;
            }
            if self.fullscreen_suppressed {
                self.fullscreen_suppressed = false;
                self.hide_grace_since = None;
            }
        } else if self.fullscreen_suppressed {
            return;
        }
        if self.inspector_win.is_visible() && self.sync_telemetry_from_worker() {
            self.render_inspector();
        }
        let now_clock = platform::local_clock_hh_mm();
        if now_clock != self.clock {
            self.clock = now_clock;
            self.date_str = local_date_short();
            if !self.bar_hidden {
                self.render_status_island();
            }
            if self.calendar_win.is_visible() {
                self.render_calendar();
            }
        }
        if let Some(t) = self.radio_sync_at {
            if t.elapsed().as_millis() >= 1800 {
                self.radio_sync_at = None;
                self.refresh_quick_settings_state();
                if !self.bar_hidden {
                    self.render_status_island();
                }
                if self.home_win.is_visible() {
                    self.render_home_panel();
                }
            }
        }
        if self.home_win.is_visible() && self.home_view == HomeView::Wifi && self.wifi_on {
            if let Some(t) = self.wifi_scan_at {
                let elapsed = t.elapsed().as_millis();
                if self.wifi_scan_pass == 0 && elapsed >= 900 {
                    self.wifi_scan_pass = 1;
                    self.wifi_nets = scan_wifi_networks();
                    self.render_home_panel();
                } else if self.wifi_scan_pass == 1 && elapsed >= 2200 {
                    self.wifi_scan_at = None;
                    self.wifi_nets = scan_wifi_networks();
                    let max_scroll = self.wifi_nets.len().saturating_sub(8);
                    if self.wifi_scroll > max_scroll {
                        self.wifi_scroll = max_scroll;
                    }
                    self.render_home_panel();
                }
            }
        }
        let (cx, cy) = cursor_pos();
        let (sw, sh) = primary_screen_size();

        let in_bar_band = !self.bar_hidden
            && cx >= self.bar_x - 8
            && cx <= self.bar_x + self.bar_total_w + 8
            && cy >= self.bar_y - 10
            && cy <= sh;

        let in_preview = self.preview_win.is_visible()
            && cx >= self.preview_win.x()
            && cx <= self.preview_win.x() + self.preview_win.width() as i32
            && cy >= self.preview_win.y()
            && cy <= self.preview_win.y() + self.preview_win.height() as i32;

        // Vertical corridor between the hovered app icon and the preview card above it
        // so moving the mouse UP to click the X button never closes the preview prematurely.
        let in_preview_bridge = self.preview_win.is_visible()
            && cx >= self.preview_win.x() - 6
            && cx <= self.preview_win.x() + self.preview_win.width() as i32 + 6
            && cy >= self.preview_win.y() - 4
            && cy <= self.bar_y + self.island_h as i32;

        // 1-click outside dismissal for WS_EX_NOACTIVATE popups without swallowing external clicks!
        let down = is_mouse_button_down();
        if !self.is_dragging && self.active_slider.is_none() && down && !self.prev_mouse_down && self.any_popup_open() {
            if !self.point_in_open_popup(cx, cy) && !in_bar_band {
                self.close_all_popups();
            }
        }
        self.prev_mouse_down = down;

        let over_app_icon = matches!(self.hovered, Some(BarAction::App(_)));
        let keep_preview = in_preview || in_preview_bridge || over_app_icon;

        // Clear hover state once cursor leaves bar and preview.
        if !in_bar_band && !in_preview {
            if self.hovered.is_some() || self.hovered_island.is_some() || self.hovered_island_idx.is_some() {
                self.hovered = None;
                self.hovered_island = None;
                self.hovered_island_idx = None;
                for sp in &mut self.scales {
                    sp.set_target(1.0);
                }
                for l in &mut self.island_lift {
                    l.set_target(0.0);
                }
                self.ensure_anim_timer();
                self.render_all_islands();
            }
        }

        // Only dismiss preview after leaving preview + bridge corridor + app icon.
        if !keep_preview && self.preview_win.is_visible() {
            match self.preview_leave_at {
                None => self.preview_leave_at = Some(Instant::now()),
                Some(t) if t.elapsed().as_millis() >= 240 => self.close_preview(),
                Some(_) => {}
            }
        } else {
            self.preview_leave_at = None;
        }

        if !self.cfg.auto_hide || self.try_mode {
            return;
        }

        if slow_poll {
            self.desktop_obstructed = has_window_reaching_bottom(&own, self.bar_y);
        }

        let keep_visible = !self.desktop_obstructed
            || self.any_popup_open()
            || in_bar_band
            || in_preview
            || in_preview_bridge
            || cy >= sh - 4
            || (cx >= self.bar_x && cx <= self.bar_x + self.bar_total_w && cy >= self.bar_y - 14 && !self.bar_hidden)
            || sw <= 0;

        if keep_visible {
            self.hide_grace_since = None;
            if self.bar_reveal.target != 1.0 {
                self.bar_reveal.set_target(1.0);
                if self.bar_hidden {
                    self.bar_reveal.pos = self.bar_reveal.pos.max(0.05);
                    self.apply_bar_reveal_pos();
                }
                self.ensure_anim_timer();
            }
        } else {
            match self.hide_grace_since {
                None => self.hide_grace_since = Some(Instant::now()),
                Some(t) if t.elapsed().as_millis() >= 320 => {
                    if self.bar_reveal.target != 0.0 {
                        self.bar_reveal.set_target(0.0);
                        self.close_preview();
                        self.ensure_anim_timer();
                    }
                }
                Some(_) => {}
            }
        }
    }

    fn show_preview_for_slot(&mut self, slot_idx: usize, anchor_cx: i32) {
        let Some(slot) = self.slots.get(slot_idx) else {
            self.close_preview();
            return;
        };
        let items: Vec<WindowEntry> = slot.windows().iter().take(6).cloned().collect();
        if items.is_empty() {
            self.close_preview();
            return;
        }
        if self.any_popup_open() {
            return;
        }
        self.layout_preview_items(items, anchor_cx);
    }

    fn layout_preview_items(&mut self, items: Vec<WindowEntry>, anchor_cx: i32) {
        let n = items.len();
        if n == 0 {
            self.close_preview();
            return;
        }
        let s = self.dpi_scale;
        let (sw, _) = primary_screen_size();
        let (total_w, total_h) = if n == 1 {
            ((270.0 * s).round() as u32, (184.0 * s).round() as u32)
        } else {
            let outer = (8.0 * s).round() as i32;
            let gap = (8.0 * s).round() as i32;
            let max_total = (sw - 24).max(320);
            let card_w = (((max_total - outer * 2 - gap * (n as i32 - 1)) / n as i32)
                .min((240.0 * s).round() as i32))
                .max((156.0 * s).round() as i32);
            (
                (outer * 2 + card_w * n as i32 + gap * (n as i32 - 1)) as u32,
                (188.0 * s).round() as u32,
            )
        };
        self.preview_w = total_w;
        self.preview_h = total_h;
        let px = (anchor_cx - total_w as i32 / 2).clamp(12, (sw - total_w as i32 - 12).max(12));
        let py = (self.bar_y - total_h as i32 - (10.0 * s).round() as i32).max(12);
        self.preview_win.set_pos(px, py, total_w as i32, total_h as i32);

        let same_set = self.preview_items.len() == items.len()
            && self
                .preview_items
                .iter()
                .zip(items.iter())
                .all(|(a, b)| a.hwnd == b.hwnd);
        if !same_set {
            self.preview_thumbs = items
                .iter()
                .map(|w| DwmThumbnail::register(self.preview_win.hwnd(), w.hwnd as HWND))
                .collect();
            self.preview_hovered_card = None;
            self.preview_hovered_close = None;
        }
        self.preview_items = items;

        self.render_preview_strip();
        self.preview_win.show();
        self.preview_win.bring_to_topmost();
        for (thumb_opt, hit) in self.preview_thumbs.iter().zip(self.preview_hits.iter()) {
            if let Some(thumb) = thumb_opt {
                thumb.update_fit(
                    hit.thumb_rect.x.round() as i32,
                    hit.thumb_rect.y.round() as i32,
                    (hit.thumb_rect.x + hit.thumb_rect.w).round() as i32,
                    (hit.thumb_rect.y + hit.thumb_rect.h).round() as i32,
                );
            }
        }
    }

    fn render_preview_strip(&mut self) {
        let needs_new = self
            .preview_pixmap
            .as_ref()
            .map(|p| p.width() != self.preview_w || p.height() != self.preview_h)
            .unwrap_or(true);
        if needs_new {
            self.preview_pixmap = Pixmap::new(self.preview_w, self.preview_h);
        }
        let Some(pixmap) = self.preview_pixmap.as_mut() else { return; };
        let views: Vec<PreviewCardView<'_>> = self
            .preview_items
            .iter()
            .map(|w| PreviewCardView {
                title: &w.title,
                is_active: w.is_active,
                icon_w: w.icon_w,
                icon_h: w.icon_h,
                icon_rgba: w.icon_rgba.as_deref(),
            })
            .collect();
        self.preview_hits = self.renderer.draw_preview_strip(
            pixmap,
            &views,
            self.cfg.is_dark(),
            self.cfg.glass_opacity,
            self.dpi_scale,
            self.preview_hovered_card,
            self.preview_hovered_close,
        );
        self.preview_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn close_preview(&mut self) {
        self.preview_thumbs.clear();
        self.preview_items.clear();
        self.preview_hits.clear();
        self.preview_hovered_card = None;
        self.preview_hovered_close = None;
        self.preview_leave_at = None;
        self.preview_win.hide();
        self.preview_win.release_buffer();
        self.preview_pixmap = None;
        dwm_flush();
    }

    fn poll_clipboard(&mut self) {
        let seq = clipboard_sequence();
        if seq == self.clip_seq {
            return;
        }
        self.clip_seq = seq;
        if let Some(txt) = read_clipboard_text() {
            self.clips.retain(|c| c != &txt);
            self.clips.insert(0, txt);
            self.clips.truncate(MAX_CLIPS);
        } else {
            let _ = save_clipboard_image_if_any(seq);
        }
    }

    fn refresh_quick_settings_state(&mut self) {
        let (v, m) = get_audio_state();
        self.audio_vol = v;
        self.audio_muted = m;
        if self.active_slider.is_none() {
            self.vol_frac_smooth = v as f32 / 100.0;
        }
        let (won, wsig, wssid) = wifi_status_summary();
        self.wifi_on = won;
        self.wifi_signal = wsig;
        self.wifi_ssid = wssid;
        let (bon, bconn) = bt_status_summary();
        self.bt_on = bon;
        self.bt_connected = bconn;
    }

    fn sync_telemetry_from_worker(&mut self) -> bool {
        let Ok(snap) = self.telemetry_shared.try_lock() else {
            return false;
        };
        if snap.version == self.last_telemetry_ver {
            return false;
        }
        self.last_telemetry_ver = snap.version;
        self.metrics = snap.metrics;
        self.thermal = snap.thermal.clone();
        self.cpu_top = snap.cpu_top.clone();
        self.gpu_top = snap.gpu_top.clone();
        self.nvml_pending = snap.nvml_pending;
        true
    }

    fn refresh_all(&mut self) {
        let own = self.own_hwnds();
        let running: Vec<AppWindow> = enumerate_windows_cached(&own, &mut self.icon_cache);
        let _ = self.sync_telemetry_from_worker();
        self.battery = sample_battery();
        self.clock = platform::local_clock_hh_mm();
        self.date_str = local_date_short();
        self.poll_clipboard();

        if let Some(active) = running.iter().find(|a| a.is_active) {
            self.last_active_hwnd = Some(active.hwnd);
            self.active_title = active.title.clone();
        } else if let Some(first) = running.first() {
            if self.active_title.is_empty() {
                self.active_title = first.title.clone();
            }
        }

        struct GroupedApp {
            primary: AppWindow,
            windows: Vec<WindowEntry>,
        }
        let mut grouped: Vec<GroupedApp> = Vec::with_capacity(running.len());
        for w in running {
            let entry = WindowEntry {
                hwnd: w.hwnd,
                title: w.title.clone(),
                is_active: w.is_active,
                icon_w: w.icon_w,
                icon_h: w.icon_h,
                icon_rgba: w.icon_rgba.clone(),
            };
            if !w.exe_name.is_empty() {
                if let Some(existing) = grouped.iter_mut().find(|g| g.primary.exe_name == w.exe_name) {
                    if w.is_active && !existing.primary.is_active {
                        existing.primary = w;
                    }
                    existing.windows.push(entry);
                    continue;
                }
            }
            grouped.push(GroupedApp { primary: w, windows: vec![entry] });
        }

        let active_pinned: Vec<&PinnedApp> = self
            .base_pinned
            .iter()
            .filter(|p| {
                let k = if !p.target_exe.is_empty() {
                    p.target_exe.to_lowercase()
                } else {
                    strip_zw(&p.name).to_lowercase()
                };
                !self.pins.removed.iter().any(|r| r == &k)
            })
            .collect();

        let mut used_group = vec![false; grouped.len()];
        let mut new_slots = Vec::with_capacity(grouped.len() + active_pinned.len());
        for p in active_pinned {
            let clean_pname = strip_zw(&p.name).to_lowercase();
            let match_idx = grouped.iter().enumerate().position(|(i, g)| {
                if used_group[i] { return false; }
                if !p.target_exe.is_empty() && !g.primary.exe_name.is_empty() && p.target_exe == g.primary.exe_name {
                    return true;
                }
                strip_zw(&g.primary.title).to_lowercase().contains(&clean_pname)
            });
            if let Some(gi) = match_idx {
                used_group[gi] = true;
                let g = &grouped[gi];
                let w = &g.primary;
                new_slots.push(SlotKind::Running {
                    hwnd: w.hwnd,
                    title: w.title.clone(),
                    exe_name: w.exe_name.clone(),
                    is_active: w.is_active,
                    is_pinned: true,
                    icon_w: if p.icon_rgba.is_some() { p.icon_w } else { w.icon_w },
                    icon_h: if p.icon_rgba.is_some() { p.icon_h } else { w.icon_h },
                    icon_rgba: p.icon_rgba.clone().or_else(|| w.icon_rgba.clone()),
                    windows: g.windows.clone(),
                });
            } else {
                new_slots.push(SlotKind::Pinned {
                    name: p.name.clone(),
                    path: p.path.clone(),
                    target_exe: p.target_exe.clone(),
                    icon_w: p.icon_w,
                    icon_h: p.icon_h,
                    icon_rgba: p.icon_rgba.clone(),
                });
            }
        }
        for (i, g) in grouped.into_iter().enumerate() {
            if !used_group[i] {
                let w = g.primary;
                let k = if !w.exe_name.is_empty() {
                    w.exe_name.to_lowercase()
                } else {
                    strip_zw(&w.title).to_lowercase()
                };
                let is_pinned = self.pins.added.iter().any(|a| a == &k);
                new_slots.push(SlotKind::Running {
                    hwnd: w.hwnd,
                    title: w.title,
                    exe_name: w.exe_name,
                    is_active: w.is_active,
                    is_pinned,
                    icon_w: w.icon_w,
                    icon_h: w.icon_h,
                    icon_rgba: w.icon_rgba,
                    windows: g.windows,
                });
            }
        }

        let old_keys: Vec<isize> = self.slots.iter().map(|s| s.key()).collect();
        let mut new_scales = Vec::with_capacity(new_slots.len());
        for slot in &new_slots {
            let k = slot.key();
            if let Some(old_idx) = old_keys.iter().position(|&ok| ok == k) {
                if let Some(sp) = self.scales.get(old_idx) {
                    new_scales.push(*sp);
                    continue;
                }
            }
            new_scales.push(Spring::snappy(1.0));
        }

        self.slots = new_slots;
        self.scales = new_scales;
    }

    fn layout_and_render_all(&mut self) {
        let s = self.dpi_scale;
        let (sw, sh) = primary_screen_size();
        let gap = (8.0 * s).round() as i32;
        let h = self.island_h as i32;

        let metric_w = (72.0 * s).round() as i32;
        let temp_w = (88.0 * s).round() as i32;
        let pill_w = (192.0 * s).round() as i32;
        let show_bat = self.battery.present && self.cfg.show_battery;
        let status_w = ((if show_bat { 212.0 } else { 184.0 }) * s).round() as i32;

        let mut fixed = status_w;
        let mut visible_count = 2usize; // apps + status
        if self.cfg.show_cpu { fixed += metric_w; visible_count += 1; }
        if self.cfg.show_ram { fixed += metric_w; visible_count += 1; }
        if self.cfg.show_gpu { fixed += metric_w; visible_count += 1; }
        if self.cfg.show_disk { fixed += metric_w; visible_count += 1; }
        if self.cfg.show_temp { fixed += temp_w; visible_count += 1; }
        if self.cfg.show_pill { fixed += pill_w; visible_count += 1; }
        fixed += gap * visible_count.saturating_sub(1) as i32;

        let max_apps_w = (sw - fixed - (24.0 * s).round() as i32).max(140) as f32;
        let apps_w = self.renderer.desired_apps_width(self.slots.len(), self.island_h as f32, s, max_apps_w) as i32;

        let total_w = fixed + apps_w;
        let x0 = (sw - total_w) / 2;
        let y = if self.cfg.edge.eq_ignore_ascii_case("top") {
            (10.0 * s).round() as i32
        } else if self.try_mode {
            sh - h - (60.0 * s).round() as i32
        } else {
            sh - h - (4.0 * s).round() as i32
        };

        self.bar_x = x0;
        self.bar_y = y;
        self.bar_total_w = total_w;

        if !self.try_mode && !self.cfg.auto_hide && !self.cfg.edge.eq_ignore_ascii_case("top") {
            let reserve_px = (sh - y) + (4.0 * s).round() as i32;
            if reserve_px != self.last_reserved_bottom {
                self.last_reserved_bottom = reserve_px;
                set_work_area_bottom(reserve_px);
            }
        }

        let mut x = x0;
        let bar_hidden = self.bar_hidden;
        let mut place_optional = |win: &mut GlassWindow, slot: &mut Option<Pixmap>, enabled: bool, w: i32| {
            if enabled {
                win.set_pos(x, y, w, h);
                x += w + gap;
                if !bar_hidden {
                    win.show();
                    win.bring_to_topmost();
                }
            } else {
                win.hide();
                win.release_buffer();
                *slot = None;
            }
        };
        place_optional(&mut self.cpu_win, &mut self.island_pixmaps[0], self.cfg.show_cpu, metric_w);
        place_optional(&mut self.ram_win, &mut self.island_pixmaps[1], self.cfg.show_ram, metric_w);
        place_optional(&mut self.gpu_win, &mut self.island_pixmaps[2], self.cfg.show_gpu, metric_w);
        place_optional(&mut self.disk_win, &mut self.island_pixmaps[3], self.cfg.show_disk, metric_w);
        place_optional(&mut self.temp_win, &mut self.island_pixmaps[4], self.cfg.show_temp, temp_w);
        place_optional(&mut self.pill_win, &mut self.island_pixmaps[5], self.cfg.show_pill, pill_w);

        self.apps_win.set_pos(x, y, apps_w, h); x += apps_w + gap;
        self.status_win.set_pos(x, y, status_w, h);

        self.render_all_islands();
    }

    fn ensure_island_pixmap(slot: &mut Option<Pixmap>, w: u32, h: u32) -> Option<&mut Pixmap> {
        let needs = slot.as_ref().map(|p| p.width() != w || p.height() != h).unwrap_or(true);
        if needs {
            *slot = Pixmap::new(w, h);
        }
        slot.as_mut()
    }

    fn render_all_islands(&mut self) {
        let dark = self.cfg.is_dark();
        let op = self.cfg.glass_opacity;
        let s = self.dpi_scale;
        let hot = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff);

        let metrics_cfg = [
            (0usize, InspectorKind::Cpu, "CPU", format!("{}%", self.metrics.cpu_pct), self.metrics.cpu_pct as f32 / 100.0, if self.metrics.cpu_pct >= 80 { hot } else { Color::from_rgba8(0x8f, 0x8d, 0xf7, 0xff) }),
            (1usize, InspectorKind::Ram, "RAM", format!("{}%", self.metrics.ram_pct), self.metrics.ram_pct as f32 / 100.0, if self.metrics.ram_pct >= 85 { hot } else { Color::from_rgba8(0x5f, 0xd4, 0xff, 0xff) }),
            (2usize, InspectorKind::Gpu, "GPU", format!("{}%", self.metrics.gpu_pct), self.metrics.gpu_pct as f32 / 100.0, if self.metrics.gpu_pct >= 80 { hot } else { Color::from_rgba8(0x6e, 0xe7, 0xb7, 0xff) }),
            (3usize, InspectorKind::Disk, "C:", format!("{}G", self.metrics.disk_free_gb), self.metrics.disk_used_pct as f32 / 100.0, if self.metrics.disk_used_pct >= 90 { hot } else { Color::from_rgba8(0xb8, 0xb3, 0xff, 0xff) }),
        ];

        for (idx, kind, lbl, val, frac, acc) in metrics_cfg {
            if !self.island_enabled(idx) {
                continue;
            }
            let win = match idx {
                0 => &mut self.cpu_win,
                1 => &mut self.ram_win,
                2 => &mut self.gpu_win,
                _ => &mut self.disk_win,
            };
            let hov = self.hovered_island == Some(kind) || self.hovered_island_idx == Some(idx);
            let lift = self.island_lift[idx].pos;
            if let Some(pm) = Self::ensure_island_pixmap(&mut self.island_pixmaps[idx], win.width(), win.height()) {
                self.renderer.draw_metric_surface(pm, lbl, &val, frac, acc, hov, lift, dark, op, s);
                win.update_rgba(pm.data(), pm.width(), pm.height());
            }
        }

        // Live passive hardware Thermal island (ACPI CPU/System + NVMe SSD — zero dGPU wakeup!)
        if self.cfg.show_temp {
            let temp_hov = self.hovered_island == Some(InspectorKind::Thermal) || self.hovered_island_idx == Some(4);
            let temp_lift = self.island_lift[4].pos;
            let top_temp = self.thermal.cpu_c;
            let top_lbl = match top_temp {
                Some(c) => format!("CPU {:.0}°", c),
                None => "CPU --".to_string(),
            };
            let (bot_lbl, bot_temp) = if let Some(sc) = self.thermal.ssd_c {
                (format!("SSD {}°", sc), Some(sc as f32))
            } else {
                ("SSD --".to_string(), None)
            };
            let peak_c = top_temp
                .unwrap_or(0.0)
                .max(self.thermal.ssd_c.unwrap_or(0) as f32);
            let peak_frac = ((peak_c - 30.0) / 60.0).clamp(0.06, 1.0);
            if let Some(pm) = Self::ensure_island_pixmap(&mut self.island_pixmaps[4], self.temp_win.width(), self.temp_win.height()) {
                self.renderer.draw_temp_surface(pm, &top_lbl, &bot_lbl, top_temp, bot_temp, peak_frac, temp_hov, temp_lift, dark, op, s);
                self.temp_win.update_rgba(pm.data(), pm.width(), pm.height());
            }
        }

        self.render_pill_island();
        self.render_apps_island();
        self.render_status_island();
        if self.inspector_win.is_visible() {
            self.render_inspector();
        }
        if self.calendar_win.is_visible() {
            self.render_calendar();
        }
    }

    fn render_pill_island(&mut self) {
        if !self.cfg.show_pill {
            return;
        }
        let dark = self.cfg.is_dark();
        let hov = self.hovered == Some(BarAction::CenterPill)
            || self.hovered_island_idx == Some(5)
            || self.home_win.is_visible();
        let lift = self.island_lift[5].pos;
        if let Some(pm) = Self::ensure_island_pixmap(&mut self.island_pixmaps[5], self.pill_win.width(), self.pill_win.height()) {
            self.renderer.draw_pill_surface(pm, &self.active_title, self.cfg.vfx_enabled, hov, lift, dark, self.cfg.glass_opacity, self.dpi_scale);
            self.pill_win.update_rgba(pm.data(), pm.width(), pm.height());
        }
    }

    fn render_apps_island(&mut self) {
        let dark = self.cfg.is_dark();
        let hov_island = self.hovered_island_idx == Some(6);
        if let Some(pm) = Self::ensure_island_pixmap(&mut self.island_pixmaps[6], self.apps_win.width(), self.apps_win.height()) {
            let items: Vec<BarItem<'_>> = self.slots.iter().enumerate().map(|(i, sl)| {
                let (iw, ih, ib) = sl.icon();
                BarItem {
                    title: sl.title(),
                    is_active: sl.is_active(),
                    is_running: sl.is_running(),
                    is_hovered: self.hovered == Some(BarAction::App(i)),
                    scale: self.scales.get(i).map(|sp| sp.pos).unwrap_or(1.0),
                    icon_w: iw,
                    icon_h: ih,
                    icon_rgba: ib,
                    window_count: sl.window_count(),
                }
            }).collect();
            self.apps_targets = self.renderer.draw_apps_surface(
                pm,
                &items,
                self.hovered == Some(BarAction::StartButton),
                hov_island,
                dark,
                self.cfg.glass_opacity,
                self.dpi_scale,
            );
            self.apps_win.update_rgba(pm.data(), pm.width(), pm.height());
        }
    }

    fn render_status_island(&mut self) {
        let dark = self.cfg.is_dark();
        let hov_island = self.hovered_island_idx == Some(7) || self.calendar_win.is_visible() || self.tray_win.is_visible();
        let hov_cal = self.hovered == Some(BarAction::Calendar);
        let hov_overflow = self.hovered == Some(BarAction::TrayOverflow);
        let overflow_open = self.tray_win.is_visible();
        let hov_tray = self.hovered == Some(BarAction::QuickTray);
        let lift = self.island_lift[7].pos;
        if let Some(pm) = Self::ensure_island_pixmap(&mut self.island_pixmaps[7], self.status_win.width(), self.status_win.height()) {
            self.status_targets = self.renderer.draw_status_surface(
                pm,
                &self.clock,
                &self.date_str,
                self.wifi_on,
                self.wifi_signal,
                self.bt_on,
                self.bt_connected,
                self.battery.present && self.cfg.show_battery,
                self.battery.pct,
                self.battery.charging,
                hov_island,
                hov_cal,
                hov_overflow,
                overflow_open,
                hov_tray,
                lift,
                dark,
                self.cfg.glass_opacity,
                self.dpi_scale,
            );
            self.status_win.update_rgba(pm.data(), pm.width(), pm.height());
        }
    }

    fn refresh_tray_apps(&mut self) {
        let mut visible_exes: HashSet<String> = HashSet::new();
        for slot in &self.slots {
            if let SlotKind::Running { exe_name, .. } = slot {
                if !exe_name.is_empty() {
                    visible_exes.insert(exe_name.to_lowercase());
                }
            }
        }
        self.tray_apps = enumerate_background_apps(&visible_exes);
        let max_scroll = self.tray_apps.len().saturating_sub(5);
        if self.tray_scroll > max_scroll {
            self.tray_scroll = max_scroll;
        }
    }

    fn toggle_tray_popup(&mut self) {
        if self.tray_win.is_visible() {
            self.close_tray_popup();
        } else {
            self.close_all_popups();
            self.refresh_tray_apps();
            self.tray_hovered = None;
            self.tray_scroll = 0;
            let (sw, _) = primary_screen_size();
            let st_right = self.status_win.x() + self.status_win.width() as i32;
            let tx = (st_right - self.tray_w as i32).clamp(12, (sw - self.tray_w as i32 - 12).max(12));
            let ty = (self.bar_y - self.tray_h as i32 - (12.0 * self.dpi_scale).round() as i32).max(16);
            self.tray_win.set_pos(tx, ty, self.tray_w as i32, self.tray_h as i32);
            self.render_tray_popup();
            self.tray_win.show();
            self.tray_win.bring_to_topmost();
            self.render_status_island();
            if self.fx.is_active() { self.vfx_win.bring_to_topmost(); }
        }
    }

    fn close_tray_popup(&mut self) {
        if !self.tray_win.is_visible() && self.tray_pixmap.is_none() {
            return;
        }
        self.tray_win.hide();
        self.tray_win.release_buffer();
        self.tray_pixmap = None;
        self.tray_hovered = None;
        self.tray_apps.clear();
        self.render_status_island();
    }

    fn render_tray_popup(&mut self) {
        let needs_new = self
            .tray_pixmap
            .as_ref()
            .map(|p| p.width() != self.tray_w || p.height() != self.tray_h)
            .unwrap_or(true);
        if needs_new {
            self.tray_pixmap = Pixmap::new(self.tray_w, self.tray_h);
        }
        let Some(pixmap) = self.tray_pixmap.as_mut() else { return; };
        let views: Vec<TrayAppView<'_>> = self
            .tray_apps
            .iter()
            .map(|a| TrayAppView {
                name: &a.name,
                proc_count: a.pids.len(),
                icon_w: a.icon_w,
                icon_h: a.icon_h,
                icon_rgba: a.icon_rgba.as_deref(),
            })
            .collect();
        self.tray_targets = self.renderer.draw_tray_popup(
            pixmap,
            &views,
            self.tray_scroll,
            self.cfg.is_dark(),
            self.cfg.glass_opacity,
            self.dpi_scale,
            self.tray_hovered,
        );
        self.tray_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn render_vfx(&mut self) {
        if !self.cfg.vfx_enabled || !self.fx.is_active() {
            self.vfx_win.hide();
            self.vfx_win.release_buffer();
            self.vfx_pixmap = None;
            return;
        }
        let (pad_x, pad_top, pad_bottom) = self.vfx_pad();
        let ow = self.bar_total_w + pad_x * 2;
        let oh = self.island_h as i32 + pad_top + pad_bottom;
        let ox = self.bar_x - pad_x;
        let oy = self.bar_y - pad_top;
        self.vfx_win.set_pos(ox, oy, ow, oh);

        let needs_new = self.vfx_pixmap.as_ref().map(|p| p.width() != ow as u32 || p.height() != oh as u32).unwrap_or(true);
        if needs_new {
            self.vfx_pixmap = Pixmap::new(ow as u32, oh as u32);
        }
        if let Some(pixmap) = self.vfx_pixmap.as_mut() {
            pixmap.fill(Color::TRANSPARENT);
            self.fx.draw(pixmap);
            self.vfx_win.present_rgba(pixmap.data(), pixmap.width(), pixmap.height());
            self.vfx_win.show();
            self.vfx_win.bring_to_topmost();
        }
    }

    fn toggle_start_menu(&mut self) {
        if self.start_win.is_visible() {
            self.close_start_menu();
        } else {
            self.close_all_popups();
            if self.start_apps.is_empty() {
                self.start_apps = scan_start_menu_apps();
            }
            self.start_query.clear();
            self.start_hovered = None;
            self.start_view = StartView::Apps;
            self.start_power_confirm = None;
            self.start_update_pending = has_pending_windows_update();
            self.update_start_filter();
            let (sw, _) = primary_screen_size();
            let sx = (sw - self.start_w as i32) / 2;
            let sy = (self.bar_y - self.start_h as i32 - (12.0 * self.dpi_scale).round() as i32).max(16);
            self.start_win.set_pos(sx, sy, self.start_w as i32, self.start_h as i32);
            self.render_start_menu();
            self.start_win.show_and_focus();
            set_start_menu_open(Some(self.start_win.hwnd()));
            if self.fx.is_active() { self.vfx_win.bring_to_topmost(); }
        }
    }

    fn close_start_menu(&mut self) {
        set_start_menu_open(None);
        self.start_win.hide();
        self.start_win.release_buffer();
        self.start_pixmap = None;
        self.start_hovered = None;
        self.start_view = StartView::Apps;
        self.start_power_confirm = None;
        self.start_icons.clear();
    }

    fn refresh_notifications(&mut self) {
        self.notifications = read_windows_notifications(50)
            .into_iter()
            .filter(|n| !self.notif_dismissed.contains(&n.id))
            .collect();
        let max_scroll = self.notifications.len().saturating_sub(4);
        if self.notif_scroll > max_scroll {
            self.notif_scroll = max_scroll;
        }
    }

    fn toggle_home_panel(&mut self) {
        if self.home_win.is_visible() {
            self.close_home_panel();
        } else {
            self.close_all_popups();
            self.home_view = HomeView::Main;
            self.poll_clipboard();
            if self.home_tab == HomeTab::Clipboard {
                self.media_clips = scan_recent_media_clips(3);
            } else {
                self.refresh_notifications();
            }
            self.refresh_quick_settings_state();
            self.home_hovered = None;
            let (sw, _) = primary_screen_size();
            let hx = if self.cfg.show_pill {
                let pill_cx = self.pill_win.x() + self.pill_win.width() as i32 / 2;
                (pill_cx - self.home_w as i32 / 2).clamp(12, (sw - self.home_w as i32 - 12).max(12))
            } else {
                let st_right = self.status_win.x() + self.status_win.width() as i32;
                (st_right - self.home_w as i32).clamp(12, (sw - self.home_w as i32 - 12).max(12))
            };
            let hy = (self.bar_y - self.home_h as i32 - (12.0 * self.dpi_scale).round() as i32).max(16);
            self.home_win.set_pos(hx, hy, self.home_w as i32, self.home_h as i32);
            self.render_home_panel();
            self.home_win.show();
            self.home_win.bring_to_topmost();
            self.render_pill_island();
            if self.fx.is_active() { self.vfx_win.bring_to_topmost(); }
        }
    }

    fn close_home_panel(&mut self) {
        if self.active_slider.take().is_some() {
            release_mouse();
        }
        self.slider_knob_scale = Spring::snappy(1.0);
        self.slider_glow = Spring::snappy(0.0);
        self.home_hover_anim = Spring::snappy(0.0);
        self.home_fx.clear();
        self.wifi_scan_at = None;
        self.wifi_scan_pass = 0;
        self.home_win.hide();
        self.home_win.release_buffer();
        self.home_pixmap = None;
        self.home_hovered = None;
        self.home_view = HomeView::Main;
        self.media_clips.clear();
        self.pending_drag = None;
        self.clip_feedback = None;
        self.render_pill_island();
    }

    fn render_home_panel(&mut self) {
        let needs_new = self.home_pixmap.as_ref().map(|p| p.width() != self.home_w || p.height() != self.home_h).unwrap_or(true);
        if needs_new {
            self.home_pixmap = Pixmap::new(self.home_w, self.home_h);
        }
        let vis = self.bar_visibility();
        let Some(pixmap) = self.home_pixmap.as_mut() else { return; };
        let notif_views: Vec<NotificationView<'_>> = self
            .notifications
            .iter()
            .map(|n| NotificationView {
                app_name: &n.app_name,
                title: &n.title,
                body: &n.body,
                time_label: &n.time_label,
            })
            .collect();
        let clip_refs: Vec<&str> = self.clips.iter().map(|s| s.as_str()).collect();
        let media_views: Vec<MediaClipView<'_>> = self
            .media_clips
            .iter()
            .map(|m| MediaClipView {
                name: &m.name,
                is_video: m.is_video,
                thumb_w: m.thumb_w,
                thumb_h: m.thumb_h,
                thumb_rgba: m.thumb_rgba.as_deref(),
            })
            .collect();
        let fb = self.clip_feedback.as_ref().and_then(|(msg, t)| {
            if t.elapsed().as_secs() < 3 { Some(msg.as_str()) } else { None }
        });
        let wifi_views: Vec<WifiRowView<'_>> = self.wifi_nets.iter().map(|n| WifiRowView { ssid: &n.ssid, signal_pct: n.signal_pct, connected: n.connected }).collect();
        let bt_views: Vec<BtRowView<'_>> = self.bt_devices.iter().map(|d| BtRowView { name: &d.name, connected: d.connected }).collect();
        self.home_targets = self.renderer.draw_home_panel(
            pixmap,
            self.home_view,
            self.home_tab,
            self.cfg.glass_opacity,
            self.cfg.vfx_enabled,
            self.wifi_on,
            self.wifi_signal,
            self.wifi_ssid.as_deref(),
            self.bt_on,
            self.bt_connected,
            self.audio_vol,
            self.audio_muted,
            self.vol_frac_smooth,
            self.slider_knob_scale.pos,
            self.slider_glow.pos,
            self.active_slider.is_some(),
            &notif_views,
            self.notif_scroll,
            &clip_refs,
            &media_views,
            fb,
            &wifi_views,
            self.wifi_scroll,
            self.wifi_scan_at.is_some(),
            &bt_views,
            vis,
            self.cfg.is_dark(),
            self.dpi_scale,
            self.home_hovered,
            self.home_hover_anim.pos,
        );
        if self.cfg.vfx_enabled && self.home_fx.is_active() {
            self.home_fx.draw(pixmap);
        }
        self.home_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn toggle_inspector(&mut self, kind: InspectorKind, anchor_x: i32, anchor_w: i32) {
        if self.inspector_win.is_visible() && self.inspector_kind == Some(kind) {
            self.close_inspector();
            return;
        }
        self.close_all_popups();
        self.inspector_kind = Some(kind);
        self.telemetry_ctrl.thermal_inspector_open.store(kind == InspectorKind::Thermal, Ordering::Relaxed);
        self.telemetry_ctrl.cpu_inspector_open.store(kind == InspectorKind::Cpu, Ordering::Relaxed);
        self.telemetry_ctrl.gpu_inspector_open.store(kind == InspectorKind::Gpu, Ordering::Relaxed);
        if kind == InspectorKind::Thermal {
            if let Ok(mut snap) = self.telemetry_shared.try_lock() {
                snap.nvml_pending = true;
            }
            self.nvml_pending = true;
        }
        self.telemetry_ctrl.wake_now.store(true, Ordering::Relaxed);
        self.inspector_w = (340.0 * self.dpi_scale).round() as u32;
        self.inspector_h = (334.0 * self.dpi_scale).round() as u32;
        let (sw, _) = primary_screen_size();
        let cx = anchor_x + anchor_w / 2;
        let ix = (cx - self.inspector_w as i32 / 2).clamp(12, (sw - self.inspector_w as i32 - 12).max(12));
        let iy = (self.bar_y - self.inspector_h as i32 - (12.0 * self.dpi_scale).round() as i32).max(16);
        self.inspector_win.set_pos(ix, iy, self.inspector_w as i32, self.inspector_h as i32);
        self.render_inspector();
        self.inspector_win.show();
        self.inspector_win.bring_to_topmost();
        if self.fx.is_active() { self.vfx_win.bring_to_topmost(); }
    }

    fn close_inspector(&mut self) {
        self.telemetry_ctrl.thermal_inspector_open.store(false, Ordering::Relaxed);
        self.telemetry_ctrl.cpu_inspector_open.store(false, Ordering::Relaxed);
        self.telemetry_ctrl.gpu_inspector_open.store(false, Ordering::Relaxed);
        self.telemetry_ctrl.bar_visible.store(!self.bar_hidden, Ordering::Relaxed);
        self.nvml_pending = false;
        self.inspector_win.hide();
        self.inspector_win.release_buffer();
        self.inspector_pixmap = None;
        self.inspector_kind = None;
    }

    fn render_inspector(&mut self) {
        let Some(kind) = self.inspector_kind else { return; };
        let needs_new = self.inspector_pixmap.as_ref().map(|p| p.width() != self.inspector_w || p.height() != self.inspector_h).unwrap_or(true);
        if needs_new {
            self.inspector_pixmap = Pixmap::new(self.inspector_w, self.inspector_h);
        }
        let Some(pixmap) = self.inspector_pixmap.as_mut() else { return; };

        let (title, subtitle, accent, owned_rows): (&str, String, Color, Vec<(String, String, f32)>) = match kind {
            InspectorKind::Cpu => (
                "CPU Consumers",
                format!("Total usage: {}%", self.metrics.cpu_pct),
                Color::from_rgba8(0x8f, 0x8d, 0xf7, 0xff),
                self.cpu_top.iter().map(|p| (p.name.clone(), p.value_label.clone(), p.frac)).collect(),
            ),
            InspectorKind::Ram => (
                "Memory Consumers",
                format!("Total usage: {}% (Private)", self.metrics.ram_pct),
                Color::from_rgba8(0x5f, 0xd4, 0xff, 0xff),
                top_ram_processes(6).into_iter().map(|p| (p.name, p.value_label, p.frac)).collect(),
            ),
            InspectorKind::Gpu => (
                "GPU 3D Consumers",
                format!("Max adapter 3D: {}%", self.metrics.gpu_pct),
                Color::from_rgba8(0x6e, 0xe7, 0xb7, 0xff),
                self.gpu_top.iter().map(|p| (p.name.clone(), p.value_label.clone(), p.frac)).collect(),
            ),
            InspectorKind::Disk => (
                "Storage Drives",
                format!("C: free {} GB ({}% used)", self.metrics.disk_free_gb, self.metrics.disk_used_pct),
                Color::from_rgba8(0xb8, 0xb3, 0xff, 0xff),
                list_drives().into_iter().map(|p| (p.name, p.value_label, p.frac)).collect(),
            ),
            InspectorKind::Thermal => {
                let peak_c = self
                    .thermal
                    .cpu_c
                    .unwrap_or(0.0)
                    .max(self.thermal.gpu_c.unwrap_or(0) as f32)
                    .max(self.thermal.ssd_c.unwrap_or(0) as f32);
                let sub = if self.thermal.gpu_name.is_empty() {
                    format!("Peak: {:.1}°C", peak_c)
                } else {
                    format!("Peak: {:.1}°C  •  {}", peak_c, self.thermal.gpu_name)
                };
                let accent = if peak_c >= 75.0 {
                    Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff)
                } else if peak_c >= 60.0 {
                    Color::from_rgba8(0xfb, 0xbf, 0x24, 0xff)
                } else {
                    Color::from_rgba8(0x7e, 0xf3, 0xc8, 0xff)
                };
                let mut rows = Vec::new();
                if let Some(cc) = self.thermal.cpu_c {
                    rows.push(("CPU / System".to_string(), format!("{:.1}°C", cc), (cc / 100.0).clamp(0.05, 1.0)));
                }
                if let Some(gc) = self.thermal.gpu_c {
                    let lbl = if self.thermal.gpu_name.is_empty() {
                        "GPU Core".to_string()
                    } else {
                        format!("GPU ({})", self.thermal.gpu_name)
                    };
                    rows.push((lbl, format!("{}°C", gc), (gc as f32 / 95.0).clamp(0.05, 1.0)));
                } else if self.nvml_pending {
                    rows.push(("GPU (NVIDIA)".to_string(), "Sampling…".to_string(), 0.15));
                }
                if let Some(pw) = self.thermal.gpu_power_w {
                    rows.push(("GPU Power".to_string(), format!("{:.1} W", pw), (pw / 60.0).clamp(0.05, 1.0)));
                }
                if let (Some(used), Some(total)) = (self.thermal.gpu_vram_used_mb, self.thermal.gpu_vram_total_mb) {
                    let val = if total >= 1024 {
                        format!("{} MB / {:.1} GB", used, total as f32 / 1024.0)
                    } else {
                        format!("{} / {} MB", used, total)
                    };
                    rows.push(("GPU VRAM".to_string(), val, (used as f32 / total.max(1) as f32).clamp(0.05, 1.0)));
                }
                if let Some(sc) = self.thermal.ssd_c {
                    let val = match self.thermal.ssd_warn_c {
                        Some(w) => format!("{}°C (warn {}°C)", sc, w),
                        None => format!("{}°C", sc),
                    };
                    let denom = self.thermal.ssd_warn_c.unwrap_or(80).max(40) as f32;
                    rows.push(("SSD (NVMe)".to_string(), val, (sc as f32 / denom).clamp(0.05, 1.0)));
                }
                ("Thermal Sensors", sub, accent, rows)
            }
        };

        let views: Vec<InspectorRow<'_>> = owned_rows.iter().map(|(n, v, f)| InspectorRow { name: n, value: v, frac: *f }).collect();
        self.renderer.draw_inspector_popup(pixmap, title, &subtitle, accent, &views, self.cfg.is_dark(), self.cfg.glass_opacity, self.dpi_scale);
        self.inspector_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn toggle_calendar(&mut self) {
        if self.calendar_win.is_visible() {
            self.close_calendar();
        } else {
            self.close_all_popups();
            let (y, m, _, _, _, _) = local_datetime();
            self.cal_year = y;
            self.cal_month = m;
            self.cal_hovered = None;
            let (sw, _) = primary_screen_size();
            let st_right = self.status_win.x() + self.status_win.width() as i32;
            let cx = (st_right - self.cal_w as i32).clamp(12, (sw - self.cal_w as i32 - 12).max(12));
            let cy = (self.bar_y - self.cal_h as i32 - (12.0 * self.dpi_scale).round() as i32).max(16);
            self.calendar_win.set_pos(cx, cy, self.cal_w as i32, self.cal_h as i32);
            self.render_calendar();
            self.calendar_win.show();
            self.calendar_win.bring_to_topmost();
            self.render_status_island();
            if self.fx.is_active() { self.vfx_win.bring_to_topmost(); }
        }
    }

    fn close_calendar(&mut self) {
        self.calendar_win.hide();
        self.calendar_win.release_buffer();
        self.cal_pixmap = None;
        self.cal_hovered = None;
        self.render_status_island();
    }

    fn render_calendar(&mut self) {
        let needs_new = self.cal_pixmap.as_ref().map(|p| p.width() != self.cal_w || p.height() != self.cal_h).unwrap_or(true);
        if needs_new {
            self.cal_pixmap = Pixmap::new(self.cal_w, self.cal_h);
        }
        let Some(pixmap) = self.cal_pixmap.as_mut() else { return; };
        let (ty, tm, td, hh, mm, ss) = local_datetime();
        self.cal_targets = self.renderer.draw_calendar_popup(
            pixmap,
            self.cal_year,
            self.cal_month,
            (ty, tm, td),
            (hh, mm, ss),
            self.cfg.is_dark(),
            self.cfg.glass_opacity,
            self.dpi_scale,
            self.cal_hovered,
        );
        self.calendar_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn open_ctx_menu(&mut self, slot_idx: usize, anchor_x: i32) {
        let Some(slot) = self.slots.get(slot_idx) else { return; };
        let target = CtxTarget {
            exe_key: slot.exe_key(),
            hwnd: slot.hwnd(),
            is_pinned: slot.is_pinned(),
            is_running: slot.is_running(),
        };
        let ctx_h = if target.is_running {
            (90.0 * self.dpi_scale).round() as u32
        } else {
            (50.0 * self.dpi_scale).round() as u32
        };
        self.close_all_popups();
        self.ctx_target = Some(target);
        self.ctx_hovered = None;
        let (sw, _) = primary_screen_size();
        let cx = (anchor_x - self.ctx_w as i32 / 2).clamp(12, (sw - self.ctx_w as i32 - 12).max(12));
        let cy = (self.bar_y - ctx_h as i32 - (10.0 * self.dpi_scale).round() as i32).max(16);
        self.ctx_win.set_pos(cx, cy, self.ctx_w as i32, ctx_h as i32);
        self.render_ctx_menu();
        self.ctx_win.show();
        self.ctx_win.bring_to_topmost();
    }

    fn close_ctx_menu(&mut self) {
        self.ctx_win.hide();
        self.ctx_win.release_buffer();
        self.ctx_pixmap = None;
        self.ctx_target = None;
        self.ctx_hovered = None;
    }

    fn render_ctx_menu(&mut self) {
        let Some(ct) = self.ctx_target.as_ref() else { return; };
        let w = self.ctx_win.width();
        let h = self.ctx_win.height();
        let needs_new = self.ctx_pixmap.as_ref().map(|p| p.width() != w || p.height() != h).unwrap_or(true);
        if needs_new {
            self.ctx_pixmap = Pixmap::new(w, h);
        }
        let Some(pixmap) = self.ctx_pixmap.as_mut() else { return; };
        self.ctx_targets = self.renderer.draw_context_menu(pixmap, ct.is_pinned, ct.is_running, self.cfg.is_dark(), self.cfg.glass_opacity, self.dpi_scale, self.ctx_hovered);
        self.ctx_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn update_start_filter(&mut self) {
        let q = fold_vi_ascii(&self.start_query);
        self.start_filtered = self
            .start_apps
            .iter()
            .enumerate()
            .filter(|(_, a)| q.is_empty() || fold_vi_ascii(&a.name).contains(&q))
            .take(12)
            .map(|(i, _)| i)
            .collect();
        for &idx in &self.start_filtered {
            let path = &self.start_apps[idx].path;
            if !self.start_icons.contains_key(path) {
                let ico = extract_file_icon_rgba(path);
                self.start_icons.insert(path.clone(), ico);
            }
        }
    }

    fn render_start_menu(&mut self) {
        let needs_new = self.start_pixmap.as_ref().map(|p| p.width() != self.start_w || p.height() != self.start_h).unwrap_or(true);
        if needs_new {
            self.start_pixmap = Pixmap::new(self.start_w, self.start_h);
        }
        let Some(pixmap) = self.start_pixmap.as_mut() else { return; };
        let items: Vec<StartMenuItem<'_>> = self.start_filtered.iter().map(|&idx| {
            let app = &self.start_apps[idx];
            let (iw, ih, ib) = self.start_icons.get(&app.path).map(|(w, h, b)| (*w, *h, b.as_deref())).unwrap_or((0, 0, None));
            StartMenuItem { name: &app.name, icon_w: iw, icon_h: ih, icon_rgba: ib }
        }).collect();
        self.start_targets = self.renderer.draw_start_menu(
            pixmap,
            self.start_view,
            &self.start_query,
            &items,
            self.start_update_pending,
            self.start_power_confirm,
            self.cfg.is_dark(),
            self.cfg.glass_opacity,
            self.dpi_scale,
            self.start_hovered,
        );
        self.start_win.update_rgba(pixmap.data(), pixmap.width(), pixmap.height());
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_frame = Instant::now();
            set_timer_resolution_1ms(true);
            unsafe { SetTimer(self.apps_win.hwnd(), TIMER_ANIM, 10, None); }
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_running {
            self.anim_running = false;
            unsafe { KillTimer(self.apps_win.hwnd(), TIMER_ANIM); }
            set_timer_resolution_1ms(false);
        }
    }

    fn island_kind_for_hwnd(&self, hwnd: HWND) -> Option<InspectorKind> {
        if hwnd == self.cpu_win.hwnd() { Some(InspectorKind::Cpu) }
        else if hwnd == self.ram_win.hwnd() { Some(InspectorKind::Ram) }
        else if hwnd == self.gpu_win.hwnd() { Some(InspectorKind::Gpu) }
        else if hwnd == self.disk_win.hwnd() { Some(InspectorKind::Disk) }
        else if hwnd == self.temp_win.hwnd() { Some(InspectorKind::Thermal) }
        else { None }
    }

    fn island_index_for_hwnd(&self, hwnd: HWND) -> Option<usize> {
        if hwnd == self.cpu_win.hwnd() { Some(0) }
        else if hwnd == self.ram_win.hwnd() { Some(1) }
        else if hwnd == self.gpu_win.hwnd() { Some(2) }
        else if hwnd == self.disk_win.hwnd() { Some(3) }
        else if hwnd == self.temp_win.hwnd() { Some(4) }
        else if hwnd == self.pill_win.hwnd() { Some(5) }
        else if hwnd == self.apps_win.hwnd() { Some(6) }
        else if hwnd == self.status_win.hwnd() { Some(7) }
        else { None }
    }

    fn island_center_screen(&self, idx: usize) -> (f32, f32) {
        let w = match idx {
            0 => &self.cpu_win,
            1 => &self.ram_win,
            2 => &self.gpu_win,
            3 => &self.disk_win,
            4 => &self.temp_win,
            5 => &self.pill_win,
            6 => &self.apps_win,
            _ => &self.status_win,
        };
        (w.x() as f32 + w.width() as f32 * 0.5, self.bar_y as f32 + w.height() as f32 * 0.5)
    }

    fn paint_hwnd(&self, hwnd: HWND, hdc: windows_sys::Win32::Graphics::Gdi::HDC) {
        if hwnd == self.cpu_win.hwnd() { self.cpu_win.paint(hdc); }
        else if hwnd == self.ram_win.hwnd() { self.ram_win.paint(hdc); }
        else if hwnd == self.gpu_win.hwnd() { self.gpu_win.paint(hdc); }
        else if hwnd == self.disk_win.hwnd() { self.disk_win.paint(hdc); }
        else if hwnd == self.temp_win.hwnd() { self.temp_win.paint(hdc); }
        else if hwnd == self.pill_win.hwnd() { self.pill_win.paint(hdc); }
        else if hwnd == self.apps_win.hwnd() { self.apps_win.paint(hdc); }
        else if hwnd == self.status_win.hwnd() { self.status_win.paint(hdc); }
    }

    fn on_island_mouse_move(&mut self, hwnd: HWND, lx: f32, ly: f32) {
        let new_idx = self.island_index_for_hwnd(hwnd);
        let new_island = self.island_kind_for_hwnd(hwnd);
        let mut need_rerender_all = false;

        if new_idx != self.hovered_island_idx {
            self.hovered_island_idx = new_idx;
            for (i, sp) in self.island_lift.iter_mut().enumerate() {
                sp.set_target(if new_idx == Some(i) { 1.0 } else { 0.0 });
            }
            if let Some(idx) = new_idx {
                if idx != 6 && self.cfg.vfx_enabled {
                    let (sx, sy) = self.island_center_screen(idx);
                    let (ox, oy) = self.vfx_origin_for(sx, sy);
                    self.fx.spawn_word("kachi", ox, oy - 38.0 * self.dpi_scale, 0.092 * self.dpi_scale, -5.0);
                }
            }
            self.ensure_anim_timer();
            need_rerender_all = true;
        }
        if new_island != self.hovered_island {
            self.hovered_island = new_island;
            need_rerender_all = true;
        }

        let action = if hwnd == self.pill_win.hwnd() {
            Some(BarAction::CenterPill)
        } else if hwnd == self.apps_win.hwnd() {
            self.apps_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action)
        } else if hwnd == self.status_win.hwnd() {
            self.status_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action)
        } else {
            None
        };

        if action != self.hovered {
            let prev = self.hovered;
            self.hovered = action;
            for (i, sp) in self.scales.iter_mut().enumerate() {
                sp.set_target(if action == Some(BarAction::App(i)) { 1.15 } else { 1.0 });
            }
            if let Some(BarAction::App(idx)) = action {
                if let Some(t) = self.apps_targets.iter().find(|t| t.action == BarAction::App(idx)) {
                    let (cx, cy) = t.rect.center();
                    let anchor_cx = self.apps_win.x() + cx.round() as i32;
                    if self.cfg.vfx_enabled {
                        let (ox, oy) = self.vfx_origin_for(anchor_cx as f32, self.apps_win.y() as f32 + cy);
                        self.fx.spawn_word("kachi", ox, oy - 42.0 * self.dpi_scale, 0.105 * self.dpi_scale, -6.0);
                    }
                    self.show_preview_for_slot(idx, anchor_cx);
                }
            } else if action.is_some() {
                // Only close immediately when hovering a different non-app target;
                // moving off the top of an app icon toward the preview card keeps it alive!
                self.close_preview();
            }
            if prev == Some(BarAction::CenterPill) || action == Some(BarAction::CenterPill) {
                self.render_pill_island();
            }
            if prev == Some(BarAction::Calendar)
                || action == Some(BarAction::Calendar)
                || prev == Some(BarAction::TrayOverflow)
                || action == Some(BarAction::TrayOverflow)
                || prev == Some(BarAction::QuickTray)
                || action == Some(BarAction::QuickTray)
            {
                self.render_status_island();
            }
            self.render_apps_island();
            self.ensure_anim_timer();
        }
        if need_rerender_all {
            self.render_all_islands();
        }
    }

    fn on_island_right_click(&mut self, hwnd: HWND, lx: f32, ly: f32) {
        if hwnd != self.apps_win.hwnd() {
            return;
        }
        if let Some(target) = self.apps_targets.iter().copied().find(|t| t.rect.contains(lx, ly)) {
            if let BarAction::App(idx) = target.action {
                let (cx, _) = target.rect.center();
                let ax = self.apps_win.x() + cx.round() as i32;
                self.open_ctx_menu(idx, ax);
            }
        }
    }

    fn on_island_click(&mut self, hwnd: HWND, lx: f32, ly: f32) {
        let s = self.dpi_scale;

        if let Some(kind) = self.island_kind_for_hwnd(hwnd) {
            let (ax, aw, ay, ah) = match kind {
                InspectorKind::Cpu => (self.cpu_win.x(), self.cpu_win.width() as i32, self.cpu_win.y(), self.cpu_win.height() as i32),
                InspectorKind::Ram => (self.ram_win.x(), self.ram_win.width() as i32, self.ram_win.y(), self.ram_win.height() as i32),
                InspectorKind::Gpu => (self.gpu_win.x(), self.gpu_win.width() as i32, self.gpu_win.y(), self.gpu_win.height() as i32),
                InspectorKind::Disk => (self.disk_win.x(), self.disk_win.width() as i32, self.disk_win.y(), self.disk_win.height() as i32),
                InspectorKind::Thermal => (self.temp_win.x(), self.temp_win.width() as i32, self.temp_win.y(), self.temp_win.height() as i32),
            };
            if self.cfg.vfx_enabled {
                let (ox, oy) = self.vfx_origin_for(ax as f32 + aw as f32 * 0.5, ay as f32 + ah as f32 * 0.5);
                self.fx.spawn_click_impact(ox, oy, s * 0.85, "bashi");
                self.ensure_anim_timer();
                self.render_vfx();
            }
            self.toggle_inspector(kind, ax, aw);
            return;
        }

        if hwnd == self.pill_win.hwnd() {
            if self.cfg.vfx_enabled {
                let (ox, oy) = self.vfx_origin_for(self.pill_win.x() as f32 + self.pill_win.width() as f32 * 0.5, self.pill_win.y() as f32 + self.pill_win.height() as f32 * 0.5);
                self.fx.spawn_click_impact(ox, oy, s, "gogo");
                self.ensure_anim_timer();
                self.render_vfx();
            }
            self.toggle_home_panel();
            return;
        }

        if hwnd == self.status_win.hwnd() {
            if let Some(hit) = self.status_targets.iter().copied().find(|t| t.rect.contains(lx, ly)) {
                let (cx, cy) = hit.rect.center();
                let (ox, oy) = self.vfx_origin_for(self.status_win.x() as f32 + cx, self.status_win.y() as f32 + cy);
                match hit.action {
                    BarAction::Calendar => {
                        if self.cfg.vfx_enabled {
                            self.fx.spawn_click_impact(ox, oy, s * 0.8, "kachi");
                            self.ensure_anim_timer();
                            self.render_vfx();
                        }
                        self.toggle_calendar();
                    }
                    BarAction::TrayOverflow => {
                        if self.cfg.vfx_enabled {
                            self.fx.spawn_click_impact(ox, oy, s * 0.78, "kachi");
                            self.ensure_anim_timer();
                            self.render_vfx();
                        }
                        self.toggle_tray_popup();
                    }
                    BarAction::QuickTray => {
                        if self.cfg.vfx_enabled {
                            self.fx.spawn_click_impact(ox, oy, s * 0.85, "kachi");
                            self.ensure_anim_timer();
                            self.render_vfx();
                        }
                        self.toggle_home_panel();
                    }
                    _ => {}
                }
            }
            return;
        }

        if hwnd != self.apps_win.hwnd() { return; }
        let Some(target) = self.apps_targets.iter().copied().find(|t| t.rect.contains(lx, ly)) else { return; };
        let (cx, cy) = target.rect.center();
        let (ox, oy) = self.vfx_origin_for(self.apps_win.x() as f32 + cx, self.apps_win.y() as f32 + cy);

        match target.action {
            BarAction::StartButton => {
                if self.cfg.vfx_enabled {
                    self.fx.spawn_click_impact(ox, oy, s, "bashi");
                    self.ensure_anim_timer();
                    self.render_vfx();
                }
                self.toggle_start_menu();
            }
            BarAction::App(idx) => {
                // Always close open popups AND activate/launch the app in ONE click!
                self.close_all_popups();
                if let Some(sp) = self.scales.get_mut(idx) {
                    sp.pos = 0.80;
                    sp.vel = 7.4;
                    sp.set_target(1.12);
                }
                if self.cfg.vfx_enabled {
                    self.fx.spawn_click_impact(ox, oy, s, "zubaan");
                }
                match self.slots.get(idx) {
                    Some(SlotKind::Running { hwnd: target_hwnd, windows, .. }) => {
                        let target_hwnd = if windows.len() > 1 {
                            if let Some(pos) = windows.iter().position(|w| w.is_active) {
                                windows[(pos + 1) % windows.len()].hwnd
                            } else {
                                *target_hwnd
                            }
                        } else {
                            *target_hwnd
                        };
                        if self.cfg.vfx_enabled {
                            if let Some(prev_hwnd) = self.last_active_hwnd {
                                if prev_hwnd != target_hwnd {
                                    if let Some(prev_idx) = self.slots.iter().position(|sl| matches!(sl, SlotKind::Running { hwnd: h, .. } if *h == prev_hwnd)) {
                                        if let Some(pt) = self.apps_targets.iter().find(|t| t.action == BarAction::App(prev_idx)) {
                                            let (px, py) = pt.rect.center();
                                            let (pox, poy) = self.vfx_origin_for(self.apps_win.x() as f32 + px, self.apps_win.y() as f32 + py);
                                            self.fx.spawn_shunpo(pox, poy, ox, oy, target.rect.w, target.rect.h);
                                        }
                                    }
                                }
                            }
                        }
                        self.last_active_hwnd = Some(target_hwnd);
                        activate_or_toggle(target_hwnd);
                    }
                    Some(SlotKind::Pinned { path, .. }) => {
                        let p = path.clone();
                        launch_path(&p);
                    }
                    None => {}
                }
                self.ensure_anim_timer();
                self.refresh_all();
                self.render_apps_island();
                self.render_pill_island();
                self.render_vfx();
            }
            _ => {}
        }
    }

    fn on_anim_tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.04);
        self.last_frame = now;
        let mut any_moving = false;
        let mut any_lift_moving = false;

        for sp in &mut self.scales {
            sp.step(dt);
            if !sp.settle_if_close(0.003) { any_moving = true; }
        }
        for l in &mut self.island_lift {
            l.step(dt);
            if !l.settle_if_close(0.004) {
                any_moving = true;
                any_lift_moving = true;
            }
        }
        self.bar_reveal.step(dt);
        if !self.bar_reveal.settle_if_close(0.003) {
            any_moving = true;
            self.apply_bar_reveal_pos();
        } else if any_lift_moving && !self.bar_hidden {
            self.apply_bar_reveal_pos();
        } else if self.bar_reveal.target == 0.0 && !self.bar_hidden {
            self.apply_bar_reveal_pos();
        }
        self.fx.tick(dt);
        if self.fx.is_active() { any_moving = true; }

        let mut slider_anim = false;
        self.slider_knob_scale.step(dt);
        if !self.slider_knob_scale.settle_if_close(0.004) {
            any_moving = true;
            slider_anim = true;
        }
        self.slider_glow.step(dt);
        if !self.slider_glow.settle_if_close(0.004) {
            any_moving = true;
            slider_anim = true;
        }
        let mut home_anim = slider_anim;
        self.home_hover_anim.step(dt);
        if !self.home_hover_anim.settle_if_close(0.005) {
            any_moving = true;
            home_anim = true;
        }
        self.home_fx.tick(dt);
        if self.home_fx.is_active() {
            any_moving = true;
            home_anim = true;
        }
        if home_anim && self.home_win.is_visible() {
            self.render_home_panel();
        }

        if !self.bar_hidden {
            if any_lift_moving {
                self.render_all_islands();
            } else {
                self.render_apps_island();
            }
        }
        self.render_vfx();
        if !any_moving { self.stop_anim_timer(); }
    }
}

fn strip_zw(s: &str) -> String {
    s.chars().filter(|&c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{FEFF}')).collect()
}

fn fold_vi_ascii(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'đ' => 'd',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            other => other,
        })
        .collect()
}

unsafe extern "system" fn island_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.paint_hwnd(hwnd, hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.on_island_mouse_move(hwnd, lx, ly); } } });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.on_island_click(hwnd, lx, ly); } } });
            0
        }
        WM_RBUTTONUP => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.on_island_right_click(hwnd, lx, ly); } } });
            0
        }
        WM_APP_LOCK_WORKSTATION => {
            lock_workstation();
            0
        }
        WM_APP_TOGGLE_START => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.bar_hidden || st.bar_reveal.target != 1.0 {
                            st.bar_reveal.set_target(1.0);
                            st.bar_reveal.pos = st.bar_reveal.pos.max(0.15);
                            st.apply_bar_reveal_pos();
                            st.ensure_anim_timer();
                        }
                        if st.cfg.vfx_enabled {
                            let (ox, oy) = st.vfx_origin_for(st.apps_win.x() as f32 + 24.0 * st.dpi_scale, st.bar_y as f32 + st.island_h as f32 * 0.5);
                            st.fx.spawn_click_impact(ox, oy, st.dpi_scale, "bashi");
                            st.ensure_anim_timer();
                            st.render_vfx();
                        }
                        st.toggle_start_menu();
                    }
                }
            });
            0
        }
        WM_TIMER => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if wparam == TIMER_SLOW {
                            if !st.try_mode && ensure_taskbar_hidden() {
                                if let Some(h) = st.win_hook.as_mut() {
                                    h.reinstall(st.apps_win.hwnd());
                                } else {
                                    st.win_hook = WinKeyHook::install(st.apps_win.hwnd());
                                }
                            }
                            st.radio_poll_counter = st.radio_poll_counter.wrapping_add(1);
                            if st.radio_poll_counter % 3 == 0 {
                                let (won, wsig, wssid) = wifi_status_summary();
                                st.wifi_on = won;
                                st.wifi_signal = wsig;
                                st.wifi_ssid = wssid;
                                let (bon, bconn) = bt_status_summary();
                                st.bt_on = bon;
                                st.bt_connected = bconn;
                            }
                            let prev_len = st.slots.len();
                            st.refresh_all();
                            if !st.bar_hidden {
                                if st.slots.len() != prev_len { st.layout_and_render_all(); } else { st.render_all_islands(); }
                            } else if st.calendar_win.is_visible() {
                                st.render_calendar();
                            }
                        } else if wparam == TIMER_ANIM {
                            st.on_anim_tick();
                        } else if wparam == TIMER_HOVER {
                            st.on_hover_tick();
                        }
                    }
                }
            });
            0
        }
        WM_WTSSESSION_CHANGE => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if wparam == WTS_SESSION_LOCK {
                            st.on_session_lock();
                        } else if wparam == WTS_SESSION_UNLOCK {
                            st.on_session_unlock();
                        }
                    }
                }
            });
            0
        }
        WM_POWERBROADCAST => {
            if wparam == PBT_APMRESUMEAUTOMATIC || wparam == PBT_APMRESUMESUSPEND {
                STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.on_session_unlock();
                        }
                    }
                });
            }
            1
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn start_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        0x0281 /* WM_IME_SETCONTEXT */ => 0,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.start_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) == 0 {
                STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { if st.start_win.is_visible() { st.close_start_menu(); } } } });
            } else {
                focus_hwnd(hwnd);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let act = st.start_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action);
                        if act != st.start_hovered { st.start_hovered = act; st.render_start_menu(); }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            enum Def {
                Launch(String),
                Lock,
                Sleep,
                Hibernate,
                SignOut,
                Restart(bool),
                Shutdown(bool),
                WinUpdate,
                Quit,
            }
            let def = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let Some(hit) = st.start_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action) else {
                    st.start_power_confirm = None;
                    st.start_win.show_and_focus();
                    focus_hwnd(hwnd);
                    st.render_start_menu();
                    return None;
                };
                match hit {
                    StartAction::SearchBox => {
                        st.start_win.show_and_focus();
                        focus_hwnd(hwnd);
                        st.render_start_menu();
                        None
                    }
                    StartAction::AppTile(i) => {
                        let &ai = st.start_filtered.get(i)?;
                        let p = st.start_apps[ai].path.clone();
                        st.close_start_menu();
                        Some(Def::Launch(p))
                    }
                    StartAction::Settings => { st.close_start_menu(); Some(Def::Launch("ms-settings:".to_string())) }
                    StartAction::Explorer => { st.close_start_menu(); Some(Def::Launch("explorer.exe".to_string())) }
                    StartAction::PowerMenu => {
                        st.start_view = StartView::Power;
                        st.start_power_confirm = None;
                        st.start_hovered = None;
                        st.start_update_pending = has_pending_windows_update();
                        st.render_start_menu();
                        None
                    }
                    StartAction::PowerBack => {
                        st.start_view = StartView::Apps;
                        st.start_power_confirm = None;
                        st.start_hovered = None;
                        st.render_start_menu();
                        None
                    }
                    StartAction::PowerLock => { st.close_start_menu(); Some(Def::Lock) }
                    StartAction::PowerSleep => { st.close_start_menu(); Some(Def::Sleep) }
                    StartAction::PowerHibernate => { st.close_start_menu(); Some(Def::Hibernate) }
                    StartAction::PowerWindowsUpdate => { st.close_start_menu(); Some(Def::WinUpdate) }
                    StartAction::PowerSignOut => {
                        if st.start_power_confirm == Some(StartAction::PowerSignOut) {
                            st.close_start_menu();
                            Some(Def::SignOut)
                        } else {
                            st.start_power_confirm = Some(StartAction::PowerSignOut);
                            st.render_start_menu();
                            None
                        }
                    }
                    StartAction::PowerRestart => {
                        if st.start_power_confirm == Some(StartAction::PowerRestart) {
                            let upd = st.start_update_pending;
                            st.close_start_menu();
                            Some(Def::Restart(upd))
                        } else {
                            st.start_power_confirm = Some(StartAction::PowerRestart);
                            st.render_start_menu();
                            None
                        }
                    }
                    StartAction::PowerShutdown => {
                        if st.start_power_confirm == Some(StartAction::PowerShutdown) {
                            let upd = st.start_update_pending;
                            st.close_start_menu();
                            Some(Def::Shutdown(upd))
                        } else {
                            st.start_power_confirm = Some(StartAction::PowerShutdown);
                            st.render_start_menu();
                            None
                        }
                    }
                    StartAction::QuitBar => { st.close_start_menu(); Some(Def::Quit) }
                }
            });
            match def {
                Some(Def::Launch(p)) => launch_path(&p),
                Some(Def::Lock) => lock_workstation(),
                Some(Def::Sleep) => sleep_pc(),
                Some(Def::Hibernate) => hibernate_pc(),
                Some(Def::SignOut) => sign_out_user(),
                Some(Def::Restart(true)) => update_and_restart_pc(),
                Some(Def::Restart(false)) => restart_pc(),
                Some(Def::Shutdown(true)) => update_and_shutdown_pc(),
                Some(Def::Shutdown(false)) => shutdown_pc(),
                Some(Def::WinUpdate) => open_windows_update(),
                Some(Def::Quit) => PostQuitMessage(0),
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            let p = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                match wparam {
                    VK_ESCAPE => { st.close_start_menu(); None }
                    VK_BACK => { st.start_query.pop(); st.update_start_filter(); st.render_start_menu(); None }
                    VK_RETURN => { let &ai = st.start_filtered.first()?; let p = st.start_apps[ai].path.clone(); st.close_start_menu(); Some(p) }
                    _ => None,
                }
            });
            if let Some(p) = p { launch_path(&p); }
            0
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam as u32) {
                if !ch.is_control() {
                    STATE.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.start_query.chars().count() < 32 { st.start_query.push(ch); st.update_start_filter(); st.render_start_menu(); }
                            }
                        }
                    });
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn home_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.home_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let drag_path = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                if let Some(slider) = st.active_slider {
                    if (wparam & 1) != 0 {
                        match slider {
                            ActiveSlider::Volume(rect) => {
                                let frac = ((lx - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                st.vol_frac_smooth = frac;
                                let pct = (frac * 100.0).round().clamp(0.0, 100.0) as u8;
                                if pct != st.audio_vol || (st.audio_muted && pct > 0) {
                                    set_master_volume_pct(pct);
                                    st.audio_vol = pct;
                                    st.audio_muted = pct == 0;
                                }
                                st.render_home_panel();
                            }
                            ActiveSlider::Opacity(rect) => {
                                let frac = ((lx - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                                let op = (5.0 + frac * 80.0).round().clamp(5.0, 85.0) as u8;
                                if op != st.cfg.glass_opacity {
                                    st.cfg.glass_opacity = op;
                                    st.render_all_islands();
                                    st.render_home_panel();
                                }
                            }
                        }
                        return None;
                    } else {
                        st.active_slider = None;
                        release_mouse();
                        if matches!(slider, ActiveSlider::Opacity(_)) {
                            st.cfg.save();
                        }
                        st.slider_knob_scale.vel = -2.5;
                        st.slider_knob_scale.set_target(1.0);
                        st.slider_glow.set_target(0.0);
                        st.ensure_anim_timer();
                        st.render_home_panel();
                    }
                }
                if (wparam & 1) != 0 {
                    if let Some((_, dx, dy)) = st.pending_drag.as_ref() {
                        if (lx - *dx).hypot(ly - *dy) >= 6.0 {
                            let (path, _, _) = st.pending_drag.take()?;
                            st.is_dragging = true;
                            return Some(path);
                        }
                    }
                } else {
                    st.pending_drag = None;
                }
                let act = st.home_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action);
                if act != st.home_hovered {
                    st.home_hovered = act;
                    if act.is_some() {
                        st.home_hover_anim.pos = 0.15;
                        st.home_hover_anim.vel = 3.2;
                        st.home_hover_anim.set_target(1.0);
                    } else {
                        st.home_hover_anim.set_target(0.0);
                    }
                    let over_slider = matches!(act, Some(HomeAction::SoundSlider | HomeAction::OpacitySlider));
                    let target_sc = if over_slider { 1.18 } else { 1.0 };
                    let target_gl = if over_slider { 0.40 } else { 0.0 };
                    if (st.slider_knob_scale.target - target_sc).abs() > 0.01
                        || (st.slider_glow.target - target_gl).abs() > 0.01
                    {
                        st.slider_knob_scale.set_target(target_sc);
                        st.slider_glow.set_target(target_gl);
                    }
                    st.ensure_anim_timer();
                    st.render_home_panel();
                }
                None
            });
            if let Some(path) = drag_path {
                start_file_drag(hwnd, &path);
                STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.is_dragging = false;
                        }
                    }
                });
            }
            0
        }
        WM_LBUTTONUP => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some(slider) = st.active_slider.take() {
                            release_mouse();
                            if matches!(slider, ActiveSlider::Opacity(_)) {
                                st.cfg.save();
                            }
                            st.slider_knob_scale.vel = -2.5;
                            st.slider_knob_scale.set_target(1.0);
                            st.slider_glow.set_target(0.0);
                            st.ensure_anim_timer();
                            st.render_home_panel();
                            return;
                        }
                        if let Some((path, _, _)) = st.pending_drag.take() {
                            let is_video = st
                                .media_clips
                                .iter()
                                .find(|m| m.path == path)
                                .map(|m| m.is_video)
                                .unwrap_or(false);
                            if write_clipboard_media(&path, is_video) {
                                st.clip_seq = clipboard_sequence();
                                let msg = if is_video {
                                    "Copied video! Ready to Ctrl+V"
                                } else {
                                    "Copied image! Ready to Ctrl+V"
                                };
                                st.clip_feedback = Some((msg.to_string(), Instant::now()));
                                st.render_home_panel();
                            }
                        }
                    }
                }
            });
            0
        }
        WM_CAPTURECHANGED => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some(slider) = st.active_slider.take() {
                            if matches!(slider, ActiveSlider::Opacity(_)) {
                                st.cfg.save();
                            }
                            st.slider_knob_scale.vel = -2.0;
                            st.slider_knob_scale.set_target(1.0);
                            st.slider_glow.set_target(0.0);
                            st.ensure_anim_timer();
                            if st.home_win.is_visible() {
                                st.render_home_panel();
                            }
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let uri = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let hit = st.home_targets.iter().copied().find(|t| t.rect.contains(lx, ly))?;
                if st.cfg.vfx_enabled && !matches!(hit.action, HomeAction::SoundSlider | HomeAction::OpacitySlider) {
                    let (word, scale) = match hit.action {
                        HomeAction::MediaPlayPause
                        | HomeAction::WifiToggle
                        | HomeAction::BtToggle
                        | HomeAction::VfxToggle
                        | HomeAction::Tab(_)
                        | HomeAction::ToggleItem(_)
                        | HomeAction::ToggleAutostart => ("bashi", st.dpi_scale * 0.56),
                        _ => ("kachi", st.dpi_scale * 0.42),
                    };
                    st.home_fx.spawn_click_impact(lx, ly, scale, word);
                    st.ensure_anim_timer();
                }
                match hit.action {
                    HomeAction::MediaPrev => media_prev(),
                    HomeAction::MediaPlayPause => media_play_pause(),
                    HomeAction::MediaNext => media_next(),
                    HomeAction::VolumeDown => {
                        let next = st.audio_vol.saturating_sub(5);
                        set_master_volume_pct(next);
                        st.audio_vol = next;
                        st.vol_frac_smooth = next as f32 / 100.0;
                        st.audio_muted = next == 0;
                        st.render_home_panel();
                    }
                    HomeAction::VolumeUp => {
                        let next = (st.audio_vol + 5).min(100);
                        set_master_volume_pct(next);
                        st.audio_vol = next;
                        st.vol_frac_smooth = next as f32 / 100.0;
                        st.audio_muted = false;
                        st.render_home_panel();
                    }
                    HomeAction::VolumeMute => {
                        st.audio_muted = toggle_master_mute();
                        st.render_home_panel();
                    }
                    HomeAction::SoundSlider => {
                        let frac = ((lx - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round().clamp(0.0, 100.0) as u8;
                        st.active_slider = Some(ActiveSlider::Volume(hit.rect));
                        capture_mouse(hwnd);
                        st.vol_frac_smooth = frac;
                        if pct != st.audio_vol || (st.audio_muted && pct > 0) {
                            set_master_volume_pct(pct);
                            st.audio_vol = pct;
                            st.audio_muted = pct == 0;
                        }
                        st.slider_knob_scale.set_target(1.40);
                        st.slider_glow.set_target(1.0);
                        st.ensure_anim_timer();
                        st.render_home_panel();
                    }
                    HomeAction::OpacityCycle => {
                        let cur = st.cfg.glass_opacity;
                        st.cfg.glass_opacity = if cur <= 10 {
                            20
                        } else if cur <= 30 {
                            45
                        } else if cur <= 60 {
                            75
                        } else {
                            5
                        };
                        st.cfg.save();
                        st.render_all_islands();
                        st.render_home_panel();
                    }
                    HomeAction::OpenGlass => {
                        st.home_view = HomeView::Glass;
                        st.home_hovered = None;
                        st.render_home_panel();
                    }
                    HomeAction::OpacityDown => {
                        st.cfg.glass_opacity = st.cfg.glass_opacity.saturating_sub(5).max(5);
                        st.cfg.save();
                        st.render_all_islands();
                        st.render_home_panel();
                    }
                    HomeAction::OpacityUp => {
                        st.cfg.glass_opacity = (st.cfg.glass_opacity + 5).min(85);
                        st.cfg.save();
                        st.render_all_islands();
                        st.render_home_panel();
                    }
                    HomeAction::OpacitySlider => {
                        let frac = ((lx - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
                        st.active_slider = Some(ActiveSlider::Opacity(hit.rect));
                        capture_mouse(hwnd);
                        st.cfg.glass_opacity = (5.0 + frac * 80.0).round().clamp(5.0, 85.0) as u8;
                        st.slider_knob_scale.set_target(1.36);
                        st.slider_glow.set_target(1.0);
                        st.ensure_anim_timer();
                        st.render_all_islands();
                        st.render_home_panel();
                    }
                    HomeAction::OpacityPreset(v) => {
                        st.cfg.glass_opacity = v.clamp(5, 85);
                        st.cfg.save();
                        st.render_all_islands();
                        st.render_home_panel();
                    }
                    HomeAction::WifiToggle => {
                        let next = !st.wifi_on;
                        st.wifi_on = next;
                        if !next {
                            st.wifi_signal = 0;
                            st.wifi_ssid = None;
                            st.wifi_nets.clear();
                        }
                        set_wifi_enabled(next);
                        st.radio_sync_at = Some(Instant::now());
                        st.render_home_panel();
                        st.render_status_island();
                    }
                    HomeAction::BtToggle => {
                        let next = !st.bt_on;
                        st.bt_on = next;
                        if !next {
                            st.bt_connected = false;
                            st.bt_devices.clear();
                        }
                        set_bt_enabled(next);
                        st.radio_sync_at = Some(Instant::now());
                        st.render_home_panel();
                        st.render_status_island();
                    }
                    HomeAction::VfxToggle => {
                        st.cfg.vfx_enabled = !st.cfg.vfx_enabled;
                        st.cfg.save();
                        if st.cfg.vfx_enabled {
                            let (ox, oy) = st.vfx_origin_for(st.pill_win.x() as f32 + st.pill_win.width() as f32 * 0.5, st.pill_win.y() as f32 + st.pill_win.height() as f32 * 0.5);
                            st.fx.spawn_click_impact(ox, oy, st.dpi_scale * 0.85, "kachi");
                            st.ensure_anim_timer();
                        } else {
                            st.fx.clear();
                        }
                        st.render_home_panel();
                        st.render_pill_island();
                        st.render_vfx();
                    }
                    HomeAction::OpenWifi => {
                        st.home_view = HomeView::Wifi;
                        st.home_hovered = None;
                        st.wifi_scroll = 0;
                        st.wifi_on = is_wifi_enabled();
                        if st.wifi_on {
                            trigger_wifi_scan();
                            st.wifi_nets = scan_wifi_networks();
                            st.wifi_scan_at = Some(Instant::now());
                            st.wifi_scan_pass = 0;
                        } else {
                            st.wifi_nets.clear();
                            st.wifi_scan_at = None;
                            st.wifi_scan_pass = 0;
                        }
                        st.render_home_panel();
                    }
                    HomeAction::OpenBluetooth => {
                        st.home_view = HomeView::Bluetooth;
                        st.home_hovered = None;
                        st.bt_on = is_bt_enabled();
                        st.bt_devices = if st.bt_on { scan_bluetooth_devices() } else { Vec::new() };
                        st.render_home_panel();
                    }
                    HomeAction::OpenSettings => {
                        st.home_view = HomeView::Settings;
                        st.home_hovered = None;
                        st.autostart_enabled = is_autostart_enabled();
                        st.render_home_panel();
                    }
                    HomeAction::ToggleAutostart => {
                        let next = !st.autostart_enabled;
                        if set_autostart_enabled(next) {
                            st.autostart_enabled = next;
                        } else {
                            st.autostart_enabled = is_autostart_enabled();
                        }
                        st.render_home_panel();
                    }
                    HomeAction::ToggleItem(id) => {
                        match id {
                            0 => {
                                st.cfg.show_cpu = !st.cfg.show_cpu;
                                if !st.cfg.show_cpu && st.inspector_kind == Some(InspectorKind::Cpu) {
                                    st.close_inspector();
                                }
                            }
                            1 => {
                                st.cfg.show_ram = !st.cfg.show_ram;
                                if !st.cfg.show_ram && st.inspector_kind == Some(InspectorKind::Ram) {
                                    st.close_inspector();
                                }
                            }
                            2 => {
                                st.cfg.show_gpu = !st.cfg.show_gpu;
                                if !st.cfg.show_gpu && st.inspector_kind == Some(InspectorKind::Gpu) {
                                    st.close_inspector();
                                }
                            }
                            3 => {
                                st.cfg.show_disk = !st.cfg.show_disk;
                                if !st.cfg.show_disk && st.inspector_kind == Some(InspectorKind::Disk) {
                                    st.close_inspector();
                                }
                            }
                            4 => {
                                st.cfg.show_temp = !st.cfg.show_temp;
                                if !st.cfg.show_temp && st.inspector_kind == Some(InspectorKind::Thermal) {
                                    st.close_inspector();
                                }
                            }
                            5 => st.cfg.show_pill = !st.cfg.show_pill,
                            6 => st.cfg.show_battery = !st.cfg.show_battery,
                            7 => {
                                st.cfg.auto_hide = !st.cfg.auto_hide;
                                if !st.cfg.auto_hide {
                                    st.bar_reveal.set_target(1.0);
                                    st.bar_reveal.pos = 1.0;
                                    st.apply_bar_reveal_pos();
                                } else if !st.try_mode {
                                    set_work_area_bottom(0);
                                    st.last_reserved_bottom = -1;
                                }
                            }
                            _ => {}
                        }
                        st.cfg.save();
                        st.layout_and_render_all();
                        st.render_home_panel();
                    }
                    HomeAction::ResetSettings => {
                        st.cfg.show_cpu = true;
                        st.cfg.show_ram = true;
                        st.cfg.show_gpu = true;
                        st.cfg.show_disk = true;
                        st.cfg.show_temp = true;
                        st.cfg.show_pill = true;
                        st.cfg.show_battery = true;
                        st.cfg.auto_hide = true;
                        st.cfg.save();
                        if !st.try_mode {
                            set_work_area_bottom(0);
                            st.last_reserved_bottom = -1;
                        }
                        st.layout_and_render_all();
                        st.render_home_panel();
                    }
                    HomeAction::OpenDateTimeSettings => {
                        st.close_home_panel();
                        return Some("ms-settings:dateandtime");
                    }
                    HomeAction::BackToMain => {
                        st.home_view = HomeView::Main;
                        st.home_hovered = None;
                        st.wifi_scan_at = None;
                        st.wifi_scan_pass = 0;
                        st.refresh_quick_settings_state();
                        st.render_home_panel();
                    }
                    HomeAction::WifiRefresh => {
                        st.wifi_on = is_wifi_enabled();
                        if st.wifi_on {
                            trigger_wifi_scan();
                            st.wifi_nets = scan_wifi_networks();
                            st.wifi_scan_at = Some(Instant::now());
                            st.wifi_scan_pass = 0;
                        } else {
                            st.wifi_nets.clear();
                            st.wifi_scan_at = None;
                            st.wifi_scan_pass = 0;
                        }
                        let max_scroll = st.wifi_nets.len().saturating_sub(8);
                        if st.wifi_scroll > max_scroll {
                            st.wifi_scroll = max_scroll;
                        }
                        st.render_home_panel();
                    }
                    HomeAction::WifiSelect(i) => {
                        if let Some(net) = st.wifi_nets.get(i).cloned() {
                            if net.connected {
                                wifi_disconnect();
                            } else if !wifi_connect(&net.ssid) {
                                st.close_home_panel();
                                return Some("ms-settings:network-wifi");
                            }
                            st.wifi_nets = scan_wifi_networks();
                            st.render_home_panel();
                        }
                    }
                    HomeAction::BtRefresh => {
                        st.bt_on = is_bt_enabled();
                        st.bt_devices = if st.bt_on { scan_bluetooth_devices() } else { Vec::new() };
                        st.render_home_panel();
                    }
                    HomeAction::OpenBtSettings => {
                        st.close_home_panel();
                        return Some("ms-settings:bluetooth");
                    }
                    HomeAction::Tab(t) => {
                        st.home_tab = t;
                        if t == HomeTab::Clipboard {
                            st.poll_clipboard();
                            st.media_clips = scan_recent_media_clips(3);
                        } else {
                            st.media_clips.clear();
                            st.refresh_notifications();
                        }
                        st.render_home_panel();
                    }
                    HomeAction::ClipRefresh => {
                        st.poll_clipboard();
                        st.media_clips = scan_recent_media_clips(3);
                        st.clip_feedback = None;
                        st.render_home_panel();
                    }
                    HomeAction::ClipMedia(i) => {
                        if let Some(mc) = st.media_clips.get(i) {
                            st.pending_drag = Some((mc.path.clone(), lx, ly));
                        }
                    }
                    HomeAction::NotifClick(i) => {
                        if let Some(n) = st.notifications.get(i).cloned() {
                            let app_lc = n.app_name.to_lowercase();
                            let match_hwnd = st.slots.iter().find_map(|sl| {
                                let hwnd = sl.hwnd()?;
                                let k = sl.exe_key();
                                let t = sl.title().to_lowercase();
                                if k.contains(&app_lc) || t.contains(&app_lc) {
                                    Some(hwnd)
                                } else {
                                    None
                                }
                            });
                            if let Some(target_hwnd) = match_hwnd {
                                st.close_home_panel();
                                activate_or_toggle(target_hwnd);
                            } else {
                                let txt = if n.body.is_empty() {
                                    format!("{}: {}", n.app_name, n.title)
                                } else {
                                    format!("{}: {} - {}", n.app_name, n.title, n.body)
                                };
                                if write_clipboard_text(&txt) {
                                    st.clip_seq = clipboard_sequence();
                                }
                            }
                        }
                    }
                    HomeAction::NotifDismiss(i) => {
                        if i < st.notifications.len() {
                            let removed = st.notifications.remove(i);
                            st.notif_dismissed.insert(removed.id);
                            let max_scroll = st.notifications.len().saturating_sub(4);
                            if st.notif_scroll > max_scroll {
                                st.notif_scroll = max_scroll;
                            }
                            st.render_home_panel();
                        }
                    }
                    HomeAction::NotifPrevPage => {
                        st.notif_scroll = st.notif_scroll.saturating_sub(4);
                        st.render_home_panel();
                    }
                    HomeAction::NotifNextPage => {
                        let max_scroll = st.notifications.len().saturating_sub(4);
                        st.notif_scroll = (st.notif_scroll + 4).min(max_scroll);
                        st.render_home_panel();
                    }
                    HomeAction::NotifClearAll => {
                        for n in st.notifications.drain(..) {
                            st.notif_dismissed.insert(n.id);
                        }
                        st.notif_scroll = 0;
                        st.render_home_panel();
                    }
                    HomeAction::NotifRefresh => {
                        st.refresh_notifications();
                        st.render_home_panel();
                    }
                    HomeAction::ClipCopy(i) => {
                        if let Some(txt) = st.clips.get(i).cloned() {
                            if write_clipboard_text(&txt) {
                                st.clip_seq = clipboard_sequence();
                                st.clips.retain(|c| c != &txt);
                                st.clips.insert(0, txt);
                                st.render_home_panel();
                            }
                        }
                    }
                }
                None
            });
            if let Some(u) = uri {
                launch_path(u);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.home_view == HomeView::Wifi {
                            let max_scroll = st.wifi_nets.len().saturating_sub(8);
                            let prev = st.wifi_scroll;
                            if delta > 0 {
                                st.wifi_scroll = st.wifi_scroll.saturating_sub(1);
                            } else if delta < 0 {
                                st.wifi_scroll = (st.wifi_scroll + 1).min(max_scroll);
                            }
                            if st.wifi_scroll != prev {
                                st.render_home_panel();
                            }
                        } else if st.home_view == HomeView::Main && st.home_tab == HomeTab::Notifications {
                            let max_scroll = st.notifications.len().saturating_sub(4);
                            let prev = st.notif_scroll;
                            if delta > 0 {
                                st.notif_scroll = st.notif_scroll.saturating_sub(1);
                            } else if delta < 0 {
                                st.notif_scroll = (st.notif_scroll + 1).min(max_scroll);
                            }
                            if st.notif_scroll != prev {
                                st.render_home_panel();
                            }
                        }
                    }
                }
            });
            0
        }
        WM_KEYDOWN => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if wparam == VK_ESCAPE {
                            if st.home_view != HomeView::Main {
                                st.home_view = HomeView::Main;
                                st.render_home_panel();
                            } else {
                                st.close_home_panel();
                            }
                        }
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn inspector_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.inspector_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => {
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.close_inspector(); } } });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn calendar_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.calendar_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let act = st.cal_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action);
                        if act != st.cal_hovered {
                            st.cal_hovered = act;
                            st.render_calendar();
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some(hit) = st.cal_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action) {
                            match hit {
                                CalendarAction::PrevMonth => {
                                    if st.cal_month == 1 {
                                        st.cal_month = 12;
                                        st.cal_year -= 1;
                                    } else {
                                        st.cal_month -= 1;
                                    }
                                }
                                CalendarAction::NextMonth => {
                                    if st.cal_month == 12 {
                                        st.cal_month = 1;
                                        st.cal_year += 1;
                                    } else {
                                        st.cal_month += 1;
                                    }
                                }
                                CalendarAction::GoToday => {
                                    let (y, m, _, _, _, _) = local_datetime();
                                    st.cal_year = y;
                                    st.cal_month = m;
                                }
                            }
                            st.render_calendar();
                        }
                    }
                }
            });
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => {
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.close_calendar(); } } });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn ctx_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.ctx_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let act = st.ctx_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action);
                        if act != st.ctx_hovered { st.ctx_hovered = act; st.render_ctx_menu(); }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let to_close = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let hit = st.ctx_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action)?;
                let ct = st.ctx_target.take()?;
                st.close_ctx_menu();
                match hit {
                    ContextAction::TogglePin => {
                        if ct.is_pinned {
                            st.pins.added.retain(|a| a != &ct.exe_key);
                            if !st.pins.removed.contains(&ct.exe_key) {
                                st.pins.removed.push(ct.exe_key);
                            }
                        } else {
                            st.pins.removed.retain(|r| r != &ct.exe_key);
                            if !st.pins.added.contains(&ct.exe_key) {
                                st.pins.added.push(ct.exe_key);
                            }
                        }
                        st.pins.save();
                        st.refresh_all();
                        st.layout_and_render_all();
                        None
                    }
                    ContextAction::CloseWindow => ct.hwnd,
                }
            });
            if let Some(target_hwnd) = to_close {
                close_window(target_hwnd);
            }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => {
            STATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() { if let Some(st) = g.as_mut() { st.close_ctx_menu(); } } });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn preview_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| {
                if let Ok(b) = s.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        st.preview_win.paint(hdc);
                    }
                }
            });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let hov_card = st.preview_hits.iter().position(|h| h.card_rect.contains(lx, ly));
                        let hov_close = st.preview_hits.iter().position(|h| h.close_rect.contains(lx, ly));
                        if hov_card != st.preview_hovered_card || hov_close != st.preview_hovered_close {
                            st.preview_hovered_card = hov_card;
                            st.preview_hovered_close = hov_close;
                            st.render_preview_strip();
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            enum PrevAct { Activate(isize), Close(isize) }
            let act = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let hit_idx = st.preview_hits.iter().position(|h| h.card_rect.contains(lx, ly))?;
                let hit_close = st.preview_hits[hit_idx].close_rect.contains(lx, ly);
                let target_hwnd = st.preview_items.get(hit_idx)?.hwnd;
                if hit_close {
                    let mut remaining = st.preview_items.clone();
                    remaining.remove(hit_idx);
                    if remaining.is_empty() {
                        st.close_preview();
                    } else {
                        let anchor_cx = st.preview_win.x() + st.preview_w as i32 / 2;
                        st.layout_preview_items(remaining, anchor_cx);
                    }
                    Some(PrevAct::Close(target_hwnd))
                } else {
                    st.close_preview();
                    Some(PrevAct::Activate(target_hwnd))
                }
            });
            match act {
                Some(PrevAct::Activate(h)) => activate_or_toggle(h),
                Some(PrevAct::Close(h)) => close_window(h),
                None => {}
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn tray_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| { if let Ok(b) = s.try_borrow() { if let Some(st) = b.as_ref() { st.tray_win.paint(hdc); } } });
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let act = st.tray_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action);
                        if act != st.tray_hovered {
                            st.tray_hovered = act;
                            st.render_tray_popup();
                        }
                    }
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let max_scroll = st.tray_apps.len().saturating_sub(5);
                        if delta < 0 && st.tray_scroll < max_scroll {
                            st.tray_scroll += 1;
                            st.render_tray_popup();
                        } else if delta > 0 && st.tray_scroll > 0 {
                            st.tray_scroll -= 1;
                            st.render_tray_popup();
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            enum Def { Open(String), Quit(String) }
            let def = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let hit = st.tray_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action)?;
                match hit {
                    TrayAction::Refresh => {
                        st.refresh_tray_apps();
                        st.render_tray_popup();
                        None
                    }
                    TrayAction::OpenApp(idx) => {
                        let path = st.tray_apps.get(idx)?.exe_path.clone();
                        st.close_tray_popup();
                        Some(Def::Open(path))
                    }
                    TrayAction::QuitApp(idx) => {
                        let exe = st.tray_apps.get(idx)?.exe_name.clone();
                        Some(Def::Quit(exe))
                    }
                }
            });
            match def {
                Some(Def::Open(p)) => launch_path(&p),
                Some(Def::Quit(exe)) => {
                    quit_background_app(&exe);
                    STATE.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.refresh_tray_apps();
                                st.render_tray_popup();
                            }
                        }
                    });
                }
                None => {}
            }
            0
        }
        WM_RBUTTONUP => {
            let lx = (lparam & 0xFFFF) as i16 as f32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let quit_exe = STATE.with(|s| {
                let Ok(mut g) = s.try_borrow_mut() else { return None; };
                let st = g.as_mut()?;
                let hit = st.tray_targets.iter().find(|t| t.rect.contains(lx, ly)).map(|t| t.action)?;
                match hit {
                    TrayAction::OpenApp(idx) | TrayAction::QuitApp(idx) => {
                        Some(st.tray_apps.get(idx)?.exe_name.clone())
                    }
                    TrayAction::Refresh => None,
                }
            });
            if let Some(exe) = quit_exe {
                quit_background_app(&exe);
                STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.refresh_tray_apps();
                            st.render_tray_popup();
                        }
                    }
                });
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
