//! Lightweight CPU vector renderer (`tiny-skia` + `fontdue`) painting controllable Liquid Glass
//! optical specular sheen, deep rounded rims, circular quota rings, calendar UI, and crisp icons/text
//! directly over native Windows 11 live GPU blur-behind.

use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, PixmapRef, Point, RadialGradient, SpreadMode, Stroke, Transform,
};

pub struct BarItem<'a> {
    pub title: &'a str,
    pub is_active: bool,
    pub is_running: bool,
    pub is_hovered: bool,
    pub scale: f32,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<&'a [u8]>,
    pub window_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAction {
    StartButton,
    App(usize),
    CenterPill,
    Calendar,
    TrayOverflow,
    QuickTray,
}

pub struct TrayAppView<'a> {
    pub name: &'a str,
    pub proc_count: usize,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Refresh,
    OpenApp(usize),
    QuitApp(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct TrayHitTarget {
    pub action: TrayAction,
    pub rect: ItemRect,
}

#[derive(Debug, Clone, Copy)]
pub struct ItemRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl ItemRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HitTarget {
    pub action: BarAction,
    pub rect: ItemRect,
}

pub struct StartMenuItem<'a> {
    pub name: &'a str,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartView {
    Apps,
    Power,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAction {
    SearchBox,
    AppTile(usize),
    Settings,
    Explorer,
    PowerMenu,
    QuitBar,
    PowerBack,
    PowerLock,
    PowerSleep,
    PowerHibernate,
    PowerSignOut,
    PowerRestart,
    PowerShutdown,
    PowerWindowsUpdate,
}

#[derive(Debug, Clone, Copy)]
pub struct StartHitTarget {
    pub action: StartAction,
    pub rect: ItemRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeTab {
    Notifications,
    Clipboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeView {
    Main,
    Wifi,
    Bluetooth,
    Glass,
    Settings,
}

#[derive(Debug, Clone, Copy)]
pub struct BarVisibility {
    pub cpu: bool,
    pub ram: bool,
    pub gpu: bool,
    pub disk: bool,
    pub temp: bool,
    pub pill: bool,
    pub battery: bool,
    pub auto_hide: bool,
    pub start_with_windows: bool,
}

pub struct NotificationView<'a> {
    pub app_name: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub time_label: &'a str,
}

pub struct WifiRowView<'a> {
    pub ssid: &'a str,
    pub signal_pct: u8,
    pub connected: bool,
}

pub struct BtRowView<'a> {
    pub name: &'a str,
    pub connected: bool,
}

pub struct MediaClipView<'a> {
    pub name: &'a str,
    pub is_video: bool,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub thumb_rgba: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeAction {
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    VolumeDown,
    VolumeMute,
    VolumeUp,
    SoundSlider,
    OpacityCycle,
    OpenGlass,
    OpacityDown,
    OpacityUp,
    OpacitySlider,
    OpacityPreset(u8),
    WifiToggle,
    BtToggle,
    VfxToggle,
    OpenWifi,
    OpenBluetooth,
    OpenSettings,
    ToggleItem(u8),
    ToggleAutostart,
    ResetSettings,
    OpenDateTimeSettings,
    BackToMain,
    WifiRefresh,
    WifiSelect(usize),
    BtRefresh,
    OpenBtSettings,
    Tab(HomeTab),
    NotifClick(usize),
    NotifDismiss(usize),
    NotifPrevPage,
    NotifNextPage,
    NotifClearAll,
    NotifRefresh,
    ClipCopy(usize),
    ClipMedia(usize),
    ClipRefresh,
}

#[derive(Debug, Clone, Copy)]
pub struct HomeHitTarget {
    pub action: HomeAction,
    pub rect: ItemRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorKind {
    Cpu,
    Ram,
    Gpu,
    Disk,
    Thermal,
}

pub struct InspectorRow<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub frac: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextAction {
    TogglePin,
    CloseWindow,
}

#[derive(Debug, Clone, Copy)]
pub struct ContextHitTarget {
    pub action: ContextAction,
    pub rect: ItemRect,
}

pub struct PreviewCardView<'a> {
    pub title: &'a str,
    pub is_active: bool,
    pub icon_w: u32,
    pub icon_h: u32,
    pub icon_rgba: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy)]
pub struct PreviewCardHit {
    pub card_rect: ItemRect,
    pub close_rect: ItemRect,
    pub thumb_rect: ItemRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarAction {
    PrevMonth,
    NextMonth,
    GoToday,
}

#[derive(Debug, Clone, Copy)]
pub struct CalendarHitTarget {
    pub action: CalendarAction,
    pub rect: ItemRect,
}

pub struct BarRenderer {
    font: Option<fontdue::Font>,
}

impl Default for BarRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl BarRenderer {
    pub fn new() -> Self {
        Self {
            font: load_font(&[
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\arialbd.ttf",
                r"C:\Windows\Fonts\arial.ttf",
            ]),
        }
    }

    pub fn desired_apps_width(
        &self,
        app_count: usize,
        island_h: f32,
        dpi_scale: f32,
        max_apps_w: f32,
    ) -> u32 {
        let s = dpi_scale.clamp(1.0, 3.0);
        let slot = (island_h - 8.0 * s).clamp(28.0 * s, 42.0 * s);
        let slot_gap = 6.0 * s;
        let start_w = slot + 4.0 * s;
        let div_w = 14.0 * s;
        let inner = if app_count == 0 {
            slot
        } else {
            app_count as f32 * slot + (app_count.saturating_sub(1)) as f32 * slot_gap
        };
        let total = 12.0 * s * 2.0 + start_w + div_w + inner;
        total.ceil().clamp(110.0 * s, max_apps_w.max(110.0 * s)) as u32
    }

    fn pill_bounds(w: f32, h: f32, s: f32) -> (f32, f32, f32, f32) {
        let pad_x = 5.5 * s;
        let pad_top = 3.0 * s;
        let pad_bot = 9.0 * s;
        (pad_x, pad_top, (w - pad_x * 2.0).max(1.0), (h - pad_top - pad_bot).max(1.0))
    }

    fn draw_glass_sheen(
        &self,
        pixmap: &mut Pixmap,
        dark: bool,
        hovered: bool,
        glass_opacity: u8,
        corner_r: f32,
        s: f32,
    ) {
        // 3D optical frosted glass: soft ambient shadow + radial depth + thick inner bevel + rim glints.
        pixmap.fill(Color::TRANSPARENT);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let is_popup = h > 110.0 * s;
        let (pad_x, pad_top, rw, rh) = Self::pill_bounds(w, h, s);
        let r = corner_r.min(rw * 0.5).min(rh * 0.5).max(1.0);
        let pct = glass_opacity.clamp(5, 85) as f32;
        let base_alpha = if is_popup {
            ((pct / 100.0) * 155.0 + 38.0).clamp(42.0, 198.0) as u8
        } else {
            ((pct / 100.0) * 140.0 + 14.0).clamp(16.0, 178.0) as u8
        };

        // 1. Soft 8-layer ambient 3D floating drop shadow.
        let shadow_layers: [(f32, f32, u8); 8] = if hovered {
            [
                (0.2, 1.4, 0x48),
                (0.8, 2.3, 0x36),
                (1.4, 3.2, 0x28),
                (2.1, 4.2, 0x1d),
                (2.8, 5.2, 0x13),
                (3.5, 6.2, 0x0c),
                (4.2, 7.2, 0x07),
                (4.8, 8.2, 0x04),
            ]
        } else {
            [
                (0.2, 1.2, 0x3c),
                (0.8, 2.1, 0x2c),
                (1.4, 3.0, 0x20),
                (2.1, 4.0, 0x16),
                (2.8, 5.0, 0x0e),
                (3.5, 6.0, 0x09),
                (4.2, 7.0, 0x05),
                (4.8, 8.0, 0x03),
            ]
        };
        for (exp, dy, a) in shadow_layers {
            let ex = exp * s;
            let sy = (pad_top + dy * s).min(h - 1.0);
            let sw = (rw + ex * 2.0).min(w);
            let sx = ((w - sw) * 0.5).clamp(0.0, (w - sw).max(0.0));
            let sh = (rh + ex * 0.25).min(h - sy).max(1.0);
            if let Some(sp) = rounded_rect(sx, sy, sw, sh, (r + ex * 0.4).min(sh * 0.5)) {
                let mut sp_paint = Paint::default();
                sp_paint.anti_alias = true;
                sp_paint.set_color(Color::from_rgba8(0x04, 0x07, 0x12, a));
                pixmap.fill_path(&sp, &sp_paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        let Some(pill) = rounded_rect(pad_x, pad_top, rw, rh, r) else {
            return;
        };

        // 2. Optical smoked glass body fill with subtle radial depth (deeper core, lighter rim).
        let bot_alpha = (base_alpha as u16 + 10).min(198) as u8;
        if let Some(body_grad) = LinearGradient::new(
            Point::from_xy(0.0, pad_top),
            Point::from_xy(0.0, pad_top + rh),
            vec![
                GradientStop::new(
                    0.0,
                    if dark {
                        Color::from_rgba8(0x2c, 0x35, 0x48, base_alpha)
                    } else {
                        Color::from_rgba8(0xf8, 0xfb, 0xff, base_alpha)
                    },
                ),
                GradientStop::new(
                    0.55,
                    if dark {
                        Color::from_rgba8(0x1b, 0x22, 0x33, base_alpha)
                    } else {
                        Color::from_rgba8(0xec, 0xf2, 0xfb, base_alpha)
                    },
                ),
                GradientStop::new(
                    1.0,
                    if dark {
                        Color::from_rgba8(0x17, 0x1e, 0x2e, bot_alpha)
                    } else {
                        Color::from_rgba8(0xe2, 0xec, 0xf8, bot_alpha)
                    },
                ),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut base = Paint::default();
            base.anti_alias = true;
            base.shader = body_grad;
            pixmap.fill_path(&pill, &base, FillRule::Winding, Transform::identity(), None);
        }

        // 3. Soft internal radial cushion / concave glass depth.
        let center = Point::from_xy(pad_x + rw * 0.5, pad_top + rh * 0.48);
        let depth_rad = rw.max(rh) * 0.65;
        if let Some(dg) = RadialGradient::new(
            center,
            center,
            depth_rad,
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0x0a, 0x0e, 0x1a, if is_popup { 0x1e } else { 0x16 })),
                GradientStop::new(0.68, Color::from_rgba8(0x0a, 0x0e, 0x1a, 0x04)),
                GradientStop::new(1.0, Color::from_rgba8(0xd8, 0xf3, 0xff, if hovered { 0x28 } else { 0x1c })),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut dp = Paint::default();
            dp.anti_alias = true;
            dp.shader = dg;
            pixmap.fill_path(&pill, &dp, FillRule::Winding, Transform::identity(), None);
        }

        // 4. Nested 3D frosted inner glass bevel strokes (matches thick curved optical glass edge).
        let bevel_specs: [(f32, f32, u8); 3] = [
            (2.4 * s, 4.6 * s, if hovered { 0x22 } else { 0x18 }),
            (1.35 * s, 2.5 * s, if hovered { 0x38 } else { 0x2a }),
            (0.65 * s, 1.3 * s, if hovered { 0x5c } else { 0x46 }),
        ];
        for (inset, stroke_w, a) in bevel_specs {
            let iw = (rw - inset * 2.0).max(2.0);
            let ih = (rh - inset * 2.0).max(2.0);
            let ir = (r - inset).max(1.0);
            if let Some(in_path) = rounded_rect(pad_x + inset, pad_top + inset, iw, ih, ir) {
                let mut bp = Paint::default();
                bp.anti_alias = true;
                if let Some(bg) = LinearGradient::new(
                    Point::from_xy(pad_x, pad_top),
                    Point::from_xy(pad_x + rw, pad_top + rh),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, a.saturating_add(0x18))),
                        GradientStop::new(0.32, Color::from_rgba8(0xba, 0xe6, 0xfd, a / 2)),
                        GradientStop::new(0.62, Color::from_rgba8(0xc4, 0xd4, 0xe8, a / 4)),
                        GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, a.saturating_add(0x10))),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    bp.shader = bg;
                }
                let st = Stroke { width: stroke_w, ..Stroke::default() };
                pixmap.stroke_path(&in_path, &bp, &st, Transform::identity(), None);
            }
        }

        // 5. Crisp directional specular rim glints (top-left, right-edge, bottom-right bounce).
        let glints: [(f32, f32, f32, (u8, u8, u8), u8); 3] = [
            (pad_x + rw * 0.24, pad_top + 0.8 * s, (rw * 0.22).max(26.0 * s).min(90.0 * s), (0xff, 0xff, 0xff), if hovered { 0xe8 } else { 0xc8 }),
            (pad_x + rw - 0.8 * s, pad_top + rh * 0.54, (rh * 0.42).max(16.0 * s).min(64.0 * s), (0xba, 0xf3, 0xff), if hovered { 0xaa } else { 0x86 }),
            (pad_x + rw * 0.68, pad_top + rh - 0.8 * s, (rw * 0.20).max(24.0 * s).min(80.0 * s), (0xd0, 0xfa, 0xf5), if hovered { 0xb8 } else { 0x92 }),
        ];
        for (gx, gy, gr, rgb, ga) in glints {
            let pt = Point::from_xy(gx, gy);
            if let Some(gg) = RadialGradient::new(
                pt,
                pt,
                gr,
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga)),
                    GradientStop::new(0.45, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga / 4)),
                    GradientStop::new(1.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut gp = Paint::default();
                gp.anti_alias = true;
                gp.shader = gg;
                let st = Stroke { width: (if is_popup { 2.0 } else { 1.7 }) * s, ..Stroke::default() };
                pixmap.stroke_path(&pill, &gp, &st, Transform::identity(), None);
            }
        }

        // 6. Subtle iridescent sheen on hover so active/hovered islands feel alive.
        if hovered {
            let hrad = (rw * 0.54).max(rh * 0.9).max(24.0 * s);
            let hpt = Point::from_xy(pad_x + rw * 0.82, pad_top + rh * 0.16);
            if let Some(rg) = RadialGradient::new(
                hpt,
                hpt,
                hrad,
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xf9, 0xa8, 0xd4, 0x2a)),
                    GradientStop::new(0.55, Color::from_rgba8(0x7d, 0xd3, 0xfc, 0x16)),
                    GradientStop::new(1.0, Color::from_rgba8(0x7d, 0xd3, 0xfc, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut hp = Paint::default();
                hp.anti_alias = true;
                hp.shader = rg;
                pixmap.fill_path(&pill, &hp, FillRule::Winding, Transform::identity(), None);
            }
        }

        // 7. Razor-thin outer crystal hairline rim.
        let mut rp = Paint::default();
        rp.anti_alias = true;
        if let Some(rim_grad) = LinearGradient::new(
            Point::from_xy(pad_x, pad_top),
            Point::from_xy(pad_x + rw, pad_top + rh),
            if hovered {
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0xee)),
                    GradientStop::new(0.45, Color::from_rgba8(0xc0, 0x84, 0xfc, 0xdd)),
                    GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, 0xee)),
                ]
            } else {
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0xb8)),
                    GradientStop::new(0.42, Color::from_rgba8(0xd8, 0xe6, 0xf5, 0x62)),
                    GradientStop::new(0.75, Color::from_rgba8(0xb4, 0xd6, 0xdf, 0x70)),
                    GradientStop::new(1.0, Color::from_rgba8(0xd8, 0xf8, 0xf3, 0xa8)),
                ]
            },
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            rp.shader = rim_grad;
        }
        let rim = Stroke {
            width: (if hovered { 1.15 } else { 0.95 }) * s,
            ..Stroke::default()
        };
        pixmap.stroke_path(&pill, &rp, &rim, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_3d_slot_bubble(
        &self,
        pixmap: &mut Pixmap,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        intensity: f32,
        subtle_active: bool,
        dark: bool,
        s: f32,
    ) {
        if intensity <= 0.01 || w <= 2.0 || h <= 2.0 {
            return;
        }
        let t = intensity.clamp(0.0, 1.0);
        let rr = r.min(w * 0.5).min(h * 0.5).max(1.0);
        let sa = |v: u8| ((v as f32 * t).round().clamp(0.0, 255.0)) as u8;

        // 1. Tight 3D drop shadow strictly inside the parent pill.
        let shadow_layers: [(f32, f32, u8); 3] = [
            (0.15, 0.9, 0x2a),
            (0.55, 1.5, 0x1a),
            (1.0, 2.0, 0x0c),
        ];
        for (exp, dy, a) in shadow_layers {
            let ex = exp * s;
            let sx = x - ex;
            let sy = y + dy * s;
            let sw = w + ex * 2.0;
            let sh = h;
            if let Some(sp) = rounded_rect(sx, sy, sw, sh, (rr + ex * 0.4).min(sh * 0.5)) {
                let mut sp_paint = Paint::default();
                sp_paint.anti_alias = true;
                sp_paint.set_color(Color::from_rgba8(0x04, 0x07, 0x12, sa(a)));
                pixmap.fill_path(&sp, &sp_paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        let Some(bubble) = rounded_rect(x, y, w, h, rr) else {
            return;
        };

        // 2. Translucent 3D glass cushion fill.
        if let Some(bg) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            if dark {
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, sa(0x34))),
                    GradientStop::new(0.48, Color::from_rgba8(0xba, 0xe6, 0xfd, sa(0x16))),
                    GradientStop::new(1.0, Color::from_rgba8(0xc0, 0x84, 0xfc, sa(0x22))),
                ]
            } else {
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, sa(0x64))),
                    GradientStop::new(0.50, Color::from_rgba8(0xd8, 0xb4, 0xfe, sa(0x2c))),
                    GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, sa(0x32))),
                ]
            },
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.shader = bg;
            pixmap.fill_path(&bubble, &p, FillRule::Winding, Transform::identity(), None);
        }

        // 3. Iridescent top-right radial bloom (sakura-pink -> sky-cyan).
        let hrad = (w * 0.68).max(h * 0.78);
        let hpt = Point::from_xy(x + w * 0.78, y + h * 0.18);
        if let Some(rg) = RadialGradient::new(
            hpt,
            hpt,
            hrad,
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xf9, 0xa8, 0xd4, sa(0x42))),
                GradientStop::new(0.52, Color::from_rgba8(0x7d, 0xd3, 0xfc, sa(0x22))),
                GradientStop::new(1.0, Color::from_rgba8(0x7d, 0xd3, 0xfc, 0x00)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut hp = Paint::default();
            hp.anti_alias = true;
            hp.shader = rg;
            pixmap.fill_path(&bubble, &hp, FillRule::Winding, Transform::identity(), None);
        }

        // 4. Upper convex 3D glass dome highlight.
        let dome_w = (w - 2.4 * s).max(2.0);
        let dome_h = (h * 0.46).max(2.0);
        let dome_r = (rr - 1.0 * s).max(1.0).min(dome_h * 0.5).min(dome_w * 0.5);
        if let Some(dome) = rounded_rect(x + 1.2 * s, y + 1.0 * s, dome_w, dome_h, dome_r) {
            if let Some(dg) = LinearGradient::new(
                Point::from_xy(x, y + 1.0 * s),
                Point::from_xy(x, y + 1.0 * s + dome_h),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, sa(0x48))),
                    GradientStop::new(1.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.shader = dg;
                pixmap.fill_path(&dome, &dp, FillRule::Winding, Transform::identity(), None);
            }
        }

        // 5. Inner frosted bevel stroke.
        let inset = 1.0 * s;
        let iw = (w - inset * 2.0).max(2.0);
        let ih = (h - inset * 2.0).max(2.0);
        let ir = (rr - inset).max(1.0).min(iw * 0.5).min(ih * 0.5);
        if let Some(in_path) = rounded_rect(x + inset, y + inset, iw, ih, ir) {
            let mut bp = Paint::default();
            bp.anti_alias = true;
            if let Some(bg) = LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w, y + h),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, sa(0x56))),
                    GradientStop::new(0.5, Color::from_rgba8(0xba, 0xe6, 0xfd, sa(0x20))),
                    GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, sa(0x42))),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                bp.shader = bg;
            }
            let st = Stroke { width: 1.45 * s, ..Stroke::default() };
            pixmap.stroke_path(&in_path, &bp, &st, Transform::identity(), None);
        }

        // 6. Directional specular rim glints.
        let glints: [(f32, f32, f32, (u8, u8, u8), u8); 2] = [
            (x + w * 0.28, y + 0.8 * s, (w * 0.36).max(12.0 * s), (0xff, 0xff, 0xff), sa(0xe6)),
            (x + w * 0.72, y + h - 0.8 * s, (w * 0.32).max(10.0 * s), (0x99, 0xf6, 0xe4), sa(0xb4)),
        ];
        for (gx, gy, gr, rgb, ga) in glints {
            let pt = Point::from_xy(gx, gy);
            if let Some(gg) = RadialGradient::new(
                pt,
                pt,
                gr,
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga)),
                    GradientStop::new(0.45, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga / 4)),
                    GradientStop::new(1.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut gp = Paint::default();
                gp.anti_alias = true;
                gp.shader = gg;
                let st = Stroke { width: 1.45 * s, ..Stroke::default() };
                pixmap.stroke_path(&bubble, &gp, &st, Transform::identity(), None);
            }
        }

        // 7. Razor-thin iridescent outer crystal rim.
        let mut rp = Paint::default();
        rp.anti_alias = true;
        if let Some(rim_grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y + h),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, sa(if subtle_active { 0xc8 } else { 0xee }))),
                GradientStop::new(0.48, Color::from_rgba8(0xc0, 0x84, 0xfc, sa(if subtle_active { 0x92 } else { 0xd8 }))),
                GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, sa(if subtle_active { 0xaa } else { 0xee }))),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            rp.shader = rim_grad;
        }
        let rim = Stroke {
            width: (if subtle_active { 0.95 } else { 1.05 }) * s,
            ..Stroke::default()
        };
        pixmap.stroke_path(&bubble, &rp, &rim, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_3d_glass_button(
        &self,
        pixmap: &mut Pixmap,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tint: Option<Color>,
        hovered: bool,
        hover_anim: f32,
        s: f32,
    ) {
        if w <= 2.0 || h <= 2.0 {
            return;
        }
        let fx = if hovered { hover_anim.clamp(0.0, 1.25) } else { 0.0 };
        let ht = fx.min(1.0);
        let rr = r.min(w * 0.5).min(h * 0.5).max(1.0);
        let mix_u8 = |a: u8, b: u8, t: f32| -> u8 {
            ((a as f32 * (1.0 - t) + b as f32 * t).round().clamp(0.0, 255.0)) as u8
        };

        // 1. Tight 3D drop shadow underneath (stays tight to exact footprint).
        let shadow_layers: [(f32, f32, u8); 3] = [
            (0.1, 0.9, if hovered { 0x30 } else { 0x24 }),
            (0.4, 1.5, if hovered { 0x1e } else { 0x16 }),
            (0.8, 2.1, if hovered { 0x0f } else { 0x0a }),
        ];
        for (exp, dy, a) in shadow_layers {
            let ex = exp * s;
            let sx = x - ex;
            let sy = y + dy * s;
            let sw = w + ex * 2.0;
            let sh = h;
            if let Some(sp) = rounded_rect(sx, sy, sw, sh, (rr + ex * 0.35).min(sh * 0.5)) {
                let mut sp_paint = Paint::default();
                sp_paint.anti_alias = true;
                sp_paint.set_color(Color::from_rgba8(0x04, 0x07, 0x12, a));
                pixmap.fill_path(&sp, &sp_paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        let Some(pill) = rounded_rect(x, y, w, h, rr) else {
            return;
        };

        // 2. Translucent smoked-glass or jewel-tinted glass body.
        let body_stops = if let Some(c) = tint {
            let tr = (c.red() * 255.0).round().clamp(0.0, 255.0) as u8;
            let tg = (c.green() * 255.0).round().clamp(0.0, 255.0) as u8;
            let tb = (c.blue() * 255.0).round().clamp(0.0, 255.0) as u8;
            let top_a = mix_u8(0x8c, 0xb2, ht);
            let mid_a = mix_u8(0x72, 0x98, ht);
            let bot_a = mix_u8(0x84, 0xa8, ht);
            vec![
                GradientStop::new(0.0, Color::from_rgba8(mix_u8(tr, 0xff, 0.24), mix_u8(tg, 0xff, 0.24), mix_u8(tb, 0xff, 0.24), top_a)),
                GradientStop::new(0.50, Color::from_rgba8(tr, tg, tb, mid_a)),
                GradientStop::new(1.0, Color::from_rgba8(mix_u8(tr, 0x0e, 0.26), mix_u8(tg, 0x14, 0.26), mix_u8(tb, 0x24, 0.26), bot_a)),
            ]
        } else {
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, mix_u8(0x26, 0x3a, ht))),
                GradientStop::new(0.50, Color::from_rgba8(0xba, 0xe6, 0xfd, mix_u8(0x10, 0x1e, ht))),
                GradientStop::new(1.0, Color::from_rgba8(0x14, 0x1c, 0x32, mix_u8(0x24, 0x2c, ht))),
            ]
        };
        if let Some(bg) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            body_stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.shader = bg;
            pixmap.fill_path(&pill, &p, FillRule::Winding, Transform::identity(), None);
        }

        // 3. Iridescent 3D radial bloom (sakura-pink -> sky-cyan).
        let hrad = (w * 0.62).max(h * 0.90).max(16.0 * s);
        let hpt = Point::from_xy(x + w * 0.78, y + h * 0.18);
        if let Some(rg) = RadialGradient::new(
            hpt,
            hpt,
            hrad,
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xf9, 0xa8, 0xd4, mix_u8(0x16, 0x44, ht))),
                GradientStop::new(0.52, Color::from_rgba8(0x7d, 0xd3, 0xfc, mix_u8(0x0a, 0x22, ht))),
                GradientStop::new(1.0, Color::from_rgba8(0x7d, 0xd3, 0xfc, 0x00)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let mut hp = Paint::default();
            hp.anti_alias = true;
            hp.shader = rg;
            pixmap.fill_path(&pill, &hp, FillRule::Winding, Transform::identity(), None);
        }

        // 4. Upper convex 3D glass dome highlight.
        let dome_w = (w - 2.4 * s).max(2.0);
        let dome_h = (h * 0.45).max(2.0);
        let dome_r = (rr - 1.0 * s).max(1.0).min(dome_h * 0.5).min(dome_w * 0.5);
        if let Some(dome) = rounded_rect(x + 1.2 * s, y + 1.0 * s, dome_w, dome_h, dome_r) {
            if let Some(dg) = LinearGradient::new(
                Point::from_xy(x, y + 1.0 * s),
                Point::from_xy(x, y + 1.0 * s + dome_h),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, mix_u8(0x3a, 0x52, ht))),
                    GradientStop::new(1.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.shader = dg;
                pixmap.fill_path(&dome, &dp, FillRule::Winding, Transform::identity(), None);
            }
        }

        // 5. Inner frosted 3D bevel stroke.
        let inset = 1.0 * s;
        let iw = (w - inset * 2.0).max(2.0);
        let ih = (h - inset * 2.0).max(2.0);
        let ir = (rr - inset).max(1.0).min(iw * 0.5).min(ih * 0.5);
        if let Some(in_path) = rounded_rect(x + inset, y + inset, iw, ih, ir) {
            let ba = mix_u8(0x3c, 0x64, ht);
            let mut bp = Paint::default();
            bp.anti_alias = true;
            if let Some(bg) = LinearGradient::new(
                Point::from_xy(x, y),
                Point::from_xy(x + w, y + h),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, ba)),
                    GradientStop::new(0.5, Color::from_rgba8(0xba, 0xe6, 0xfd, ba / 2)),
                    GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, ba.saturating_sub(0x0c))),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                bp.shader = bg;
            }
            let st = Stroke { width: 1.35 * s, ..Stroke::default() };
            pixmap.stroke_path(&in_path, &bp, &st, Transform::identity(), None);
        }

        // 6. Directional specular rim glints.
        let glints: [(f32, f32, f32, (u8, u8, u8), u8); 2] = [
            (x + w * 0.26, y + 0.8 * s, (w * 0.30).max(14.0 * s).min(64.0 * s), (0xff, 0xff, 0xff), mix_u8(0x74, 0xec, ht)),
            (x + w * 0.74, y + h - 0.8 * s, (w * 0.26).max(12.0 * s).min(56.0 * s), (0x99, 0xf6, 0xe4), mix_u8(0x52, 0xbc, ht)),
        ];
        for (gx, gy, gr, rgb, ga) in glints {
            let pt = Point::from_xy(gx, gy);
            if let Some(gg) = RadialGradient::new(
                pt,
                pt,
                gr,
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga)),
                    GradientStop::new(0.45, Color::from_rgba8(rgb.0, rgb.1, rgb.2, ga / 4)),
                    GradientStop::new(1.0, Color::from_rgba8(rgb.0, rgb.1, rgb.2, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut gp = Paint::default();
                gp.anti_alias = true;
                gp.shader = gg;
                let st = Stroke { width: 1.4 * s, ..Stroke::default() };
                pixmap.stroke_path(&pill, &gp, &st, Transform::identity(), None);
            }
        }

        // 7. Razor-thin outer crystal hairline rim.
        let mut rp = Paint::default();
        rp.anti_alias = true;
        let rim_stops = if hovered {
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0xf2)),
                GradientStop::new(0.48, Color::from_rgba8(0xc0, 0x84, 0xfc, 0xdc)),
                GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, 0xf2)),
            ]
        } else if let Some(c) = tint {
            let tr = (c.red() * 255.0).round().clamp(0.0, 255.0) as u8;
            let tg = (c.green() * 255.0).round().clamp(0.0, 255.0) as u8;
            let tb = (c.blue() * 255.0).round().clamp(0.0, 255.0) as u8;
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x9a)),
                GradientStop::new(0.50, Color::from_rgba8(tr, tg, tb, 0x78)),
                GradientStop::new(1.0, Color::from_rgba8(0xe0, 0xf2, 0xfe, 0x86)),
            ]
        } else {
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x7a)),
                GradientStop::new(0.50, Color::from_rgba8(0xba, 0xe6, 0xfd, 0x3a)),
                GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, 0x62)),
            ]
        };
        if let Some(rim_grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y + h),
            rim_stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            rp.shader = rim_grad;
        }
        let rim = Stroke {
            width: (if hovered { 1.1 } else { 0.9 }) * s,
            ..Stroke::default()
        };
        pixmap.stroke_path(&pill, &rp, &rim, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_metric_surface(
        &self,
        pixmap: &mut Pixmap,
        label: &str,
        value: &str,
        frac: f32,
        accent: Color,
        hovered: bool,
        lift: f32,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, rw, rh) = Self::pill_bounds(w, h, s);
        self.draw_glass_sheen(pixmap, dark, hovered, glass_opacity, rh * 0.5, s);

        let pop = lift.clamp(0.0, 1.3);
        let dy = -1.4 * s * pop;
        let f_scale = 1.0 + 0.09 * pop;

        let lbl_col = if dark {
            Color::from_rgba8(0xa8, 0xc8, 0xff, 0xee)
        } else {
            Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc)
        };
        let val_col = if hovered {
            accent
        } else if dark {
            Color::from_rgba8(0xee, 0xf4, 0xff, 0xff)
        } else {
            Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff)
        };
        self.draw_text_centered(pixmap, label, 8.5 * s, px + rw * 0.5, py + rh * 0.25 + dy * 0.5, lbl_col);
        self.draw_text_centered(pixmap, value, 12.0 * s * f_scale, px + rw * 0.5, py + rh * 0.54 + dy, val_col);

        let bar_w = (rw - 24.0 * s).max(12.0);
        let bar_h = 2.8 * s;
        let bx = px + (rw - bar_w) * 0.5;
        let by = py + rh - 6.5 * s;
        if let Some(track) = rounded_rect(bx, by, bar_w, bar_h, bar_h * 0.5) {
            let mut tp = Paint::default();
            tp.anti_alias = true;
            tp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x38));
            pixmap.fill_path(&track, &tp, FillRule::Winding, Transform::identity(), None);
        }
        let fill_w = (bar_w * frac.clamp(0.05, 1.0)).max(bar_h);
        if let Some(fill) = rounded_rect(bx, by, fill_w, bar_h, bar_h * 0.5) {
            let mut fp = Paint::default();
            fp.anti_alias = true;
            fp.set_color(accent);
            pixmap.fill_path(&fill, &fp, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Compact live Network throughput island showing real `↓` download and `↑` upload speeds.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_temp_surface(
        &self,
        pixmap: &mut Pixmap,
        top_label: &str,
        bot_label: &str,
        top_temp: Option<f32>,
        bot_temp: Option<f32>,
        peak_frac: f32,
        hovered: bool,
        lift: f32,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, rw, rh) = Self::pill_bounds(w, h, s);
        self.draw_glass_sheen(pixmap, dark, hovered, glass_opacity, rh * 0.5, s);

        let pop = lift.clamp(0.0, 1.3);
        let dy = -1.2 * s * pop;
        let f_scale = 1.0 + 0.06 * pop;

        let temp_col = |t: Option<f32>, cool: Color| match t {
            Some(v) if v >= 75.0 => Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff),
            Some(v) if v >= 60.0 => Color::from_rgba8(0xfb, 0xbf, 0x24, 0xff),
            _ => cool,
        };
        let top_col = temp_col(top_temp, Color::from_rgba8(0x7e, 0xf3, 0xc8, 0xff));
        let bot_col = temp_col(bot_temp, Color::from_rgba8(0x7d, 0xd3, 0xfc, 0xff));

        self.draw_text_centered(pixmap, top_label, 10.5 * s * f_scale, px + rw * 0.5, py + rh * 0.29 + dy * 0.5, top_col);
        self.draw_text_centered(pixmap, bot_label, 10.5 * s * f_scale, px + rw * 0.5, py + rh * 0.62 + dy, bot_col);

        let bar_w = (rw - 24.0 * s).max(12.0);
        let bar_h = 2.6 * s;
        let bx = px + (rw - bar_w) * 0.5;
        let by = py + rh - 6.2 * s;
        if let Some(track) = rounded_rect(bx, by, bar_w, bar_h, bar_h * 0.5) {
            let mut tp = Paint::default();
            tp.anti_alias = true;
            tp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x30));
            pixmap.fill_path(&track, &tp, FillRule::Winding, Transform::identity(), None);
        }
        let pf = peak_frac.clamp(0.06, 1.0);
        let fill_w = (bar_w * pf).max(bar_h);
        let (c0, c1) = if pf >= 0.75 {
            (Color::from_rgba8(0xf9, 0x73, 0x16, 0xff), Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff))
        } else if pf >= 0.50 {
            (Color::from_rgba8(0xfa, 0xcc, 0x15, 0xff), Color::from_rgba8(0xf9, 0x73, 0x16, 0xff))
        } else {
            (Color::from_rgba8(0x38, 0xbd, 0xf8, 0xff), Color::from_rgba8(0x6e, 0xe7, 0xb7, 0xff))
        };
        if let Some(fill) = rounded_rect(bx, by, fill_w, bar_h, bar_h * 0.5) {
            let mut fp = Paint::default();
            fp.anti_alias = true;
            if let Some(ng) = LinearGradient::new(
                Point::from_xy(bx, by),
                Point::from_xy(bx + bar_w, by),
                vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                fp.shader = ng;
            }
            pixmap.fill_path(&fill, &fp, FillRule::Winding, Transform::identity(), None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_pill_surface(
        &self,
        pixmap: &mut Pixmap,
        active_title: &str,
        vfx_enabled: bool,
        hovered: bool,
        lift: f32,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, _rw, rh) = Self::pill_bounds(w, h, s);
        self.draw_glass_sheen(pixmap, dark, hovered, glass_opacity, rh * 0.5, s);

        let pop = lift.clamp(0.0, 1.3);
        let dy = -1.2 * s * pop;
        let f_scale = 1.0 + 0.05 * pop;

        let dot_r = 4.6 * s * (1.0 + 0.14 * pop);
        let dot_x = px + 15.0 * s;
        let dot_y = py + rh * 0.5 + dy * 0.5;
        if let Some(dot) = circle(dot_x, dot_y, dot_r) {
            let mut dp = Paint::default();
            dp.anti_alias = true;
            dp.set_color(if vfx_enabled {
                Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff)
            } else {
                Color::from_rgba8(0x8f, 0x8d, 0xf7, 0xbb)
            });
            pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
        }
        let label = if active_title.trim().is_empty() {
            "Sakuga Desktop"
        } else {
            active_title.trim()
        };
        let clipped = truncate_chars(label, 18);
        let title_col = if dark {
            Color::from_rgba8(0xee, 0xf4, 0xff, 0xff)
        } else {
            Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff)
        };
        self.draw_text_left(pixmap, &clipped, 12.0 * s * f_scale, dot_x + 11.0 * s, py + rh * 0.5 + dy, title_col);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_apps_surface(
        &self,
        pixmap: &mut Pixmap,
        items: &[BarItem<'_>],
        hovered_start: bool,
        hovered_island: bool,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) -> Vec<HitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, rw, rh) = Self::pill_bounds(w, h, s);
        self.draw_glass_sheen(pixmap, dark, hovered_island, glass_opacity, rh * 0.5, s);

        let slot = (rh - 8.0 * s).clamp(28.0 * s, 40.0 * s);
        let slot_gap = 6.0 * s;
        let mut ax = px + 10.0 * s;
        let ay = py + (rh - slot) * 0.5;
        let mut targets = Vec::with_capacity(items.len() + 1);

        let start_rect = ItemRect { x: ax, y: ay, w: slot, h: slot };
        if hovered_start {
            let pad = 1.0 * s;
            let d = (slot - pad * 2.0).max(16.0);
            self.draw_3d_slot_bubble(pixmap, ax + pad, ay + pad, d, d, d * 0.5, 1.0, false, dark, s);
        }
        let start_glyph_sz = slot * 0.44 * if hovered_start { 1.08 } else { 1.0 };
        let start_glyph_dy = if hovered_start { -0.8 * s } else { 0.0 };
        self.draw_start_glyph(pixmap, ax + slot * 0.5, ay + slot * 0.5 + start_glyph_dy, start_glyph_sz, s, dark);
        targets.push(HitTarget { action: BarAction::StartButton, rect: start_rect });
        ax += slot + 6.0 * s;

        if let Some(div) = rounded_rect(ax, py + 9.0 * s, 1.0 * s, (rh - 18.0 * s).max(8.0), 0.5) {
            let mut dp = Paint::default();
            dp.anti_alias = true;
            dp.set_color(if dark {
                Color::from_rgba8(0xff, 0xff, 0xff, 0x40)
            } else {
                Color::from_rgba8(0x1d, 0x1a, 0x4a, 0x26)
            });
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }
        ax += 8.0 * s;

        let max_ax = px + rw - 8.0 * s;
        for (i, item) in items.iter().enumerate() {
            if ax + slot > max_ax {
                break;
            }
            let rect = ItemRect { x: ax, y: ay, w: slot, h: slot };
            let (cx, cy) = rect.center();
            let sc = item.scale.clamp(0.85, 1.24);
            let hover_t = ((sc - 1.0) / 0.15).clamp(0.0, 1.0);
            let bubble_intensity = if item.is_hovered {
                (0.45 + 0.55 * hover_t).clamp(0.0, 1.0)
            } else if item.is_active {
                0.52_f32.max(hover_t * 0.85)
            } else {
                hover_t * 0.85
            };

            let safe_pad = 3.0 * s;
            let max_bh = (rh - safe_pad * 2.0).max(20.0 * s);
            let bub_h = (slot + 2.0 * s * hover_t).min(max_bh);
            let bub_w = (slot + 3.0 * s * hover_t).min(slot + slot_gap - 1.5 * s);
            let bub_x = (cx - bub_w * 0.5).clamp(px + safe_pad, px + rw - safe_pad - bub_w);
            let bub_y = (cy - bub_h * 0.5).clamp(py + safe_pad, py + rh - safe_pad - bub_h);
            let bub_r = (bub_h * 0.34).min(12.0 * s);

            if bubble_intensity > 0.02 {
                self.draw_3d_slot_bubble(
                    pixmap,
                    bub_x,
                    bub_y,
                    bub_w,
                    bub_h,
                    bub_r,
                    bubble_intensity,
                    item.is_active && !item.is_hovered,
                    dark,
                    s,
                );
            }

            let icon_sc = sc.clamp(0.88, 1.13);
            let icon_draw_size = (slot * 0.60 * icon_sc).min(bub_h - 8.0 * s).max(16.0);
            let ix = cx - icon_draw_size * 0.5;
            let iy = (bub_y + (bub_h - icon_draw_size) * 0.5 - 1.2 * s * hover_t - 0.8 * s).max(py + 4.0 * s);
            self.draw_icon_or_badge(
                pixmap,
                item.title,
                item.icon_rgba,
                item.icon_w,
                item.icon_h,
                ix,
                iy,
                icon_draw_size,
                14.0 * s * icon_sc,
                s,
            );

            let ind_cy = py + rh - 5.2 * s;
            if item.is_active {
                // Soft glowing aura behind active indicator.
                if let Some(aura) = rounded_rect(cx - 8.0 * s, ind_cy - 2.75 * s, 16.0 * s, 5.5 * s, 2.75 * s) {
                    let mut ap = Paint::default();
                    ap.anti_alias = true;
                    ap.set_color(Color::from_rgba8(0xc0, 0x84, 0xfc, 0x44));
                    pixmap.fill_path(&aura, &ap, FillRule::Winding, Transform::identity(), None);
                }
                if let Some(ind) = rounded_rect(cx - 6.0 * s, ind_cy - 1.2 * s, 12.0 * s, 2.4 * s, 1.2 * s) {
                    let mut ip = Paint::default();
                    ip.anti_alias = true;
                    if let Some(ig) = LinearGradient::new(
                        Point::from_xy(cx - 6.0 * s, ind_cy),
                        Point::from_xy(cx + 6.0 * s, ind_cy),
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(0xff, 0x6b, 0xb5, 0xff)),
                            GradientStop::new(0.5, Color::from_rgba8(0xa8, 0x55, 0xf7, 0xff)),
                            GradientStop::new(1.0, Color::from_rgba8(0x38, 0xbd, 0xf8, 0xff)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        ip.shader = ig;
                    }
                    pixmap.fill_path(&ind, &ip, FillRule::Winding, Transform::identity(), None);
                }
            } else if item.is_running {
                if item.window_count > 1 {
                    // Twin pearl dots indicate multiple grouped windows under this icon.
                    for ox in [-3.1 * s, 3.1 * s] {
                        if let Some(glow) = circle(cx + ox, ind_cy, 3.2 * s) {
                            let mut gp = Paint::default();
                            gp.anti_alias = true;
                            gp.set_color(Color::from_rgba8(0xba, 0xe6, 0xfd, 0x38));
                            pixmap.fill_path(&glow, &gp, FillRule::Winding, Transform::identity(), None);
                        }
                        if let Some(dot) = circle(cx + ox, ind_cy, 1.8 * s) {
                            let mut dp = Paint::default();
                            dp.anti_alias = true;
                            dp.set_color(Color::from_rgba8(0xdf, 0xf0, 0xff, 0xf2));
                            pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                        }
                    }
                } else {
                    // Subtle glowing crystal pearl dot for a single running window.
                    if let Some(glow) = circle(cx, ind_cy, 3.6 * s) {
                        let mut gp = Paint::default();
                        gp.anti_alias = true;
                        gp.set_color(Color::from_rgba8(0xba, 0xe6, 0xfd, 0x34));
                        pixmap.fill_path(&glow, &gp, FillRule::Winding, Transform::identity(), None);
                    }
                    if let Some(dot) = circle(cx, ind_cy, 1.9 * s) {
                        let mut dp = Paint::default();
                        dp.anti_alias = true;
                        dp.set_color(Color::from_rgba8(0xdf, 0xf0, 0xff, 0xee));
                        pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                    }
                }
            }

            targets.push(HitTarget { action: BarAction::App(i), rect });
            ax += slot + slot_gap;
        }
        targets
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_status_surface(
        &self,
        pixmap: &mut Pixmap,
        clock: &str,
        date_str: &str,
        wifi_on: bool,
        wifi_signal: u8,
        bt_on: bool,
        bt_connected: bool,
        bat_present: bool,
        bat_pct: u8,
        bat_charging: bool,
        hovered_island: bool,
        hovered_calendar: bool,
        hovered_overflow: bool,
        overflow_open: bool,
        hovered_tray: bool,
        lift: f32,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) -> Vec<HitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, rw, rh) = Self::pill_bounds(w, h, s);
        self.draw_glass_sheen(pixmap, dark, hovered_island, glass_opacity, rh * 0.5, s);

        let pop = lift.clamp(0.0, 1.3);
        let dy = -1.2 * s * pop;
        let f_scale = 1.0 + 0.06 * pop;

        let text_main = if dark {
            Color::from_rgba8(0xee, 0xf4, 0xff, 0xff)
        } else {
            Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff)
        };
        let text_dim = if dark {
            Color::from_rgba8(0xa8, 0xc8, 0xff, 0xee)
        } else {
            Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc)
        };

        let cal_rect = ItemRect {
            x: px + 6.0 * s,
            y: py + 4.0 * s,
            w: 64.0 * s,
            h: (rh - 8.0 * s).max(16.0),
        };
        if hovered_calendar {
            self.draw_3d_slot_bubble(pixmap, cal_rect.x, cal_rect.y, cal_rect.w, cal_rect.h, cal_rect.h * 0.5, 0.92, false, dark, s);
        }

        let clock_cx = cal_rect.x + cal_rect.w * 0.5;
        self.draw_text_centered(pixmap, clock, 13.0 * s * f_scale, clock_cx, py + rh * 0.34 + dy, text_main);
        self.draw_text_centered(pixmap, date_str, 9.5 * s, clock_cx, py + rh * 0.72 + dy * 0.5, text_dim);

        let div_x = cal_rect.x + cal_rect.w + 4.0 * s;
        if let Some(div) = rounded_rect(div_x, py + 10.0 * s, 1.0 * s, (rh - 20.0 * s).max(8.0), 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x38));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }

        let overflow_rect = ItemRect {
            x: div_x + 4.0 * s,
            y: py + 4.0 * s,
            w: 24.0 * s,
            h: (rh - 8.0 * s).max(16.0),
        };
        if hovered_overflow || overflow_open {
            self.draw_3d_slot_bubble(
                pixmap,
                overflow_rect.x,
                overflow_rect.y,
                overflow_rect.w,
                overflow_rect.h,
                overflow_rect.h * 0.5,
                if overflow_open { 0.96 } else { 0.88 },
                false,
                dark,
                s,
            );
        }
        {
            let ocx = overflow_rect.x + overflow_rect.w * 0.5;
            let ocy = py + rh * 0.5 + dy * 0.5;
            let cw = 4.5 * s;
            let ch = 2.8 * s;
            let mut pb = PathBuilder::new();
            if overflow_open {
                pb.move_to(ocx - cw, ocy - ch * 0.6);
                pb.line_to(ocx, ocy + ch * 0.9);
                pb.line_to(ocx + cw, ocy - ch * 0.6);
            } else {
                pb.move_to(ocx - cw, ocy + ch * 0.6);
                pb.line_to(ocx, ocy - ch * 0.9);
                pb.line_to(ocx + cw, ocy + ch * 0.6);
            }
            if let Some(chev) = pb.finish() {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(text_main);
                let cst = Stroke {
                    width: 1.55 * s,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&chev, &cp, &cst, Transform::identity(), None);
            }
        }

        let div2_x = overflow_rect.x + overflow_rect.w + 3.0 * s;
        if let Some(div2) = rounded_rect(div2_x, py + 12.0 * s, 1.0 * s, (rh - 24.0 * s).max(6.0), 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x2a));
            pixmap.fill_path(&div2, &dp, FillRule::Winding, Transform::identity(), None);
        }

        let tray_x = div2_x + 4.0 * s;
        let tray_rect = ItemRect {
            x: tray_x,
            y: py + 4.0 * s,
            w: (px + rw - tray_x - 6.0 * s).max(38.0 * s),
            h: (rh - 8.0 * s).max(16.0),
        };
        if hovered_tray {
            self.draw_3d_slot_bubble(pixmap, tray_rect.x, tray_rect.y, tray_rect.w, tray_rect.h, tray_rect.h * 0.5, 0.92, false, dark, s);
        }

        let cy = py + rh * 0.5 + dy * 0.5;
        if bat_present {
            let wifi_cx = tray_rect.x + tray_rect.w * 0.20;
            let bt_cx = tray_rect.x + tray_rect.w * 0.45;
            let bat_cx = tray_rect.x + tray_rect.w * 0.77;
            self.draw_wifi_icon(pixmap, wifi_cx, cy, 14.0 * s, wifi_on, wifi_signal, dark);
            self.draw_bt_icon(pixmap, bt_cx, cy, 13.0 * s, bt_on, bt_connected, dark);
            self.draw_battery_icon(pixmap, bat_cx, cy - 3.5 * s, 21.0 * s, 10.5 * s, bat_pct, bat_charging, dark);
            self.draw_text_centered(pixmap, &format!("{bat_pct}%"), 8.0 * s, bat_cx, cy + 7.5 * s, text_dim);
        } else {
            let wifi_cx = tray_rect.x + tray_rect.w * 0.32;
            let bt_cx = tray_rect.x + tray_rect.w * 0.72;
            self.draw_wifi_icon(pixmap, wifi_cx, cy, 15.0 * s, wifi_on, wifi_signal, dark);
            self.draw_bt_icon(pixmap, bt_cx, cy, 14.0 * s, bt_on, bt_connected, dark);
        }

        vec![
            HitTarget { action: BarAction::Calendar, rect: cal_rect },
            HitTarget { action: BarAction::TrayOverflow, rect: overflow_rect },
            HitTarget { action: BarAction::QuickTray, rect: tray_rect },
        ]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_start_menu(
        &self,
        pixmap: &mut Pixmap,
        view: StartView,
        query: &str,
        apps: &[StartMenuItem<'_>],
        update_pending: bool,
        confirm_action: Option<StartAction>,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
        hovered: Option<StartAction>,
    ) -> Vec<StartHitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 22.0 * s, s);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let text_dim = if dark { Color::from_rgba8(0xe0, 0xde, 0xff, 0xd0) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8);
        let amber = Color::from_rgba8(0xf5, 0x9e, 0x0b, 0xe8);

        if view == StartView::Power {
            let mut targets = Vec::with_capacity(8);
            let pad = 22.0 * s;
            let inner_w = w - pad * 2.0;
            let hdr_y = 20.0 * s;
            let back_rect = ItemRect { x: pad, y: hdr_y, w: 78.0 * s, h: 30.0 * s };
            self.draw_pill_button_fx(pixmap, back_rect, "<- Back", hovered == Some(StartAction::PowerBack), false, accent, text_main, 11.0 * s, 1.0, s);
            targets.push(StartHitTarget { action: StartAction::PowerBack, rect: back_rect });

            self.draw_text_centered(pixmap, "Power & Updates", 15.5 * s, w * 0.5, hdr_y + 15.0 * s, text_main);

            let badge_w = 104.0 * s;
            let badge_rect = ItemRect { x: w - pad - badge_w, y: hdr_y + 2.0 * s, w: badge_w, h: 26.0 * s };
            self.draw_3d_glass_button(
                pixmap,
                badge_rect.x,
                badge_rect.y,
                badge_rect.w,
                badge_rect.h,
                badge_rect.h * 0.5,
                if update_pending { Some(accent) } else { None },
                false,
                0.0,
                s,
            );
            self.draw_text_centered(
                pixmap,
                if update_pending { "Update Ready" } else { "Up to date" },
                9.8 * s,
                badge_rect.x + badge_rect.w * 0.5,
                badge_rect.y + badge_rect.h * 0.5,
                if update_pending { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { text_dim },
            );

            let grid_y = hdr_y + 50.0 * s;
            let gap = 10.0 * s;
            let card_w = (inner_w - gap) * 0.5;
            let card_h = 68.0 * s;

            let cards: [(StartAction, &str, &str, Option<Color>, bool); 6] = [
                (StartAction::PowerLock, "Lock", "Lock screen · Win+L", None, false),
                (StartAction::PowerSleep, "Sleep", "Low-power standby", None, false),
                (StartAction::PowerHibernate, "Hibernate", "Save session to disk", None, false),
                (StartAction::PowerSignOut, "Sign out", "Close apps & sign out", None, true),
                (
                    StartAction::PowerRestart,
                    if update_pending { "Update & Restart" } else { "Restart" },
                    if update_pending { "Install updates & reboot" } else { "Restart Windows" },
                    if update_pending { Some(amber) } else { None },
                    true,
                ),
                (
                    StartAction::PowerShutdown,
                    if update_pending { "Update & Shut down" } else { "Shut down" },
                    if update_pending { "Install updates & power off" } else { "Turn off PC" },
                    if update_pending { Some(accent) } else { None },
                    true,
                ),
            ];

            for (idx, (act, title, sub, base_tint, needs_confirm)) in cards.iter().enumerate() {
                let col = (idx % 2) as f32;
                let row = (idx / 2) as f32;
                let cx = pad + col * (card_w + gap);
                let cy = grid_y + row * (card_h + gap);
                let rect = ItemRect { x: cx, y: cy, w: card_w, h: card_h };
                let is_hov = hovered == Some(*act);
                let is_confirm = *needs_confirm && confirm_action == Some(*act);
                let tint = if is_confirm { Some(accent) } else { *base_tint };
                self.draw_3d_glass_button(pixmap, cx, cy, card_w, card_h, 16.0 * s, tint, is_hov || is_confirm, 1.0, s);
                let sub_txt = if is_confirm { "Click again to confirm!" } else { *sub };
                self.draw_text_left(pixmap, title, 13.5 * s, cx + 18.0 * s, cy + card_h * 0.37, text_main);
                self.draw_text_left(
                    pixmap,
                    sub_txt,
                    10.0 * s,
                    cx + 18.0 * s,
                    cy + card_h * 0.69,
                    if is_confirm { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { text_dim },
                );
                targets.push(StartHitTarget { action: *act, rect });
            }

            let upd_y = grid_y + 3.0 * (card_h + gap) + 4.0 * s;
            let upd_h = 46.0 * s;
            let upd_rect = ItemRect { x: pad, y: upd_y, w: inner_w, h: upd_h };
            let upd_hov = hovered == Some(StartAction::PowerWindowsUpdate);
            self.draw_3d_glass_button(
                pixmap,
                pad,
                upd_y,
                inner_w,
                upd_h,
                15.0 * s,
                if update_pending { Some(accent) } else { None },
                upd_hov,
                1.0,
                s,
            );
            let upd_sub = if update_pending {
                "Pending updates ready to install · Open Settings"
            } else {
                "Check for Windows updates"
            };
            self.draw_text_left(pixmap, "Windows Update", 12.5 * s, pad + 18.0 * s, upd_y + upd_h * 0.36, text_main);
            self.draw_text_left(pixmap, upd_sub, 9.6 * s, pad + 18.0 * s, upd_y + upd_h * 0.70, text_dim);
            self.draw_text_right(pixmap, "Open >", 10.5 * s, w - pad - 18.0 * s, upd_y + upd_h * 0.5, text_main);
            targets.push(StartHitTarget { action: StartAction::PowerWindowsUpdate, rect: upd_rect });

            self.draw_text_centered(
                pixmap,
                "Press Esc or click outside to close",
                9.2 * s,
                w * 0.5,
                h - 24.0 * s,
                text_dim,
            );
            return targets;
        }

        let mut targets = Vec::with_capacity(apps.len() + 5);
        let sx = 22.0 * s;
        let sy = 22.0 * s;
        let sw = w - 44.0 * s;
        let sh = 42.0 * s;
        let search_rect = ItemRect { x: sx, y: sy, w: sw, h: sh };
        let search_hot = hovered == Some(StartAction::SearchBox) || !query.is_empty();
        if let Some(sb) = rounded_rect(sx, sy, sw, sh, sh * 0.5) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.set_color(Color::from_rgba8(0xff, 0xff, 0xff, if search_hot { 0x28 } else { 0x1e }));
            pixmap.fill_path(&sb, &p, FillRule::Winding, Transform::identity(), None);
            let mut bp = Paint::default();
            bp.anti_alias = true;
            bp.set_color(if search_hot {
                Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8)
            } else {
                Color::from_rgba8(0xff, 0xff, 0xff, 0x4a)
            });
            let st = Stroke { width: (if search_hot { 1.3 } else { 1.0 }) * s, ..Stroke::default() };
            pixmap.stroke_path(&sb, &bp, &st, Transform::identity(), None);
        }
        if let Some(dot) = circle(sx + 20.0 * s, sy + sh * 0.5, 4.5 * s) {
            let mut dp = Paint::default();
            dp.anti_alias = true;
            dp.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff));
            pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
        }
        let display_q = if query.is_empty() {
            "|  Search apps…  (type & Enter)".to_string()
        } else {
            format!("{query}|")
        };
        self.draw_text_left(pixmap, &truncate_chars(&display_q, 38), 14.0 * s, sx + 34.0 * s, sy + sh * 0.5, if query.is_empty() { text_dim } else { text_main });
        targets.push(StartHitTarget { action: StartAction::SearchBox, rect: search_rect });

        let cols = 4usize;
        let rows = 3usize;
        let gx0 = 22.0 * s;
        let gy0 = sy + sh + 18.0 * s;
        let grid_w = w - 44.0 * s;
        let grid_h = h - gy0 - 68.0 * s;
        let cell_gap = 10.0 * s;
        let cell_w = (grid_w - cell_gap * (cols as f32 - 1.0)) / cols as f32;
        let cell_h = (grid_h - cell_gap * (rows as f32 - 1.0)) / rows as f32;

        for (idx, app) in apps.iter().take(cols * rows).enumerate() {
            let c = idx % cols;
            let r = idx / cols;
            let tx = gx0 + c as f32 * (cell_w + cell_gap);
            let ty = gy0 + r as f32 * (cell_h + cell_gap);
            let rect = ItemRect { x: tx, y: ty, w: cell_w, h: cell_h };
            if hovered == Some(StartAction::AppTile(idx)) {
                self.draw_3d_glass_button(pixmap, tx, ty, cell_w, cell_h, 16.0 * s, None, true, 1.0, s);
            }
            let icon_sz = 36.0 * s;
            self.draw_icon_or_badge(pixmap, app.name, app.icon_rgba, app.icon_w, app.icon_h, tx + (cell_w - icon_sz) * 0.5, ty + 10.0 * s, icon_sz, 16.0 * s, s);
            self.draw_text_centered(pixmap, &truncate_chars(app.name, 14), 11.0 * s, tx + cell_w * 0.5, ty + cell_h - 14.0 * s, text_main);
            targets.push(StartHitTarget { action: StartAction::AppTile(idx), rect });
        }

        let footer_y = h - 56.0 * s;
        if let Some(div) = rounded_rect(22.0 * s, footer_y, w - 44.0 * s, 1.0 * s, 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x36));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }

        let power_lbl = if update_pending { "Power •" } else { "Power" };
        let actions = [
            (StartAction::Settings, "Settings"),
            (StartAction::Explorer, "Explorer"),
            (StartAction::PowerMenu, power_lbl),
            (StartAction::QuitBar, "Quit Bar"),
        ];
        let btn_gap = 10.0 * s;
        let btn_w = (w - 44.0 * s - btn_gap * 3.0) / 4.0;
        let btn_h = 32.0 * s;
        let by = footer_y + 12.0 * s;
        for (i, (act, label)) in actions.iter().enumerate() {
            let bx = 22.0 * s + i as f32 * (btn_w + btn_gap);
            let rect = ItemRect { x: bx, y: by, w: btn_w, h: btn_h };
            let is_hov = hovered == Some(*act);
            let tint = if *act == StartAction::QuitBar && is_hov {
                Some(accent)
            } else if *act == StartAction::PowerMenu && update_pending {
                Some(amber)
            } else {
                None
            };
            self.draw_3d_glass_button(pixmap, bx, by, btn_w, btn_h, btn_h * 0.5, tint, is_hov, 1.0, s);
            self.draw_text_centered(pixmap, label, 11.5 * s, bx + btn_w * 0.5, by + btn_h * 0.5, text_main);
            targets.push(StartHitTarget { action: *act, rect });
        }
        targets
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_home_panel(
        &self,
        pixmap: &mut Pixmap,
        view: HomeView,
        tab: HomeTab,
        glass_opacity: u8,
        vfx_enabled: bool,
        wifi_on: bool,
        wifi_signal: u8,
        wifi_ssid: Option<&str>,
        bt_on: bool,
        bt_connected: bool,
        audio_vol: u8,
        audio_muted: bool,
        vol_frac: f32,
        slider_scale: f32,
        slider_glow: f32,
        slider_dragging: bool,
        notifications: &[NotificationView<'_>],
        notif_scroll: usize,
        clips: &[&str],
        media_clips: &[MediaClipView<'_>],
        clip_feedback: Option<&str>,
        wifi_nets: &[WifiRowView<'_>],
        wifi_scroll: usize,
        wifi_scanning: bool,
        bt_devices: &[BtRowView<'_>],
        vis: BarVisibility,
        dark: bool,
        dpi_scale: f32,
        hovered: Option<HomeAction>,
        hover_anim: f32,
    ) -> Vec<HomeHitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        let hfx = hover_anim.clamp(0.0, 1.35);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 22.0 * s, s);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let pad = 20.0 * s;
        let inner_w = w - pad * 2.0;

        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let text_dim = if dark { Color::from_rgba8(0xe0, 0xde, 0xff, 0xc8) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8);
        let indigo = Color::from_rgba8(0x63, 0x5b, 0xff, 0xe6);
        let mut targets = Vec::with_capacity(28);

        match view {
            HomeView::Wifi => {
                let mut y = 18.0 * s;
                let back_rect = ItemRect { x: pad, y, w: 72.0 * s, h: 30.0 * s };
                let tog_rect = ItemRect { x: w - pad - 134.0 * s, y, w: 54.0 * s, h: 30.0 * s };
                let ref_rect = ItemRect { x: w - pad - 72.0 * s, y, w: 72.0 * s, h: 30.0 * s };
                let wifi_title = if wifi_scanning && wifi_nets.len() <= 1 {
                    "Wi-Fi · Scanning...".to_string()
                } else if wifi_nets.is_empty() {
                    "Wi-Fi".to_string()
                } else {
                    format!("Wi-Fi · {}", wifi_nets.len())
                };
                self.draw_pill_button(pixmap, back_rect, "<- Back", hovered == Some(HomeAction::BackToMain), false, accent, text_main, 11.0 * s);
                self.draw_text_centered(pixmap, &wifi_title, 14.5 * s, w * 0.5 - 24.0 * s, y + 15.0 * s, text_main);
                self.draw_pill_button(pixmap, tog_rect, if wifi_on { "ON" } else { "OFF" }, hovered == Some(HomeAction::WifiToggle), wifi_on, indigo, text_main, 10.5 * s);
                self.draw_pill_button(pixmap, ref_rect, "Refresh", hovered == Some(HomeAction::WifiRefresh), false, accent, text_main, 10.5 * s);
                targets.push(HomeHitTarget { action: HomeAction::BackToMain, rect: back_rect });
                targets.push(HomeHitTarget { action: HomeAction::WifiToggle, rect: tog_rect });
                targets.push(HomeHitTarget { action: HomeAction::WifiRefresh, rect: ref_rect });
                y += 42.0 * s;

                if !wifi_on {
                    self.draw_text_centered(pixmap, "Wi-Fi is turned off", 13.0 * s, w * 0.5, y + 48.0 * s, text_dim);
                } else if wifi_nets.is_empty() {
                    self.draw_text_centered(pixmap, "No Wi-Fi networks found", 12.0 * s, w * 0.5, y + 48.0 * s, text_dim);
                } else {
                    let row_h = 42.0 * s;
                    let gap = 7.0 * s;
                    let start = wifi_scroll.min(wifi_nets.len().saturating_sub(1));
                    for (row_pos, (actual_idx, net)) in wifi_nets.iter().enumerate().skip(start).take(8).enumerate() {
                        let ry = y + row_pos as f32 * (row_h + gap);
                        if ry + row_h > h - 14.0 * s {
                            break;
                        }
                        let rect = ItemRect { x: pad, y: ry, w: inner_w, h: row_h };
                        let is_hov = hovered == Some(HomeAction::WifiSelect(actual_idx));
                        self.draw_3d_glass_button(
                            pixmap,
                            pad,
                            ry,
                            inner_w,
                            row_h,
                            14.0 * s,
                            if net.connected { Some(indigo) } else { None },
                            is_hov,
                            hfx,
                            s,
                        );
                        self.draw_text_left(pixmap, &truncate_chars(net.ssid, 26), 12.2 * s, pad + 14.0 * s, ry + row_h * 0.36, text_main);
                        let status = if net.connected {
                            format!("Connected  •  {}%", net.signal_pct)
                        } else {
                            format!("Signal  {}%", net.signal_pct)
                        };
                        self.draw_text_left(pixmap, &status, 9.8 * s, pad + 14.0 * s, ry + row_h * 0.72, text_dim);
                        let badge_txt = if net.connected { "Disconnect" } else { "Connect" };
                        let badge_rect = ItemRect { x: w - pad - 88.0 * s, y: ry + 8.0 * s, w: 78.0 * s, h: 26.0 * s };
                        self.draw_pill_button(pixmap, badge_rect, badge_txt, is_hov, net.connected, accent, text_main, 10.5 * s);
                        targets.push(HomeHitTarget { action: HomeAction::WifiSelect(actual_idx), rect });
                    }
                    if wifi_nets.len() > 8 {
                        let shown_end = (start + 8).min(wifi_nets.len());
                        self.draw_text_centered(
                            pixmap,
                            &format!("Scroll for more ({}-{} / {})", start + 1, shown_end, wifi_nets.len()),
                            8.8 * s,
                            w * 0.5,
                            h - 14.0 * s,
                            text_dim,
                        );
                    }
                }
                return targets;
            }
            HomeView::Bluetooth => {
                let mut y = 18.0 * s;
                let back_rect = ItemRect { x: pad, y, w: 72.0 * s, h: 30.0 * s };
                let tog_rect = ItemRect { x: w - pad - 134.0 * s, y, w: 54.0 * s, h: 30.0 * s };
                let ref_rect = ItemRect { x: w - pad - 72.0 * s, y, w: 72.0 * s, h: 30.0 * s };
                self.draw_pill_button(pixmap, back_rect, "<- Back", hovered == Some(HomeAction::BackToMain), false, accent, text_main, 11.0 * s);
                self.draw_text_centered(pixmap, "Bluetooth", 14.5 * s, w * 0.5 - 24.0 * s, y + 15.0 * s, text_main);
                self.draw_pill_button(pixmap, tog_rect, if bt_on { "ON" } else { "OFF" }, hovered == Some(HomeAction::BtToggle), bt_on, indigo, text_main, 10.5 * s);
                self.draw_pill_button(pixmap, ref_rect, "Refresh", hovered == Some(HomeAction::BtRefresh), false, accent, text_main, 10.5 * s);
                targets.push(HomeHitTarget { action: HomeAction::BackToMain, rect: back_rect });
                targets.push(HomeHitTarget { action: HomeAction::BtToggle, rect: tog_rect });
                targets.push(HomeHitTarget { action: HomeAction::BtRefresh, rect: ref_rect });
                y += 44.0 * s;

                if !bt_on {
                    self.draw_text_centered(pixmap, "Bluetooth is turned off", 13.0 * s, w * 0.5, y + 48.0 * s, text_dim);
                } else if bt_devices.is_empty() {
                    self.draw_text_centered(pixmap, "No paired Bluetooth devices found", 12.0 * s, w * 0.5, y + 48.0 * s, text_dim);
                } else {
                    let row_h = 44.0 * s;
                    let gap = 8.0 * s;
                    for (i, dev) in bt_devices.iter().take(7).enumerate() {
                        let ry = y + i as f32 * (row_h + gap);
                        self.draw_3d_glass_button(
                            pixmap,
                            pad,
                            ry,
                            inner_w,
                            row_h,
                            14.0 * s,
                            if dev.connected { Some(indigo) } else { None },
                            false,
                            0.0,
                            s,
                        );
                        self.draw_text_left(pixmap, &truncate_chars(dev.name, 28), 12.5 * s, pad + 14.0 * s, ry + row_h * 0.36, text_main);
                        let sub = if dev.connected { "Connected" } else { "Paired" };
                        self.draw_text_left(pixmap, sub, 10.0 * s, pad + 14.0 * s, ry + row_h * 0.72, if dev.connected { accent } else { text_dim });
                    }
                }
                let more_rect = ItemRect { x: pad, y: h - 48.0 * s, w: inner_w, h: 32.0 * s };
                self.draw_pill_button(pixmap, more_rect, "More Bluetooth Settings", hovered == Some(HomeAction::OpenBtSettings), false, accent, text_main, 11.5 * s);
                targets.push(HomeHitTarget { action: HomeAction::OpenBtSettings, rect: more_rect });
                return targets;
            }
            HomeView::Glass => {
                let mut y = 18.0 * s;
                let back_rect = ItemRect { x: pad, y, w: 72.0 * s, h: 30.0 * s };
                let clear_rect = ItemRect { x: w - pad - 72.0 * s, y, w: 72.0 * s, h: 30.0 * s };
                self.draw_pill_button(pixmap, back_rect, "<- Back", hovered == Some(HomeAction::BackToMain), false, accent, text_main, 11.0 * s);
                self.draw_text_centered(pixmap, "Glass Opacity", 14.5 * s, w * 0.5, y + 15.0 * s, text_main);
                self.draw_pill_button(pixmap, clear_rect, "Clear", hovered == Some(HomeAction::OpacityPreset(5)), glass_opacity <= 8, indigo, text_main, 10.5 * s);
                targets.push(HomeHitTarget { action: HomeAction::BackToMain, rect: back_rect });
                targets.push(HomeHitTarget { action: HomeAction::OpacityPreset(5), rect: clear_rect });
                y += 52.0 * s;

                let card_h = 136.0 * s;
                if let Some(card) = rounded_rect(pad, y, inner_w, card_h, 18.0 * s) {
                    let mut p = Paint::default();
                    p.anti_alias = true;
                    p.set_color(Color::from_rgba8(0x10, 0x16, 0x2a, 0x52));
                    pixmap.fill_path(&card, &p, FillRule::Winding, Transform::identity(), None);
                    let mut bp = Paint::default();
                    bp.anti_alias = true;
                    bp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x36));
                    let st = Stroke { width: 1.0 * s, ..Stroke::default() };
                    pixmap.stroke_path(&card, &bp, &st, Transform::identity(), None);
                }

                self.draw_text_left(pixmap, "TRANSPARENCY", 10.0 * s, pad + 18.0 * s, y + 24.0 * s, text_dim);
                self.draw_text_right(pixmap, &format!("{glass_opacity}%"), 22.0 * s, w - pad - 18.0 * s, y + 28.0 * s, text_main);

                let glow = slider_glow.clamp(0.0, 1.0);
                let sc = slider_scale.clamp(0.85, 1.55);
                let sl_x = pad + 18.0 * s;
                let sl_w = inner_w - 36.0 * s;
                let sl_h = (13.0 + 3.0 * glow) * s;
                let sl_y = y + 60.0 * s - (sl_h - 13.0 * s) * 0.5;
                let sl_hit = ItemRect { x: sl_x, y: sl_y - 10.0 * s, w: sl_w, h: sl_h + 20.0 * s };
                if let Some(tr) = rounded_rect(sl_x, sl_y, sl_w, sl_h, sl_h * 0.5) {
                    let mut p = Paint::default();
                    p.anti_alias = true;
                    p.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x2a));
                    pixmap.fill_path(&tr, &p, FillRule::Winding, Transform::identity(), None);
                }
                let frac = ((glass_opacity.clamp(5, 85) - 5) as f32 / 80.0).clamp(0.0, 1.0);
                let fw = (sl_w * frac).max(sl_h);
                if glow > 0.02 {
                    if let Some(bloom) = rounded_rect(sl_x - 2.0 * s, sl_y - 2.5 * s, fw + 4.0 * s, sl_h + 5.0 * s, (sl_h + 5.0 * s) * 0.5) {
                        let mut bp = Paint::default();
                        bp.anti_alias = true;
                        bp.set_color(Color::from_rgba8(0xc0, 0x84, 0xfc, (glow * 0x62 as f32) as u8));
                        pixmap.fill_path(&bloom, &bp, FillRule::Winding, Transform::identity(), None);
                    }
                }
                if let Some(fl) = rounded_rect(sl_x, sl_y, fw, sl_h, sl_h * 0.5) {
                    let mut p = Paint::default();
                    p.anti_alias = true;
                    if let Some(og) = LinearGradient::new(
                        Point::from_xy(sl_x, sl_y),
                        Point::from_xy(sl_x + sl_w, sl_y),
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(0x38, 0xbd, 0xf8, 0xff)),
                            GradientStop::new(0.55, Color::from_rgba8(0xc0, 0x84, 0xfc, 0xff)),
                            GradientStop::new(1.0, Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        p.shader = og;
                    }
                    pixmap.fill_path(&fl, &p, FillRule::Winding, Transform::identity(), None);
                }
                let knob_x = sl_x + (sl_w - sl_h) * frac + sl_h * 0.5;
                let knob_cy = sl_y + sl_h * 0.5;
                if glow > 0.02 {
                    if let Some(aura) = circle(knob_x, knob_cy, (10.0 + 7.0 * glow) * s * sc) {
                        let mut ap = Paint::default();
                        ap.anti_alias = true;
                        ap.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, (glow * 0x48 as f32) as u8));
                        pixmap.fill_path(&aura, &ap, FillRule::Winding, Transform::identity(), None);
                    }
                }
                if let Some(knob) = circle(knob_x, knob_cy, 8.2 * s * sc) {
                    let mut kp = Paint::default();
                    kp.anti_alias = true;
                    kp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0xff));
                    pixmap.fill_path(&knob, &kp, FillRule::Winding, Transform::identity(), None);
                }
                if slider_dragging || glow > 0.55 {
                    if let Some(core) = circle(knob_x, knob_cy, 3.2 * s * sc) {
                        let mut cp = Paint::default();
                        cp.anti_alias = true;
                        cp.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff));
                        pixmap.fill_path(&core, &cp, FillRule::Winding, Transform::identity(), None);
                    }
                }
                targets.push(HomeHitTarget { action: HomeAction::OpacitySlider, rect: sl_hit });

                let by = y + 92.0 * s;
                let gap = 8.0 * s;
                let bw = (inner_w - 36.0 * s - gap * 2.0) / 3.0;
                for (i, (act, lbl, prim)) in [
                    (HomeAction::OpacityDown, "- 5%", false),
                    (HomeAction::OpacityPreset(15), "15%", glass_opacity.abs_diff(15) <= 2),
                    (HomeAction::OpacityUp, "+ 5%", false),
                ]
                .iter()
                .enumerate()
                {
                    let rect = ItemRect { x: sl_x + i as f32 * (bw + gap), y: by, w: bw, h: 30.0 * s };
                    self.draw_pill_button(pixmap, rect, lbl, hovered == Some(*act), *prim, accent, text_main, 11.5 * s);
                    targets.push(HomeHitTarget { action: *act, rect });
                }

                y += card_h + 20.0 * s;
                self.draw_text_left(pixmap, "QUICK PRESETS", 9.5 * s, pad, y + 6.0 * s, text_dim);
                y += 18.0 * s;
                let pw = (inner_w - gap * 3.0) / 4.0;
                for (i, (v, name)) in [(5u8, "Clear"), (20, "Crystal"), (45, "Smoked"), (75, "Frosted")].iter().enumerate() {
                    let rect = ItemRect { x: pad + i as f32 * (pw + gap), y, w: pw, h: 34.0 * s };
                    let active = glass_opacity.abs_diff(*v) <= 4;
                    let act = HomeAction::OpacityPreset(*v);
                    self.draw_pill_button(pixmap, rect, &format!("{name} {v}%"), hovered == Some(act), active, indigo, text_main, 9.8 * s);
                    targets.push(HomeHitTarget { action: act, rect });
                }
                return targets;
            }
            HomeView::Settings => {
                let mut y = 18.0 * s;
                let back_rect = ItemRect { x: pad, y, w: 72.0 * s, h: 30.0 * s };
                let reset_rect = ItemRect { x: w - pad - 68.0 * s, y, w: 68.0 * s, h: 30.0 * s };
                self.draw_pill_button(pixmap, back_rect, "<- Back", hovered == Some(HomeAction::BackToMain), false, accent, text_main, 11.0 * s);
                self.draw_text_centered(pixmap, "Bar Settings", 14.5 * s, w * 0.5, y + 15.0 * s, text_main);
                self.draw_pill_button(pixmap, reset_rect, "Reset", hovered == Some(HomeAction::ResetSettings), false, accent, text_main, 10.5 * s);
                targets.push(HomeHitTarget { action: HomeAction::BackToMain, rect: back_rect });
                targets.push(HomeHitTarget { action: HomeAction::ResetSettings, rect: reset_rect });
                y += 44.0 * s;

                self.draw_text_left(pixmap, "VISIBLE BAR ITEMS", 9.5 * s, pad, y + 6.0 * s, text_dim);
                y += 18.0 * s;

                let items: [(u8, &str, bool); 8] = [
                    (0, "CPU Usage", vis.cpu),
                    (1, "RAM Usage", vis.ram),
                    (2, "GPU Usage", vis.gpu),
                    (3, "Disk (C:)", vis.disk),
                    (4, "Thermal (CPU/SSD)", vis.temp),
                    (5, "Active Window Pill", vis.pill),
                    (6, "Battery Icon", vis.battery),
                    (7, "Smart Auto-Hide", vis.auto_hide),
                ];
                let gap_x = 8.0 * s;
                let gap_y = 7.0 * s;
                let card_w = (inner_w - gap_x) * 0.5;
                let card_h = 44.0 * s;

                for (i, (id, label, on)) in items.iter().enumerate() {
                    let col = (i % 2) as f32;
                    let row = (i / 2) as f32;
                    let bx = pad + col * (card_w + gap_x);
                    let by = y + row * (card_h + gap_y);
                    let rect = ItemRect { x: bx, y: by, w: card_w, h: card_h };
                    let act = HomeAction::ToggleItem(*id);
                    let is_hov = hovered == Some(act);
                    self.draw_3d_glass_button(
                        pixmap,
                        bx,
                        by,
                        card_w,
                        card_h,
                        14.0 * s,
                        if *on { Some(indigo) } else { None },
                        is_hov,
                        hfx,
                        s,
                    );
                    if let Some(dot) = circle(bx + 15.0 * s, by + card_h * 0.5, 4.2 * s) {
                        let mut dp = Paint::default();
                        dp.anti_alias = true;
                        dp.set_color(if *on {
                            Color::from_rgba8(0x6e, 0xe7, 0xb7, 0xff)
                        } else {
                            Color::from_rgba8(0xff, 0xff, 0xff, 0x42)
                        });
                        pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                    }
                    self.draw_text_left(pixmap, label, 10.6 * s, bx + 26.0 * s, by + card_h * 0.5, if *on { text_main } else { text_dim });
                    let badge_w = 36.0 * s;
                    let badge_h = 20.0 * s;
                    let badge_rect = ItemRect {
                        x: bx + card_w - badge_w - 10.0 * s,
                        y: by + (card_h - badge_h) * 0.5,
                        w: badge_w,
                        h: badge_h,
                    };
                    if let Some(bp_path) = rounded_rect(badge_rect.x, badge_rect.y, badge_rect.w, badge_rect.h, badge_h * 0.5) {
                        let mut bp = Paint::default();
                        bp.anti_alias = true;
                        bp.set_color(if *on { accent } else { Color::from_rgba8(0xff, 0xff, 0xff, 0x1e) });
                        pixmap.fill_path(&bp_path, &bp, FillRule::Winding, Transform::identity(), None);
                    }
                    self.draw_text_centered(
                        pixmap,
                        if *on { "ON" } else { "OFF" },
                        8.8 * s,
                        badge_rect.x + badge_w * 0.5,
                        badge_rect.y + badge_h * 0.5,
                        if *on { text_main } else { text_dim },
                    );
                    targets.push(HomeHitTarget { action: act, rect });
                }

                y += 4.0 * (card_h + gap_y) + 10.0 * s;
                self.draw_text_left(pixmap, "SYSTEM & APPEARANCE", 9.5 * s, pad, y + 6.0 * s, text_dim);
                y += 18.0 * s;

                let auto_h = 42.0 * s;
                let auto_rect = ItemRect { x: pad, y, w: inner_w, h: auto_h };
                let auto_on = vis.start_with_windows;
                let auto_hov = hovered == Some(HomeAction::ToggleAutostart);
                self.draw_3d_glass_button(
                    pixmap,
                    pad,
                    y,
                    inner_w,
                    auto_h,
                    14.0 * s,
                    if auto_on { Some(indigo) } else { None },
                    auto_hov,
                    hfx,
                    s,
                );
                if let Some(dot) = circle(pad + 15.0 * s, y + auto_h * 0.5, 4.2 * s) {
                    let mut dp = Paint::default();
                    dp.anti_alias = true;
                    dp.set_color(if auto_on {
                        Color::from_rgba8(0x6e, 0xe7, 0xb7, 0xff)
                    } else {
                        Color::from_rgba8(0xff, 0xff, 0xff, 0x42)
                    });
                    pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                }
                self.draw_text_left(pixmap, "Start with Windows", 11.0 * s, pad + 26.0 * s, y + auto_h * 0.36, if auto_on { text_main } else { text_dim });
                self.draw_text_left(pixmap, "Launch automatically on sign-in", 8.8 * s, pad + 26.0 * s, y + auto_h * 0.72, text_dim);
                let badge_w = 38.0 * s;
                let badge_h = 20.0 * s;
                let ab_rect = ItemRect {
                    x: pad + inner_w - badge_w - 10.0 * s,
                    y: y + (auto_h - badge_h) * 0.5,
                    w: badge_w,
                    h: badge_h,
                };
                if let Some(bp_path) = rounded_rect(ab_rect.x, ab_rect.y, ab_rect.w, ab_rect.h, badge_h * 0.5) {
                    let mut bp = Paint::default();
                    bp.anti_alias = true;
                    bp.set_color(if auto_on { accent } else { Color::from_rgba8(0xff, 0xff, 0xff, 0x1e) });
                    pixmap.fill_path(&bp_path, &bp, FillRule::Winding, Transform::identity(), None);
                }
                self.draw_text_centered(
                    pixmap,
                    if auto_on { "ON" } else { "OFF" },
                    8.8 * s,
                    ab_rect.x + badge_w * 0.5,
                    ab_rect.y + badge_h * 0.5,
                    if auto_on { text_main } else { text_dim },
                );
                targets.push(HomeHitTarget { action: HomeAction::ToggleAutostart, rect: auto_rect });
                y += auto_h + 9.0 * s;

                let btn_h = 34.0 * s;
                let glass_rect = ItemRect { x: pad, y, w: card_w, h: btn_h };
                let time_rect = ItemRect { x: pad + card_w + gap_x, y, w: card_w, h: btn_h };
                self.draw_pill_button(pixmap, glass_rect, &format!("Glass · {glass_opacity}% >"), hovered == Some(HomeAction::OpenGlass), false, indigo, text_main, 10.8 * s);
                self.draw_pill_button(pixmap, time_rect, "Sync Time / Date", hovered == Some(HomeAction::OpenDateTimeSettings), false, indigo, text_main, 10.8 * s);
                targets.push(HomeHitTarget { action: HomeAction::OpenGlass, rect: glass_rect });
                targets.push(HomeHitTarget { action: HomeAction::OpenDateTimeSettings, rect: time_rect });

                self.draw_text_centered(
                    pixmap,
                    "Apps & Clock stay visible so you can always reopen Settings",
                    8.8 * s,
                    w * 0.5,
                    h - 22.0 * s,
                    text_dim,
                );
                return targets;
            }
            HomeView::Main => {}
        }

        let mut y = 16.0 * s;
        // 1. UNIFIED MEDIA & VOLUME GLASS CARD (replaces Glass Opacity slider)
        let card_h = 112.0 * s;
        if let Some(card) = rounded_rect(pad, y, inner_w, card_h, 16.0 * s) {
            let mut cp = Paint::default();
            cp.anti_alias = true;
            cp.set_color(Color::from_rgba8(0x10, 0x16, 0x2a, 0x48));
            pixmap.fill_path(&card, &cp, FillRule::Winding, Transform::identity(), None);
            if let Some(sheen) = rounded_rect(pad + 1.5 * s, y + 1.2 * s, inner_w - 3.0 * s, card_h * 0.36, 14.5 * s) {
                if let Some(sg) = LinearGradient::new(
                    Point::from_xy(pad, y + 1.2 * s),
                    Point::from_xy(pad, y + 1.2 * s + card_h * 0.36),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x1c)),
                        GradientStop::new(1.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x00)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.shader = sg;
                    pixmap.fill_path(&sheen, &sp, FillRule::Winding, Transform::identity(), None);
                }
            }
            let mut cbp = Paint::default();
            cbp.anti_alias = true;
            if let Some(cg) = LinearGradient::new(
                Point::from_xy(pad, y),
                Point::from_xy(pad + inner_w, y + card_h),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x58)),
                    GradientStop::new(0.5, Color::from_rgba8(0xba, 0xe6, 0xfd, 0x24)),
                    GradientStop::new(1.0, Color::from_rgba8(0x99, 0xf6, 0xe4, 0x48)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                cbp.shader = cg;
            }
            let cst = Stroke { width: 1.0 * s, ..Stroke::default() };
            pixmap.stroke_path(&card, &cbp, &cst, Transform::identity(), None);
        }

        let card_pad = 12.0 * s;
        let card_inner_w = inner_w - card_pad * 2.0;
        let cx0 = pad + card_pad;

        // Card Header: title + live volume %
        self.draw_text_left(pixmap, "MEDIA & VOLUME", 9.0 * s, cx0, y + 16.0 * s, text_dim);
        let vol_readout = if audio_muted { "Muted".to_string() } else { format!("{audio_vol}%") };
        let vol_col = if audio_muted { accent } else { text_main };
        self.draw_text_right(pixmap, &vol_readout, 10.5 * s, pad + inner_w - card_pad, y + 16.0 * s, vol_col);

        // Card Middle: Prev | Play / Pause | Next
        let media_y = y + 32.0 * s;
        let btn_gap = 8.0 * s;
        let prev_w = 72.0 * s;
        let next_w = 72.0 * s;
        let play_w = card_inner_w - prev_w - next_w - btn_gap * 2.0;
        let media_h = 34.0 * s;
        let media_btns = [
            (HomeAction::MediaPrev, cx0, prev_w, "<< Prev", false),
            (HomeAction::MediaPlayPause, cx0 + prev_w + btn_gap, play_w, "Play / Pause", true),
            (HomeAction::MediaNext, cx0 + prev_w + btn_gap + play_w + btn_gap, next_w, "Next >>", false),
        ];
        for (act, bx, bw, label, primary) in media_btns {
            let rect = ItemRect { x: bx, y: media_y, w: bw, h: media_h };
            self.draw_pill_button_fx(pixmap, rect, label, hovered == Some(act), primary, accent, text_main, 11.2 * s, hfx, s);
            targets.push(HomeHitTarget { action: act, rect });
        }

        // Card Bottom: Mute | live clickable volume slider | - | +
        let aud_y = y + 75.0 * s;
        let aud_h = 26.0 * s;
        let mute_w = 50.0 * s;
        let pm_w = 26.0 * s;
        let mute_rect = ItemRect { x: cx0, y: aud_y, w: mute_w, h: aud_h };
        let vol_minus_rect = ItemRect { x: pad + inner_w - card_pad - pm_w * 2.0 - 4.0 * s, y: aud_y, w: pm_w, h: aud_h };
        let vol_plus_rect = ItemRect { x: pad + inner_w - card_pad - pm_w, y: aud_y, w: pm_w, h: aud_h };
        self.draw_pill_button_fx(pixmap, mute_rect, if audio_muted { "Unm" } else { "Mute" }, hovered == Some(HomeAction::VolumeMute), audio_muted, accent, text_main, 9.8 * s, hfx, s);
        self.draw_pill_button_fx(pixmap, vol_minus_rect, "-", hovered == Some(HomeAction::VolumeDown), false, accent, text_main, 13.0 * s, hfx, s);
        self.draw_pill_button_fx(pixmap, vol_plus_rect, "+", hovered == Some(HomeAction::VolumeUp), false, accent, text_main, 13.0 * s, hfx, s);
        targets.push(HomeHitTarget { action: HomeAction::VolumeMute, rect: mute_rect });
        targets.push(HomeHitTarget { action: HomeAction::VolumeDown, rect: vol_minus_rect });
        targets.push(HomeHitTarget { action: HomeAction::VolumeUp, rect: vol_plus_rect });

        let glow = slider_glow.clamp(0.0, 1.0);
        let sc = slider_scale.clamp(0.85, 1.55);
        let sl_x = cx0 + mute_w + 8.0 * s;
        let sl_w = (vol_minus_rect.x - sl_x - 8.0 * s).max(24.0 * s);
        let sl_h = (7.5 + 2.7 * glow) * s;
        let sl_y = aud_y + (aud_h - sl_h) * 0.5;
        let sl_hit = ItemRect { x: sl_x, y: aud_y - 3.0 * s, w: sl_w, h: aud_h + 6.0 * s };
        if let Some(tr) = rounded_rect(sl_x, sl_y, sl_w, sl_h, sl_h * 0.5) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x26));
            pixmap.fill_path(&tr, &p, FillRule::Winding, Transform::identity(), None);
        }
        let vfrac = if audio_muted { 0.0 } else { vol_frac.clamp(0.0, 1.0) };
        let vfw = (sl_w * vfrac).max(sl_h);
        if !audio_muted && glow > 0.02 {
            if let Some(bloom) = rounded_rect(sl_x - 1.5 * s, sl_y - 2.4 * s, vfw + 3.0 * s, sl_h + 4.8 * s, (sl_h + 4.8 * s) * 0.5) {
                let mut bp = Paint::default();
                bp.anti_alias = true;
                bp.set_color(Color::from_rgba8(0xc0, 0x84, 0xfc, (glow * 0x5c as f32) as u8));
                pixmap.fill_path(&bloom, &bp, FillRule::Winding, Transform::identity(), None);
            }
        }
        if let Some(fl) = rounded_rect(sl_x, sl_y, vfw, sl_h, sl_h * 0.5) {
            let mut p = Paint::default();
            p.anti_alias = true;
            if audio_muted {
                p.set_color(Color::from_rgba8(0x88, 0x8e, 0xa8, 0x90));
            } else if let Some(vg) = LinearGradient::new(
                Point::from_xy(sl_x, sl_y),
                Point::from_xy(sl_x + sl_w, sl_y),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0x63, 0x5b, 0xff, 0xff)),
                    GradientStop::new(0.55, Color::from_rgba8(0xc0, 0x84, 0xfc, 0xff)),
                    GradientStop::new(1.0, Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                p.shader = vg;
            }
            pixmap.fill_path(&fl, &p, FillRule::Winding, Transform::identity(), None);
        }
        let knob_x = sl_x + (sl_w - sl_h) * vfrac + sl_h * 0.5;
        let knob_cy = sl_y + sl_h * 0.5;
        if let Some(outer_aura) = circle(knob_x, knob_cy, (9.0 + 7.0 * glow) * s * sc) {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(if audio_muted {
                Color::from_rgba8(0xff, 0xff, 0xff, 0x24)
            } else {
                Color::from_rgba8(0xff, 0x5f, 0xa8, (0x22 as f32 + glow * 0x40 as f32) as u8)
            });
            pixmap.fill_path(&outer_aura, &gp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(kglow) = circle(knob_x, knob_cy, (8.2 + 2.5 * glow) * s * sc) {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x40));
            pixmap.fill_path(&kglow, &gp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(knob) = circle(knob_x, knob_cy, 6.0 * s * sc) {
            let mut kp = Paint::default();
            kp.anti_alias = true;
            kp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0xff));
            pixmap.fill_path(&knob, &kp, FillRule::Winding, Transform::identity(), None);
        }
        if !audio_muted && (slider_dragging || glow > 0.55) {
            if let Some(core) = circle(knob_x, knob_cy, 2.6 * s * sc) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff));
                pixmap.fill_path(&core, &cp, FillRule::Winding, Transform::identity(), None);
            }
            let badge_w = 34.0 * s;
            let badge_h = 17.0 * s;
            let bx = (knob_x - badge_w * 0.5).clamp(sl_x - 2.0 * s, sl_x + sl_w - badge_w + 2.0 * s);
            let by = sl_y - badge_h - 6.0 * s;
            if let Some(badge) = rounded_rect(bx, by, badge_w, badge_h, badge_h * 0.5) {
                let mut bp = Paint::default();
                bp.anti_alias = true;
                bp.set_color(Color::from_rgba8(0x14, 0x1a, 0x30, 0xe6));
                pixmap.fill_path(&badge, &bp, FillRule::Winding, Transform::identity(), None);
                let mut bsp = Paint::default();
                bsp.anti_alias = true;
                bsp.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xd8));
                let bst = Stroke { width: 1.0 * s, ..Stroke::default() };
                pixmap.stroke_path(&badge, &bsp, &bst, Transform::identity(), None);
            }
            self.draw_text_centered(
                pixmap,
                &format!("{audio_vol}%"),
                8.8 * s,
                bx + badge_w * 0.5,
                by + badge_h * 0.5,
                Color::from_rgba8(0xff, 0xff, 0xff, 0xff),
            );
        }
        targets.push(HomeHitTarget { action: HomeAction::SoundSlider, rect: sl_hit });
        y += card_h + 14.0 * s;

        // 3. QUICK SETTINGS — Crisp Windows-11-style 2x2 grid + Settings shortcut
        self.draw_text_left(pixmap, "QUICK SETTINGS", 9.5 * s, pad, y + 6.0 * s, text_dim);
        let set_rect = ItemRect { x: w - pad - 78.0 * s, y: y - 4.0 * s, w: 78.0 * s, h: 20.0 * s };
        self.draw_pill_button_fx(pixmap, set_rect, "Settings >", hovered == Some(HomeAction::OpenSettings), false, accent, text_main, 9.2 * s, hfx, s);
        targets.push(HomeHitTarget { action: HomeAction::OpenSettings, rect: set_rect });
        y += 18.0 * s;
        let qs_gap = 8.0 * s;
        let col_w = (inner_w - qs_gap) * 0.5;
        let win_blue = Color::from_rgba8(0x2b, 0x72, 0xff, 0xe8);
        let row1_h = 46.0 * s;

        let wifi_sub = if !wifi_on {
            "Off".to_string()
        } else if let Some(ssid) = wifi_ssid {
            truncate_chars(ssid, 14)
        } else {
            "On".to_string()
        };
        let bt_sub = if !bt_on {
            "Off"
        } else if bt_connected {
            "Connected"
        } else {
            "On"
        };

        // Row 1: Wi-Fi & Bluetooth Split Tiles
        for (i, (title, sub, active, is_wifi, left_act, right_act)) in [
            ("Wi-Fi", wifi_sub.as_str(), wifi_on, true, HomeAction::WifiToggle, HomeAction::OpenWifi),
            ("Bluetooth", bt_sub, bt_on, false, HomeAction::BtToggle, HomeAction::OpenBluetooth),
        ]
        .iter()
        .enumerate()
        {
            let bx = pad + i as f32 * (col_w + qs_gap);
            let split_w = (col_w * 0.74).round();
            let chev_w = col_w - split_w;
            let left_rect = ItemRect { x: bx, y, w: split_w, h: row1_h };
            let right_rect = ItemRect { x: bx + split_w, y, w: chev_w, h: row1_h };

            self.draw_3d_glass_button(
                pixmap,
                bx,
                y,
                col_w,
                row1_h,
                14.0 * s,
                if *active { Some(win_blue) } else { None },
                false,
                0.0,
                s,
            );
            if hovered == Some(*left_act) || hovered == Some(*right_act) {
                let hr = if hovered == Some(*left_act) { left_rect } else { right_rect };
                self.draw_3d_slot_bubble(
                    pixmap,
                    hr.x + 2.0 * s,
                    hr.y + 2.0 * s,
                    (hr.w - 4.0 * s).max(8.0),
                    (hr.h - 4.0 * s).max(8.0),
                    11.0 * s,
                    0.55 + 0.45 * hfx.min(1.0),
                    false,
                    dark,
                    s,
                );
            }
            if let Some(div) = rounded_rect(bx + split_w - 0.5 * s, y + 10.0 * s, 1.0 * s, row1_h - 20.0 * s, 0.5) {
                let mut dp = Paint::default();
                dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x42));
                pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
            }

            let icx = bx + 20.0 * s;
            let icy = y + row1_h * 0.5;
            if *is_wifi {
                self.draw_wifi_icon(pixmap, icx, icy, 15.0 * s, wifi_on, wifi_signal, dark);
            } else {
                self.draw_bt_icon(pixmap, icx, icy, 14.0 * s, bt_on, bt_connected, dark);
            }
            let tx = bx + 36.0 * s;
            self.draw_text_left(pixmap, title, 11.5 * s, tx, y + row1_h * 0.36, text_main);
            self.draw_text_left(pixmap, sub, 9.2 * s, tx, y + row1_h * 0.69, if *active { Color::from_rgba8(0xe8, 0xf2, 0xff, 0xee) } else { text_dim });
            self.draw_text_centered(pixmap, ">", 12.0 * s, bx + split_w + chev_w * 0.5, icy, text_main);
            targets.push(HomeHitTarget { action: *left_act, rect: left_rect });
            targets.push(HomeHitTarget { action: *right_act, rect: right_rect });
        }
        y += row1_h + qs_gap;

        // Row 2: Glass Transparency Split Button + Sakuga VFX Toggle
        let row2_h = 36.0 * s;
        let glass_lbl = format!("Glass · {glass_opacity}%");
        let gb_split = (col_w * 0.74).round();
        let gb_chev = col_w - gb_split;
        let g_left = ItemRect { x: pad, y, w: gb_split, h: row2_h };
        let g_right = ItemRect { x: pad + gb_split, y, w: gb_chev, h: row2_h };
        self.draw_3d_glass_button(pixmap, pad, y, col_w, row2_h, 14.0 * s, Some(indigo), false, 0.0, s);
        if hovered == Some(HomeAction::OpacityCycle) || hovered == Some(HomeAction::OpenGlass) {
            let hr = if hovered == Some(HomeAction::OpacityCycle) { g_left } else { g_right };
            self.draw_3d_slot_bubble(
                pixmap,
                hr.x + 2.0 * s,
                hr.y + 2.0 * s,
                (hr.w - 4.0 * s).max(8.0),
                (hr.h - 4.0 * s).max(8.0),
                11.0 * s,
                0.55 + 0.45 * hfx.min(1.0),
                false,
                dark,
                s,
            );
        }
        if let Some(div) = rounded_rect(pad + gb_split - 0.5 * s, y + 8.0 * s, 1.0 * s, row2_h - 16.0 * s, 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x42));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }
        self.draw_text_centered(pixmap, &glass_lbl, 11.2 * s, pad + gb_split * 0.5, y + row2_h * 0.5, text_main);
        self.draw_text_centered(pixmap, ">", 11.5 * s, pad + gb_split + gb_chev * 0.5, y + row2_h * 0.5, text_main);
        targets.push(HomeHitTarget { action: HomeAction::OpacityCycle, rect: g_left });
        targets.push(HomeHitTarget { action: HomeAction::OpenGlass, rect: g_right });

        let vfx_rect = ItemRect { x: pad + col_w + qs_gap, y, w: col_w, h: row2_h };
        self.draw_pill_button_fx(pixmap, vfx_rect, "VFX", hovered == Some(HomeAction::VfxToggle), vfx_enabled, accent, text_main, 11.5 * s, hfx, s);
        targets.push(HomeHitTarget { action: HomeAction::VfxToggle, rect: vfx_rect });
        y += row2_h + 14.0 * s;

        // 4. TABS (NOTIFICATIONS | CLIPBOARD)
        let tab_w = (inner_w - 8.0 * s) * 0.5;
        let tab_h = 28.0 * s;
        let notif_tab_lbl = if notifications.is_empty() {
            "Notifications".to_string()
        } else {
            format!("Notifications · {}", notifications.len())
        };
        for (i, (t, lbl)) in [
            (HomeTab::Notifications, notif_tab_lbl.as_str()),
            (HomeTab::Clipboard, "Clipboard"),
        ]
        .iter()
        .enumerate()
        {
            let rect = ItemRect { x: pad + i as f32 * (tab_w + 8.0 * s), y, w: tab_w, h: tab_h };
            self.draw_pill_button_fx(pixmap, rect, lbl, hovered == Some(HomeAction::Tab(*t)), tab == *t, accent, text_main, 11.2 * s, hfx, s);
            targets.push(HomeHitTarget { action: HomeAction::Tab(*t), rect });
        }
        y += tab_h + 10.0 * s;

        match tab {
            HomeTab::Notifications => {
                let total = notifications.len();
                let page_sz = 4usize;
                let start = notif_scroll.min(total.saturating_sub(1));
                let end = (start + page_sz).min(total);
                let hdr_txt = if total == 0 {
                    "ALL NOTIFICATIONS".to_string()
                } else {
                    format!("NOTIFICATIONS · {}-{} / {}", start + 1, end, total)
                };
                self.draw_text_left(pixmap, &hdr_txt, 8.8 * s, pad, y + 7.0 * s, text_dim);

                let btn_h = 20.0 * s;
                let btn_y = y - 3.0 * s;
                let ref_w = 54.0 * s;
                let clr_w = 42.0 * s;
                let nav_w = 22.0 * s;
                let gap_b = 4.0 * s;

                let ref_rect = ItemRect { x: w - pad - ref_w, y: btn_y, w: ref_w, h: btn_h };
                let clr_rect = ItemRect { x: ref_rect.x - gap_b - clr_w, y: btn_y, w: clr_w, h: btn_h };
                let next_rect = ItemRect { x: clr_rect.x - gap_b - nav_w, y: btn_y, w: nav_w, h: btn_h };
                let prev_rect = ItemRect { x: next_rect.x - gap_b - nav_w, y: btn_y, w: nav_w, h: btn_h };

                self.draw_pill_button_fx(pixmap, prev_rect, "<", hovered == Some(HomeAction::NotifPrevPage), false, accent, text_main, 9.5 * s, hfx, s);
                self.draw_pill_button_fx(pixmap, next_rect, ">", hovered == Some(HomeAction::NotifNextPage), false, accent, text_main, 9.5 * s, hfx, s);
                self.draw_pill_button_fx(pixmap, clr_rect, "Clear", hovered == Some(HomeAction::NotifClearAll), false, accent, text_main, 9.0 * s, hfx, s);
                self.draw_pill_button_fx(pixmap, ref_rect, "Refresh", hovered == Some(HomeAction::NotifRefresh), false, accent, text_main, 9.0 * s, hfx, s);
                targets.push(HomeHitTarget { action: HomeAction::NotifPrevPage, rect: prev_rect });
                targets.push(HomeHitTarget { action: HomeAction::NotifNextPage, rect: next_rect });
                targets.push(HomeHitTarget { action: HomeAction::NotifClearAll, rect: clr_rect });
                targets.push(HomeHitTarget { action: HomeAction::NotifRefresh, rect: ref_rect });
                y += 19.0 * s;

                if notifications.is_empty() {
                    self.draw_text_centered(pixmap, "No notifications", 11.5 * s, w * 0.5, y + 60.0 * s, text_dim);
                } else {
                    let row_h = 34.0 * s;
                    let row_gap = 5.0 * s;
                    for (row_pos, (actual_idx, item)) in notifications.iter().enumerate().skip(start).take(page_sz).enumerate() {
                        let ry = y + row_pos as f32 * (row_h + row_gap);
                        let dis_w = 24.0 * s;
                        let click_rect = ItemRect { x: pad, y: ry, w: inner_w - dis_w - 2.0 * s, h: row_h };
                        let dis_rect = ItemRect { x: pad + inner_w - dis_w, y: ry, w: dis_w, h: row_h };
                        let is_hov = hovered == Some(HomeAction::NotifClick(actual_idx));
                        self.draw_3d_glass_button(pixmap, pad, ry, inner_w, row_h, 11.0 * s, None, is_hov, hfx, s);
                        if let Some(dot) = circle(pad + 11.0 * s, ry + row_h * 0.5, 3.6 * s) {
                            let mut dp = Paint::default();
                            dp.anti_alias = true;
                            dp.set_color(if item.app_name.eq_ignore_ascii_case("Zalo") {
                                Color::from_rgba8(0x38, 0xbd, 0xf8, 0xff)
                            } else {
                                accent
                            });
                            pixmap.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                        }
                        let top_line = format!("[{}] {}", item.app_name, item.title);
                        self.draw_text_left(
                            pixmap,
                            &truncate_chars(&top_line, 34),
                            10.2 * s,
                            pad + 20.0 * s,
                            ry + row_h * 0.34,
                            text_main,
                        );
                        if !item.body.is_empty() {
                            self.draw_text_left(
                                pixmap,
                                &truncate_chars(item.body, 40),
                                9.0 * s,
                                pad + 20.0 * s,
                                ry + row_h * 0.72,
                                text_dim,
                            );
                        }
                        if !item.time_label.is_empty() {
                            self.draw_text_right(
                                pixmap,
                                item.time_label,
                                8.5 * s,
                                dis_rect.x - 4.0 * s,
                                ry + row_h * 0.34,
                                text_dim,
                            );
                        }
                        let dis_col = if hovered == Some(HomeAction::NotifDismiss(actual_idx)) {
                            accent
                        } else {
                            text_dim
                        };
                        self.draw_text_centered(pixmap, "x", 10.5 * s, dis_rect.x + dis_w * 0.5, ry + row_h * 0.5, dis_col);
                        targets.push(HomeHitTarget { action: HomeAction::NotifClick(actual_idx), rect: click_rect });
                        targets.push(HomeHitTarget { action: HomeAction::NotifDismiss(actual_idx), rect: dis_rect });
                    }
                }
            }
            HomeTab::Clipboard => {
                let hdr_txt = clip_feedback.unwrap_or("CAPTURES · DRAG OUT OR CLICK");
                self.draw_text_left(pixmap, hdr_txt, 8.8 * s, pad, y + 7.0 * s, if clip_feedback.is_some() { accent } else { text_dim });
                let ref_rect = ItemRect { x: w - pad - 56.0 * s, y: y - 3.0 * s, w: 56.0 * s, h: 20.0 * s };
                self.draw_pill_button_fx(pixmap, ref_rect, "Refresh", hovered == Some(HomeAction::ClipRefresh), false, accent, text_main, 9.2 * s, hfx, s);
                targets.push(HomeHitTarget { action: HomeAction::ClipRefresh, rect: ref_rect });
                y += 19.0 * s;

                let card_gap = 8.0 * s;
                let card_w = (inner_w - card_gap * 2.0) / 3.0;
                let card_h = 74.0 * s;
                if media_clips.is_empty() {
                    self.draw_text_centered(pixmap, "No screenshots or recordings yet", 10.5 * s, w * 0.5, y + card_h * 0.5, text_dim);
                } else {
                    for (idx, mc) in media_clips.iter().take(3).enumerate() {
                        let cx = pad + idx as f32 * (card_w + card_gap);
                        let rect = ItemRect { x: cx, y, w: card_w, h: card_h };
                        let is_hov = hovered == Some(HomeAction::ClipMedia(idx));
                        self.draw_3d_glass_button(pixmap, cx, y, card_w, card_h, 11.0 * s, None, is_hov, hfx, s);
                        if let Some(bytes) = mc.thumb_rgba {
                            if let Some(src) = PixmapRef::from_bytes(bytes, mc.thumb_w, mc.thumb_h) {
                                let pad_i = 4.0 * s;
                                let box_w = card_w - pad_i * 2.0;
                                let box_h = card_h - 20.0 * s;
                                let sc = (box_w / mc.thumb_w.max(1) as f32).min(box_h / mc.thumb_h.max(1) as f32);
                                let dw = mc.thumb_w as f32 * sc;
                                let dh = mc.thumb_h as f32 * sc;
                                let ix = cx + (card_w - dw) * 0.5;
                                let iy = y + pad_i + (box_h - dh) * 0.5;
                                let pp = PixmapPaint { opacity: 1.0, quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
                                let ts = Transform::from_scale(sc, sc).post_translate(ix, iy);
                                pixmap.draw_pixmap(0, 0, src, &pp, ts, None);
                            }
                        }
                        let bw = 26.0 * s;
                        let bh = 13.0 * s;
                        let bx = cx + card_w - bw - 5.0 * s;
                        let by = y + 5.0 * s;
                        if let Some(badge) = rounded_rect(bx, by, bw, bh, bh * 0.5) {
                            let mut bp = Paint::default();
                            bp.anti_alias = true;
                            bp.set_color(if mc.is_video {
                                Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8)
                            } else {
                                Color::from_rgba8(0x38, 0xbd, 0xf8, 0xe0)
                            });
                            pixmap.fill_path(&badge, &bp, FillRule::Winding, Transform::identity(), None);
                        }
                        self.draw_text_centered(
                            pixmap,
                            if mc.is_video { "VID" } else { "IMG" },
                            7.2 * s,
                            bx + bw * 0.5,
                            by + bh * 0.5,
                            Color::from_rgba8(0xff, 0xff, 0xff, 0xff),
                        );
                        self.draw_text_centered(pixmap, &truncate_chars(mc.name, 12), 8.6 * s, cx + card_w * 0.5, y + card_h - 8.5 * s, text_main);
                        targets.push(HomeHitTarget { action: HomeAction::ClipMedia(idx), rect });
                    }
                }
                y += card_h + 10.0 * s;

                let row_h = 25.0 * s;
                let row_gap = 5.0 * s;
                if clips.is_empty() {
                    self.draw_text_centered(pixmap, "Copy any text to see it here", 10.5 * s, w * 0.5, y + 18.0 * s, text_dim);
                } else {
                    for (idx, clip) in clips.iter().take(2).enumerate() {
                        let ry = y + idx as f32 * (row_h + row_gap);
                        let rect = ItemRect { x: pad, y: ry, w: inner_w, h: row_h };
                        let is_hov = hovered == Some(HomeAction::ClipCopy(idx));
                        self.draw_3d_glass_button(pixmap, pad, ry, inner_w, row_h, 11.0 * s, None, is_hov, hfx, s);
                        self.draw_text_left(pixmap, &truncate_chars(clip, 40), 10.5 * s, pad + 12.0 * s, ry + row_h * 0.5, text_main);
                        targets.push(HomeHitTarget { action: HomeAction::ClipCopy(idx), rect });
                    }
                }
            }
        }
        targets
    }

    /// Render the hidden-tray / background apps overflow popup (`310 × 340` logical px).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tray_popup(
        &self,
        pixmap: &mut Pixmap,
        apps: &[TrayAppView<'_>],
        scroll: usize,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
        hovered: Option<TrayAction>,
    ) -> Vec<TrayHitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 22.0 * s, s);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let pad = 16.0 * s;
        let inner_w = w - pad * 2.0;

        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let text_dim = if dark { Color::from_rgba8(0xe0, 0xde, 0xff, 0xc8) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8);
        let mut targets = Vec::with_capacity(apps.len() * 2 + 1);

        let hdr_y = 16.0 * s;
        let title = if apps.is_empty() {
            "Background Apps".to_string()
        } else {
            format!("Background Apps · {}", apps.len())
        };
        self.draw_text_left(pixmap, &title, 13.5 * s, pad, hdr_y + 13.0 * s, text_main);

        let ref_rect = ItemRect { x: w - pad - 60.0 * s, y: hdr_y, w: 60.0 * s, h: 26.0 * s };
        self.draw_pill_button_fx(pixmap, ref_rect, "Refresh", hovered == Some(TrayAction::Refresh), false, accent, text_main, 9.8 * s, 1.0, s);
        targets.push(TrayHitTarget { action: TrayAction::Refresh, rect: ref_rect });

        let y = hdr_y + 38.0 * s;
        if let Some(div) = rounded_rect(pad, y - 6.0 * s, inner_w, 1.0 * s, 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x2e));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }

        if apps.is_empty() {
            self.draw_text_centered(pixmap, "No hidden background apps", 11.2 * s, w * 0.5, y + 86.0 * s, text_dim);
            return targets;
        }

        let row_h = 44.0 * s;
        let gap = 7.0 * s;
        let page_sz = 5usize;
        let start = scroll.min(apps.len().saturating_sub(1));
        for (row_pos, (actual_idx, app)) in apps.iter().enumerate().skip(start).take(page_sz).enumerate() {
            let ry = y + row_pos as f32 * (row_h + gap);
            if ry + row_h > h - 18.0 * s {
                break;
            }
            let quit_w = 48.0 * s;
            let quit_h = 24.0 * s;
            let quit_rect = ItemRect {
                x: w - pad - quit_w - 8.0 * s,
                y: ry + (row_h - quit_h) * 0.5,
                w: quit_w,
                h: quit_h,
            };
            let open_rect = ItemRect {
                x: pad,
                y: ry,
                w: (quit_rect.x - pad - 6.0 * s).max(40.0 * s),
                h: row_h,
            };
            let is_open_hov = hovered == Some(TrayAction::OpenApp(actual_idx));
            let is_quit_hov = hovered == Some(TrayAction::QuitApp(actual_idx));
            self.draw_3d_glass_button(pixmap, pad, ry, inner_w, row_h, 14.0 * s, None, is_open_hov, 1.0, s);

            let icon_sz = 26.0 * s;
            self.draw_icon_or_badge(
                pixmap,
                app.name,
                app.icon_rgba,
                app.icon_w,
                app.icon_h,
                pad + 10.0 * s,
                ry + (row_h - icon_sz) * 0.5,
                icon_sz,
                12.0 * s,
                s,
            );
            let tx = pad + 44.0 * s;
            self.draw_text_left(pixmap, &truncate_chars(app.name, 16), 11.8 * s, tx, ry + row_h * 0.36, text_main);
            let sub = if app.proc_count > 1 {
                format!("{} procs · Right-click to quit", app.proc_count)
            } else {
                "Open · Right-click to quit".to_string()
            };
            self.draw_text_left(pixmap, &sub, 8.6 * s, tx, ry + row_h * 0.72, text_dim);

            self.draw_3d_glass_button(
                pixmap,
                quit_rect.x,
                quit_rect.y,
                quit_rect.w,
                quit_rect.h,
                quit_rect.h * 0.5,
                if is_quit_hov { Some(accent) } else { None },
                is_quit_hov,
                1.0,
                s,
            );
            self.draw_text_centered(
                pixmap,
                "Quit",
                9.5 * s,
                quit_rect.x + quit_rect.w * 0.5,
                quit_rect.y + quit_rect.h * 0.5,
                text_main,
            );

            targets.push(TrayHitTarget { action: TrayAction::QuitApp(actual_idx), rect: quit_rect });
            targets.push(TrayHitTarget { action: TrayAction::OpenApp(actual_idx), rect: open_rect });
        }

        if apps.len() > page_sz {
            let shown_end = (start + page_sz).min(apps.len());
            self.draw_text_centered(
                pixmap,
                &format!("Scroll for more ({}-{} / {})", start + 1, shown_end, apps.len()),
                8.6 * s,
                w * 0.5,
                h - 14.0 * s,
                text_dim,
            );
        }
        targets
    }

    /// Render the clickable telemetry Inspector popup (`340 × 334` logical px).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_inspector_popup(
        &self,
        pixmap: &mut Pixmap,
        title: &str,
        subtitle: &str,
        accent: Color,
        rows: &[InspectorRow<'_>],
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
    ) {
        let s = dpi_scale.clamp(1.0, 3.0);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 22.0 * s, s);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        let (px, py, rw, rh) = Self::pill_bounds(w, h, s);
        let pad = px + 14.0 * s;
        let inner_w = (rw - 28.0 * s).max(20.0);
        let bottom_limit = py + rh - 12.0 * s;
        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let text_dim = if dark { Color::from_rgba8(0xe0, 0xde, 0xff, 0xcc) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xcc) };

        let mut y = py + 16.0 * s;
        self.draw_text_left(pixmap, title, 14.5 * s, pad, y + 6.0 * s, text_main);
        if !subtitle.is_empty() {
            self.draw_text_left(pixmap, subtitle, 10.0 * s, pad, y + 23.0 * s, text_dim);
            y += 35.0 * s;
        } else {
            y += 24.0 * s;
        }

        if let Some(div) = rounded_rect(pad, y, inner_w, 1.0 * s, 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x32));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }
        y += 10.0 * s;

        if rows.is_empty() {
            self.draw_text_centered(pixmap, "Sampling data…", 11.5 * s, w * 0.5, y + 36.0 * s, text_dim);
            return;
        }

        let count = rows.len().clamp(1, 6);
        let gap = 6.0 * s;
        let avail_h = (bottom_limit - y).max(40.0 * s);
        let row_h = ((avail_h - gap * (count as f32 - 1.0)) / count as f32).clamp(24.0 * s, 34.0 * s);
        for (i, row) in rows.iter().take(6).enumerate() {
            let ry = y + i as f32 * (row_h + gap);
            if let Some(bg) = rounded_rect(pad, ry, inner_w, row_h, 12.0 * s) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x16));
                pixmap.fill_path(&bg, &p, FillRule::Winding, Transform::identity(), None);
            }
            self.draw_text_left(pixmap, &truncate_chars(row.name, 22), 11.5 * s, pad + 10.0 * s, ry + row_h * 0.38, text_main);
            self.draw_text_right(pixmap, row.value, 11.0 * s, w - pad - 10.0 * s, ry + row_h * 0.38, accent);
            let bw = inner_w - 20.0 * s;
            let bh = 3.5 * s;
            let bx = pad + 10.0 * s;
            let by = ry + row_h - 8.0 * s;
            if let Some(tr) = rounded_rect(bx, by, bw, bh, bh * 0.5) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x26));
                pixmap.fill_path(&tr, &p, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(fl) = rounded_rect(bx, by, (bw * row.frac.clamp(0.05, 1.0)).max(bh), bh, bh * 0.5) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(accent);
                pixmap.fill_path(&fl, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    /// Render the dedicated Liquid Glass Calendar popup (`320 × 346` logical px).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_calendar_popup(
        &self,
        pixmap: &mut Pixmap,
        view_year: i32,
        view_month: u32,
        today: (i32, u32, u32),
        hms: (u32, u32, u32),
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
        hovered: Option<CalendarAction>,
    ) -> Vec<CalendarHitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 22.0 * s, s);
        let w = pixmap.width() as f32;
        let pad = 18.0 * s;
        let inner_w = w - pad * 2.0;

        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let text_dim = if dark { Color::from_rgba8(0xd8, 0xd6, 0xf5, 0xb8) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xc0) };
        let text_muted = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0x4a) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0x48) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xf0);
        let mut targets = Vec::with_capacity(3);

        let clock_str = format!("{:02}:{:02}:{:02}", hms.0, hms.1, hms.2);
        let wd = day_of_week_mon0(today.0, today.1, today.2);
        let wd_name = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][wd as usize];
        let date_full = format!("{wd_name}, {:02} {} {}", today.2, month_name(today.1), today.0);

        self.draw_text_left(pixmap, &clock_str, 26.0 * s, pad, 30.0 * s, text_main);
        self.draw_text_left(pixmap, &date_full, 10.5 * s, pad, 52.0 * s, text_dim);

        if let Some(div) = rounded_rect(pad, 66.0 * s, inner_w, 1.0 * s, 0.5) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(0xff, 0xff, 0xff, 0x2e));
            pixmap.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }

        let nav_y = 76.0 * s;
        let nav_h = 28.0 * s;
        let title_str = format!("{} {view_year}", month_name(view_month));
        self.draw_text_left(pixmap, &title_str, 13.0 * s, pad, nav_y + nav_h * 0.5, text_main);

        let next_rect = ItemRect { x: w - pad - 28.0 * s, y: nav_y, w: 28.0 * s, h: nav_h };
        let prev_rect = ItemRect { x: next_rect.x - 34.0 * s, y: nav_y, w: 28.0 * s, h: nav_h };
        self.draw_pill_button(pixmap, prev_rect, "<", hovered == Some(CalendarAction::PrevMonth), false, accent, text_main, 12.0 * s);
        self.draw_pill_button(pixmap, next_rect, ">", hovered == Some(CalendarAction::NextMonth), false, accent, text_main, 12.0 * s);
        targets.push(CalendarHitTarget { action: CalendarAction::PrevMonth, rect: prev_rect });
        targets.push(CalendarHitTarget { action: CalendarAction::NextMonth, rect: next_rect });

        if (view_year, view_month) != (today.0, today.1) {
            let t_rect = ItemRect { x: prev_rect.x - 58.0 * s, y: nav_y, w: 52.0 * s, h: nav_h };
            self.draw_pill_button(pixmap, t_rect, "Today", hovered == Some(CalendarAction::GoToday), true, accent, text_main, 10.0 * s);
            targets.push(CalendarHitTarget { action: CalendarAction::GoToday, rect: t_rect });
        }

        let col_w = inner_w / 7.0;
        let hdr_y = 118.0 * s;
        for (i, dname) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
            let col = if i >= 5 { accent } else { text_dim };
            self.draw_text_centered(pixmap, dname, 10.5 * s, pad + (i as f32 + 0.5) * col_w, hdr_y, col);
        }

        let first_wd = day_of_week_mon0(view_year, view_month, 1) as i32;
        let cur_days = days_in_month(view_year, view_month) as i32;
        let (py, pm) = if view_month == 1 { (view_year - 1, 12) } else { (view_year, view_month - 1) };
        let prev_days = days_in_month(py, pm) as i32;

        let grid_y = 136.0 * s;
        let cell_h = 31.0 * s;
        for cell in 0..42i32 {
            let r = cell / 7;
            let c = cell % 7;
            let day_num = cell - first_wd + 1;
            let (disp, is_cur, is_today) = if day_num < 1 {
                (prev_days + day_num, false, false)
            } else if day_num > cur_days {
                (day_num - cur_days, false, false)
            } else {
                let td = view_year == today.0 && view_month == today.1 && day_num as u32 == today.2;
                (day_num, true, td)
            };

            let cx = pad + (c as f32 + 0.5) * col_w;
            let cy = grid_y + (r as f32 + 0.5) * cell_h;
            if is_today {
                if let Some(circ) = circle(cx, cy, 13.0 * s) {
                    let mut p = Paint::default();
                    p.anti_alias = true;
                    p.set_color(accent);
                    pixmap.fill_path(&circ, &p, FillRule::Winding, Transform::identity(), None);
                }
            }
            let col = if is_today {
                Color::from_rgba8(0xff, 0xff, 0xff, 0xff)
            } else if !is_cur {
                text_muted
            } else if c >= 5 {
                Color::from_rgba8(0xff, 0x9b, 0xc8, 0xf0)
            } else {
                text_main
            };
            self.draw_text_centered(pixmap, &disp.to_string(), 11.5 * s, cx, cy, col);
        }

        targets
    }

    /// Render the compact app right-click context menu (`Pin/Unpin to taskbar`, `Close window`).
    pub fn draw_context_menu(
        &self,
        pixmap: &mut Pixmap,
        is_pinned: bool,
        is_running: bool,
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
        hovered: Option<ContextAction>,
    ) -> Vec<ContextHitTarget> {
        let s = dpi_scale.clamp(1.0, 3.0);
        self.draw_glass_sheen(pixmap, dark, false, glass_opacity, 16.0 * s, s);
        let w = pixmap.width() as f32;
        let pad = 8.0 * s;
        let text_main = if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8);
        let mut targets = Vec::with_capacity(2);

        let pin_label = if is_pinned { "Unpin from taskbar" } else { "Pin to taskbar" };
        let pin_rect = ItemRect { x: pad, y: pad, w: w - pad * 2.0, h: 34.0 * s };
        self.draw_pill_button(pixmap, pin_rect, pin_label, hovered == Some(ContextAction::TogglePin), false, accent, text_main, 12.0 * s);
        targets.push(ContextHitTarget { action: ContextAction::TogglePin, rect: pin_rect });

        if is_running {
            let close_rect = ItemRect { x: pad, y: pad + 40.0 * s, w: w - pad * 2.0, h: 34.0 * s };
            self.draw_pill_button(pixmap, close_rect, "Close window", hovered == Some(ContextAction::CloseWindow), hovered == Some(ContextAction::CloseWindow), accent, text_main, 12.0 * s);
            targets.push(ContextHitTarget { action: ContextAction::CloseWindow, rect: close_rect });
        }
        targets
    }

    /// Render a single or multi-window live DWM preview strip (side-by-side cards).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_preview_strip(
        &self,
        pixmap: &mut Pixmap,
        cards: &[PreviewCardView<'_>],
        dark: bool,
        glass_opacity: u8,
        dpi_scale: f32,
        hovered_card: Option<usize>,
        hovered_close: Option<usize>,
    ) -> Vec<PreviewCardHit> {
        let s = dpi_scale.clamp(1.0, 3.0);
        let w = pixmap.width() as f32;
        let h = pixmap.height() as f32;
        // Paint flush to (0, 0, w, h) — Windows 11 DWMWCP_ROUND handles anti-aliased corners
        // and native 3D shadow with zero exposed rectangular outer box.
        let base_alpha = ((glass_opacity.clamp(5, 85) as f32 / 100.0) * 155.0 + 48.0).clamp(52.0, 200.0) as u8;
        pixmap.fill(if dark {
            Color::from_rgba8(0x14, 0x1a, 0x2c, base_alpha)
        } else {
            Color::from_rgba8(0xf6, 0xf9, 0xff, base_alpha)
        });
        if let Some(full) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h) {
            let rad = (w * 0.6).max(h * 0.8);
            for (cx, cy, c0, c1) in [
                (w * 0.14, h * 0.16, (0x7d, 0xd3, 0xfc), (0xa5, 0xf3, 0xfc)),
                (w * 0.88, h * 0.18, (0xf9, 0xa8, 0xd4), (0xc4, 0xb5, 0xfd)),
                (w * 0.22, h * 0.90, (0xf4, 0x72, 0xb6), (0xfd, 0xe6, 0x8a)),
                (w * 0.82, h * 0.88, (0x6e, 0xe7, 0xb7), (0x93, 0xc5, 0xfd)),
            ] {
                let pt = Point::from_xy(cx, cy);
                if let Some(rg) = RadialGradient::new(
                    pt,
                    pt,
                    rad,
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(c0.0, c0.1, c0.2, 0x28)),
                        GradientStop::new(0.5, Color::from_rgba8(c1.0, c1.1, c1.2, 0x12)),
                        GradientStop::new(1.0, Color::from_rgba8(c1.0, c1.1, c1.2, 0x00)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let mut pp = Paint::default();
                    pp.shader = rg;
                    pixmap.fill_rect(full, &pp, Transform::identity(), None);
                }
            }
            if let Some(grad) = LinearGradient::new(
                Point::from_xy(0.0, 0.0),
                Point::from_xy(0.0, h * 0.26),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x30)),
                    GradientStop::new(1.0, Color::from_rgba8(0xff, 0xff, 0xff, 0x00)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut hp = Paint::default();
                hp.shader = grad;
                pixmap.fill_rect(full, &hp, Transform::identity(), None);
            }
        }

        let text_main = if dark { Color::from_rgba8(0xee, 0xf4, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) };
        let accent = Color::from_rgba8(0xff, 0x5f, 0xa8, 0xe8);
        let n = cards.len();
        if n == 0 {
            return Vec::new();
        }

        let mut hits = Vec::with_capacity(n);
        if n == 1 {
            let c = &cards[0];
            let card_rect = ItemRect { x: 0.0, y: 0.0, w, h };
            let header_h = 28.0 * s;
            let icon_sz = 16.0 * s;
            self.draw_icon_or_badge(pixmap, c.title, c.icon_rgba, c.icon_w, c.icon_h, 12.0 * s, (header_h - icon_sz) * 0.5 + 2.0 * s, icon_sz, 9.5 * s, s);
            self.draw_text_left(pixmap, &truncate_chars(c.title, 24), 11.0 * s, 34.0 * s, header_h * 0.5 + 2.0 * s, text_main);

            let cw = 22.0 * s;
            let ch = 20.0 * s;
            let close_rect = ItemRect { x: w - cw - 10.0 * s, y: 5.0 * s, w: cw, h: ch };
            if let Some(cp) = rounded_rect(close_rect.x, close_rect.y, close_rect.w, close_rect.h, 8.0 * s) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(if hovered_close == Some(0) { accent } else { Color::from_rgba8(0xff, 0xff, 0xff, 0x24) });
                pixmap.fill_path(&cp, &p, FillRule::Winding, Transform::identity(), None);
            }
            self.draw_text_centered(pixmap, "x", 11.5 * s, close_rect.x + cw * 0.5, close_rect.y + ch * 0.5, text_main);
            let thumb_rect = ItemRect { x: 8.0 * s, y: 30.0 * s, w: (w - 16.0 * s).max(16.0), h: (h - 38.0 * s).max(16.0) };
            hits.push(PreviewCardHit { card_rect, close_rect, thumb_rect });
            return hits;
        }

        let outer = 8.0 * s;
        let gap = 8.0 * s;
        let card_w = ((w - outer * 2.0 - gap * (n as f32 - 1.0)) / n as f32).max(60.0 * s);
        let card_h = (h - outer * 2.0).max(60.0 * s);
        let header_h = 26.0 * s;
        let icon_sz = 14.0 * s;
        let max_chars = ((card_w / s - 62.0) / 6.2).clamp(8.0, 22.0) as usize;

        for (i, c) in cards.iter().enumerate() {
            let cx = outer + i as f32 * (card_w + gap);
            let cy = outer;
            let card_rect = ItemRect { x: cx, y: cy, w: card_w, h: card_h };
            let is_hov = hovered_card == Some(i);

            if let Some(bg) = rounded_rect(cx, cy, card_w, card_h, 11.0 * s) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(if is_hov {
                    Color::from_rgba8(0xff, 0xff, 0xff, 0x24)
                } else if c.is_active {
                    Color::from_rgba8(0x5a, 0x4f, 0xd8, 0x2c)
                } else {
                    Color::from_rgba8(0xff, 0xff, 0xff, 0x10)
                });
                pixmap.fill_path(&bg, &p, FillRule::Winding, Transform::identity(), None);

                let mut bp = Paint::default();
                bp.anti_alias = true;
                bp.set_color(if is_hov {
                    Color::from_rgba8(0xff, 0x7a, 0xc6, 0xdd)
                } else if c.is_active {
                    Color::from_rgba8(0xba, 0xe6, 0xfd, 0xaa)
                } else {
                    Color::from_rgba8(0xff, 0xff, 0xff, 0x2a)
                });
                let st = Stroke { width: (if is_hov || c.is_active { 1.25 } else { 0.9 }) * s, ..Stroke::default() };
                pixmap.stroke_path(&bg, &bp, &st, Transform::identity(), None);
            }

            self.draw_icon_or_badge(pixmap, c.title, c.icon_rgba, c.icon_w, c.icon_h, cx + 8.0 * s, cy + (header_h - icon_sz) * 0.5 + 1.0 * s, icon_sz, 8.5 * s, s);
            self.draw_text_left(pixmap, &truncate_chars(c.title, max_chars), 10.2 * s, cx + 26.0 * s, cy + header_h * 0.5 + 1.0 * s, text_main);

            let cw = 20.0 * s;
            let ch = 18.0 * s;
            let close_rect = ItemRect { x: cx + card_w - cw - 6.0 * s, y: cy + 5.0 * s, w: cw, h: ch };
            if let Some(cp) = rounded_rect(close_rect.x, close_rect.y, close_rect.w, close_rect.h, 7.0 * s) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(if hovered_close == Some(i) { accent } else { Color::from_rgba8(0xff, 0xff, 0xff, 0x24) });
                pixmap.fill_path(&cp, &p, FillRule::Winding, Transform::identity(), None);
            }
            self.draw_text_centered(pixmap, "x", 10.5 * s, close_rect.x + cw * 0.5, close_rect.y + ch * 0.5, text_main);

            let thumb_rect = ItemRect {
                x: cx + 6.0 * s,
                y: cy + header_h + 2.0 * s,
                w: (card_w - 12.0 * s).max(16.0),
                h: (card_h - header_h - 8.0 * s).max(16.0),
            };
            hits.push(PreviewCardHit { card_rect, close_rect, thumb_rect });
        }

        hits
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_wifi_icon(
        &self,
        pixmap: &mut Pixmap,
        cx: f32,
        cy: f32,
        size: f32,
        on: bool,
        signal_pct: u8,
        dark: bool,
    ) {
        let base_rgb = if dark { (0xff, 0xff, 0xff) } else { (0x1d, 0x1a, 0x4a) };
        let lit = Color::from_rgba8(base_rgb.0, base_rgb.1, base_rgb.2, 0xff);
        let dim = Color::from_rgba8(base_rgb.0, base_rgb.1, base_rgb.2, 0x46);
        let base_y = cy + size * 0.34;
        let stroke_w = (size * 0.115).max(1.2);
        let st = Stroke {
            width: stroke_w,
            line_cap: tiny_skia::LineCap::Round,
            ..Stroke::default()
        };

        let dot_col = if on && signal_pct > 0 { lit } else { dim };
        if let Some(d_sh) = circle(cx, base_y + 1.0, stroke_w * 0.92) {
            let mut ps = Paint::default();
            ps.anti_alias = true;
            ps.set_color(Color::from_rgba8(0x0b, 0x0f, 0x1e, 0x66));
            pixmap.fill_path(&d_sh, &ps, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(d) = circle(cx, base_y, stroke_w * 0.78) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.set_color(dot_col);
            pixmap.fill_path(&d, &p, FillRule::Winding, Transform::identity(), None);
        }

        let start = -std::f32::consts::FRAC_PI_4 * 3.0; // -135 deg
        let sweep = std::f32::consts::FRAC_PI_2; // +90 deg to -45 deg
        for (i, frac) in [0.33f32, 0.58, 0.84].iter().enumerate() {
            let threshold = match i {
                0 => 1u8,
                1 => 34u8,
                _ => 67u8,
            };
            let active = on && signal_pct >= threshold;
            if let Some(arc_sh) = arc_path(cx, base_y + 1.0, size * frac, start, sweep) {
                let mut ps = Paint::default();
                ps.anti_alias = true;
                ps.set_color(Color::from_rgba8(0x0b, 0x0f, 0x1e, 0x58));
                pixmap.stroke_path(&arc_sh, &ps, &st, Transform::identity(), None);
            }
            if let Some(arc) = arc_path(cx, base_y, size * frac, start, sweep) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(if active { lit } else { dim });
                pixmap.stroke_path(&arc, &p, &st, Transform::identity(), None);
            }
        }

        if !on {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - size * 0.42, cy - size * 0.36);
            pb.line_to(cx + size * 0.42, cy + size * 0.42);
            if let Some(slash) = pb.finish() {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff));
                pixmap.stroke_path(&slash, &p, &st, Transform::identity(), None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bt_icon(
        &self,
        pixmap: &mut Pixmap,
        cx: f32,
        cy: f32,
        size: f32,
        on: bool,
        connected: bool,
        dark: bool,
    ) {
        let stroke_w = (size * 0.115).max(1.2);
        let st = Stroke {
            width: stroke_w,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Stroke::default()
        };
        let col = if on {
            if dark {
                Color::from_rgba8(0x7c, 0xc4, 0xff, 0xff)
            } else {
                Color::from_rgba8(0x25, 0x63, 0xeb, 0xff)
            }
        } else if dark {
            Color::from_rgba8(0xff, 0xff, 0xff, 0x50)
        } else {
            Color::from_rgba8(0x1d, 0x1a, 0x4a, 0x50)
        };

        let rx = size * 0.30;
        let ry = size * 0.46;
        let mut pb = PathBuilder::new();
        pb.move_to(cx - rx * 0.9, cy - ry * 0.45);
        pb.line_to(cx + rx, cy + ry * 0.45);
        pb.line_to(cx, cy + ry);
        pb.line_to(cx, cy - ry);
        pb.line_to(cx + rx, cy - ry * 0.45);
        pb.line_to(cx - rx * 0.9, cy + ry * 0.45);
        if let Some(rune_sh) = {
            let mut pb_s = PathBuilder::new();
            pb_s.move_to(cx - rx * 0.9, cy - ry * 0.45 + 1.0);
            pb_s.line_to(cx + rx, cy + ry * 0.45 + 1.0);
            pb_s.line_to(cx, cy + ry + 1.0);
            pb_s.line_to(cx, cy - ry + 1.0);
            pb_s.line_to(cx + rx, cy - ry * 0.45 + 1.0);
            pb_s.line_to(cx - rx * 0.9, cy + ry * 0.45 + 1.0);
            pb_s.finish()
        } {
            let mut ps = Paint::default();
            ps.anti_alias = true;
            ps.set_color(Color::from_rgba8(0x0b, 0x0f, 0x1e, 0x5c));
            pixmap.stroke_path(&rune_sh, &ps, &st, Transform::identity(), None);
        }
        if let Some(rune) = pb.finish() {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.set_color(col);
            pixmap.stroke_path(&rune, &p, &st, Transform::identity(), None);
        }

        if on && connected {
            if let Some(dot) = circle(cx + rx * 1.15, cy + ry * 0.72, (size * 0.14).max(2.0)) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(Color::from_rgba8(0x4a, 0xde, 0x80, 0xff));
                pixmap.fill_path(&dot, &p, FillRule::Winding, Transform::identity(), None);
            }
        } else if !on {
            let mut spb = PathBuilder::new();
            spb.move_to(cx - size * 0.42, cy - size * 0.36);
            spb.line_to(cx + size * 0.42, cy + size * 0.42);
            if let Some(slash) = spb.finish() {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff));
                pixmap.stroke_path(&slash, &p, &st, Transform::identity(), None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_battery_icon(
        &self,
        pixmap: &mut Pixmap,
        cx: f32,
        cy: f32,
        bw: f32,
        bh: f32,
        pct: u8,
        charging: bool,
        dark: bool,
    ) {
        let bx = cx - bw * 0.5 - 1.0;
        let by = cy - bh * 0.5;
        let stroke_col = if charging {
            Color::from_rgba8(0xbb, 0xf7, 0xd0, 0xee)
        } else if dark {
            Color::from_rgba8(0xee, 0xf4, 0xff, 0xd8)
        } else {
            Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xcc)
        };
        if let Some(shell) = rounded_rect(bx, by, bw, bh, bh * 0.28) {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(stroke_col);
            let st = Stroke { width: 1.25, ..Stroke::default() };
            pixmap.stroke_path(&shell, &sp, &st, Transform::identity(), None);
        }
        // Positive terminal nub
        if let Some(nub) = rounded_rect(bx + bw + 1.2, cy - bh * 0.22, 2.2, bh * 0.44, 1.0) {
            let mut np = Paint::default();
            np.anti_alias = true;
            np.set_color(stroke_col);
            pixmap.fill_path(&nub, &np, FillRule::Winding, Transform::identity(), None);
        }
        let frac = (pct.min(100) as f32 / 100.0).clamp(0.06, 1.0);
        let pad = 2.0;
        let fw = ((bw - pad * 2.0) * frac).max(2.0);
        let fill_col = if charging {
            Color::from_rgba8(0x22, 0xc5, 0x5e, 0xff)
        } else if pct <= 20 {
            Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff)
        } else if pct <= 40 {
            Color::from_rgba8(0xf5, 0xb8, 0x2e, 0xff)
        } else {
            Color::from_rgba8(0xe2, 0xec, 0xff, 0xf5)
        };
        if let Some(fill) = rounded_rect(bx + pad, by + pad, fw, (bh - pad * 2.0).max(2.0), 1.6) {
            let mut fp = Paint::default();
            fp.anti_alias = true;
            fp.set_color(fill_col);
            pixmap.fill_path(&fill, &fp, FillRule::Winding, Transform::identity(), None);
        }
        if charging {
            // Crisp vector lightning bolt overlay when plugged in / charging.
            let lx = bx + bw * 0.5;
            let ly = cy;
            let bh_s = bh * 0.72;
            let bw_s = bh_s * 0.62;
            let mut pb = PathBuilder::new();
            pb.move_to(lx + bw_s * 0.14, ly - bh_s * 0.62);
            pb.line_to(lx - bw_s * 0.42, ly + bh_s * 0.06);
            pb.line_to(lx + bw_s * 0.02, ly + bh_s * 0.06);
            pb.line_to(lx - bw_s * 0.14, ly + bh_s * 0.62);
            pb.line_to(lx + bw_s * 0.42, ly - bh_s * 0.06);
            pb.line_to(lx - bw_s * 0.02, ly - bh_s * 0.06);
            pb.close();
            if let Some(bolt) = pb.finish() {
                let mut op = Paint::default();
                op.anti_alias = true;
                op.set_color(Color::from_rgba8(0x0b, 0x0f, 0x1e, 0xe8));
                let st = Stroke {
                    width: 1.5,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&bolt, &op, &st, Transform::identity(), None);
                let mut bp = Paint::default();
                bp.anti_alias = true;
                bp.set_color(Color::from_rgba8(0xfe, 0xf0, 0x8a, 0xff));
                pixmap.fill_path(&bolt, &bp, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_button(
        &self,
        pixmap: &mut Pixmap,
        rect: ItemRect,
        label: &str,
        hovered: bool,
        primary: bool,
        accent: Color,
        text_color: Color,
        font_sz: f32,
    ) {
        let s = (font_sz / 10.5).clamp(1.0, 2.5);
        self.draw_pill_button_fx(pixmap, rect, label, hovered, primary, accent, text_color, font_sz, 1.0, s);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_button_fx(
        &self,
        pixmap: &mut Pixmap,
        rect: ItemRect,
        label: &str,
        hovered: bool,
        primary: bool,
        accent: Color,
        text_color: Color,
        font_sz: f32,
        hover_anim: f32,
        s: f32,
    ) {
        let fx = if hovered { hover_anim.clamp(0.0, 1.25) } else { 0.0 };
        let tint = if primary { Some(accent) } else { None };
        self.draw_3d_glass_button(
            pixmap,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.h * 0.5,
            tint,
            hovered,
            hover_anim,
            s,
        );
        let scale_f = 1.0 + 0.04 * fx;
        let dy = -0.6 * s * fx;
        self.draw_text_centered(
            pixmap,
            label,
            font_sz * scale_f,
            rect.x + rect.w * 0.5,
            rect.y + rect.h * 0.5 + dy,
            text_color,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon_or_badge(
        &self,
        pixmap: &mut Pixmap,
        title: &str,
        icon_rgba: Option<&[u8]>,
        icon_w: u32,
        icon_h: u32,
        ix: f32,
        iy: f32,
        size: f32,
        font_sz: f32,
        s: f32,
    ) {
        if let Some(bytes) = icon_rgba {
            if let Some(src) = PixmapRef::from_bytes(bytes, icon_w, icon_h) {
                let sx = size / icon_w as f32;
                let sy = size / icon_h as f32;
                let paint = PixmapPaint {
                    opacity: 1.0,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                };
                let ts = Transform::from_scale(sx, sy).post_translate(ix, iy);
                pixmap.draw_pixmap(0, 0, src, &paint, ts, None);
                return;
            }
        }
        if let Some(badge) = rounded_rect(ix, iy, size, size, 8.0 * s) {
            let mut p = Paint::default();
            p.anti_alias = true;
            p.set_color(Color::from_rgba8(0x8f, 0x8d, 0xf7, 0xd8));
            pixmap.fill_path(&badge, &p, FillRule::Winding, Transform::identity(), None);
        }
        let ch = title.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
        self.draw_text_centered(pixmap, &ch, font_sz, ix + size * 0.5, iy + size * 0.5, Color::from_rgba8(0xff, 0xff, 0xff, 0xff));
    }

    fn draw_start_glyph(&self, pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, s: f32, dark: bool) {
        let gap = 2.0 * s;
        let cell = (size - gap) * 0.5;
        let x0 = cx - size * 0.5;
        let y0 = cy - size * 0.5;
        let colors = [
            if dark { Color::from_rgba8(0xff, 0x5f, 0xa8, 0xff) } else { Color::from_rgba8(0x5a, 0x4f, 0xd8, 0xff) },
            Color::from_rgba8(0xd8, 0xd4, 0xff, 0xff),
            Color::from_rgba8(0x8f, 0x8d, 0xf7, 0xff),
            if dark { Color::from_rgba8(0xff, 0xff, 0xff, 0xff) } else { Color::from_rgba8(0x1d, 0x1a, 0x4a, 0xff) },
        ];
        for (i, (ox, oy)) in [(0.0, 0.0), (cell + gap, 0.0), (0.0, cell + gap), (cell + gap, cell + gap)].iter().enumerate() {
            if let Some(sq) = rounded_rect(x0 + ox, y0 + oy, cell, cell, 2.5 * s) {
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color(colors[i]);
                pixmap.fill_path(&sq, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    fn draw_text_centered(&self, pixmap: &mut Pixmap, text: &str, px_size: f32, center_x: f32, center_y: f32, color: Color) {
        let Some(font) = self.font.as_ref() else { return; };
        let total_w: f32 = text.chars().map(|ch| font.metrics(ch, px_size).advance_width).sum();
        self.draw_text_with_font(pixmap, font, text, px_size, center_x - total_w * 0.5, center_y, color);
    }

    fn draw_text_right(&self, pixmap: &mut Pixmap, text: &str, px_size: f32, end_x: f32, center_y: f32, color: Color) {
        let Some(font) = self.font.as_ref() else { return; };
        let total_w: f32 = text.chars().map(|ch| font.metrics(ch, px_size).advance_width).sum();
        self.draw_text_with_font(pixmap, font, text, px_size, end_x - total_w, center_y, color);
    }

    fn draw_text_left(&self, pixmap: &mut Pixmap, text: &str, px_size: f32, start_x: f32, center_y: f32, color: Color) {
        let Some(font) = self.font.as_ref() else { return; };
        self.draw_text_with_font(pixmap, font, text, px_size, start_x, center_y, color);
    }

    fn draw_text_with_font(&self, pixmap: &mut Pixmap, font: &fontdue::Font, text: &str, px_size: f32, mut cursor_x: f32, center_y: f32, color: Color) {
        let mut glyphs = Vec::with_capacity(text.len());
        let mut max_h = 0.0_f32;
        for ch in text.chars() {
            let (metrics, bitmap) = font.rasterize(ch, px_size);
            if metrics.height as f32 > max_h {
                max_h = metrics.height as f32;
            }
            glyphs.push((metrics, bitmap));
        }

        let pw = pixmap.width() as i32;
        let ph = pixmap.height() as i32;
        let data = pixmap.data_mut();
        let (cr, cg, cb, ca) = (color.red(), color.green(), color.blue(), color.alpha());
        let luma = 0.299 * cr + 0.587 * cg + 0.114 * cb;
        let use_shadow = luma > 0.45 && ca > 0.4;
        let baseline_y = center_y + max_h * 0.36;
        // Embossed dark-slate 3D halo so pearl-white & ice-sky text pop over white & dark pages.
        const HR: f32 = 0x12 as f32 / 255.0;
        const HG: f32 = 0x18 as f32 / 255.0;
        const HB: f32 = 0x2b as f32 / 255.0;
        const HALO_TAPS: [(i32, i32, f32); 5] = [
            (-1, 0, 0.42),
            (1, 0, 0.42),
            (0, -1, 0.42),
            (0, 1, 0.42),
            (0, 2, 0.56),
        ];

        for (metrics, bitmap) in glyphs {
            let gx = (cursor_x + metrics.xmin as f32).round() as i32;
            let gy = (baseline_y - metrics.height as f32 - metrics.ymin as f32).round() as i32;
            if use_shadow {
                for &(ox, oy, weight) in &HALO_TAPS {
                    for row in 0..metrics.height {
                        let dy = gy + row as i32 + oy;
                        if dy < 0 || dy >= ph { continue; }
                        for col in 0..metrics.width {
                            let dx = gx + col as i32 + ox;
                            if dx < 0 || dx >= pw { continue; }
                            let cov = bitmap[row * metrics.width + col] as f32 / 255.0;
                            if cov <= 0.08 { continue; }
                            let sa = cov * weight;
                            let idx = ((dy * pw + dx) * 4) as usize;
                            let inv = 1.0 - sa;
                            let dr = data[idx] as f32 / 255.0;
                            let dg = data[idx + 1] as f32 / 255.0;
                            let db = data[idx + 2] as f32 / 255.0;
                            let da = data[idx + 3] as f32 / 255.0;
                            data[idx] = ((HR * sa + dr * inv).clamp(0.0, 1.0) * 255.0) as u8;
                            data[idx + 1] = ((HG * sa + dg * inv).clamp(0.0, 1.0) * 255.0) as u8;
                            data[idx + 2] = ((HB * sa + db * inv).clamp(0.0, 1.0) * 255.0) as u8;
                            data[idx + 3] = ((sa + da * inv).clamp(0.0, 1.0) * 255.0) as u8;
                        }
                    }
                }
            }
            for row in 0..metrics.height {
                let dy = gy + row as i32;
                if dy < 0 || dy >= ph { continue; }
                for col in 0..metrics.width {
                    let dx = gx + col as i32;
                    if dx < 0 || dx >= pw { continue; }
                    let cov = bitmap[row * metrics.width + col] as f32 / 255.0;
                    if cov <= 0.01 { continue; }
                    let sa = cov * ca;
                    let idx = ((dy * pw + dx) * 4) as usize;
                    let inv = 1.0 - sa;
                    let dr = data[idx] as f32 / 255.0;
                    let dg = data[idx + 1] as f32 / 255.0;
                    let db = data[idx + 2] as f32 / 255.0;
                    let da = data[idx + 3] as f32 / 255.0;
                    data[idx] = ((cr * sa + dr * inv).clamp(0.0, 1.0) * 255.0) as u8;
                    data[idx + 1] = ((cg * sa + dg * inv).clamp(0.0, 1.0) * 255.0) as u8;
                    data[idx + 2] = ((cb * sa + db * inv).clamp(0.0, 1.0) * 255.0) as u8;
                    data[idx + 3] = ((sa + da * inv).clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
            cursor_x += metrics.advance_width;
        }
    }
}

fn arc_path(cx: f32, cy: f32, r: f32, start_rad: f32, sweep_rad: f32) -> Option<Path> {
    let steps = 48usize;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let a = start_rad + sweep_rad * (i as f32 / steps as f32);
        let x = cx + a.cos() * r;
        let y = cy + a.sin() * r;
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.finish()
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(y) { 29 } else { 28 },
        _ => 30,
    }
}

/// Sakamoto's algorithm returning 0 = Monday .. 6 = Sunday.
fn day_of_week_mon0(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut yy = y;
    if m < 3 {
        yy -= 1;
    }
    let sun0 = (yy + yy / 4 - yy / 100 + yy / 400 + T[(m.clamp(1, 12) - 1) as usize] + d as i32)
        .rem_euclid(7);
    ((sun0 + 6) % 7) as u32
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() { format!("{head}…") } else { head }
}

fn circle(cx: f32, cy: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy, r);
    pb.finish()
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    // Exact circular arc approximation using cubic Bezier control factor.
    const K: f32 = 0.552_284_75;
    let c = r * K;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
    pb.close();
    pb.finish()
}

fn load_font(paths: &[&str]) -> Option<fontdue::Font> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                return Some(font);
            }
        }
    }
    None
}
