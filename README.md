# sakuga-bar

A lightweight, native **Windows 10/11 (x64)** floating **3D Liquid Glass** taskbar written in **Rust**, featuring anime-style *sakuga* vector VFX adapted from [`finktheartist/sakuga-vfx`](https://github.com/finktheartist/sakuga-vfx) (MIT).

Single ~1.5 MB portable executable. No Electron, no WebView2, no admin rights required.

## Screenshots

![sakuga-bar floating 3D Liquid Glass taskbar](docs/screenshots/floating-bar.png)
*Floating 3D Liquid Glass islands with live hardware telemetry (`CPU`, `RAM`, `GPU`, `Disk`, `Thermal`), pinned apps, and status tray.*

<p align="center">
  <img src="docs/screenshots/calendar-popup.png" width="380" alt="sakuga-bar standalone Calendar popup" />
</p>
<p align="center"><em>Standalone interactive month calendar popup with frosted glass bevel.</em></p>

## Highlights
- **Low RAM & Zero-Idle-GPU Design:** Pure Win32 per-pixel layered windows (`UpdateLayeredWindow`) + `tiny-skia` + `fontdue` (~30 MB private RAM at idle). All hardware polling runs on a pausable background worker thread that sleeps when the bar is auto-hidden.
- **3D Optical Liquid Glass:** Multi-layer soft ambient drop shadow, nested frosted inner bevel strokes, directional rim glints, and live-adjustable transparency (`5%–85%`).
- **Sakuga Vector VFX:**
  - Click app icons / panel buttons: spring pop, spiked impact burst, cel-shaded smoke puffs, and katakana SFX (`ドン!`, `バシ!`, `カチッ`).
  - Switch apps: 3-ghost *Shunpo* dash trail.
  - Lazy click-through overlay allocated only while an effect plays and freed immediately after.
- **Smart Auto-Hide & Fullscreen Game Suppression:** Stays visible on the desktop, smoothly hides when apps reach the bottom edge (wakes on bottom-edge hover), and stays completely suppressed during fullscreen games (`Alt+Enter` / `F11` / D3D fullscreen).
- **Live Window Previews & Preserved Window State:** Hover any running app icon to preview its live GPU `DwmThumbnail` (with quick-close `X`), and click to focus without un-maximizing or shrinking snapped windows.
- **Custom Start Menu:** Solo `Win` key hook (`Win+<key>` combos stay native), fast fuzzy search with Vietnamese diacritic folding, and IME-detached input so keystrokes never spawn a floating composition box at `(0, 0)`.
- **Expandable Home Panel:**
  - Unified **Media & Volume** card with smooth drag slider (`SetCapture`, bloom glow, live `%` badge).
  - **Quick Settings:** Wi-Fi (active `WlanScan` discovery, locale-independent parser, scroll, connect/disconnect), Bluetooth radio & paired devices, Glass opacity slider/presets, and `VFX` toggle.
  - **Notifications:** Read-only Windows toast notification center (`wpndatabase.db` snapshot via `winsqlite3.dll`, zero locking) with paging, scroll, click-to-focus, dismiss, and clear.
  - **Clipboard:** Recent text clips plus screenshot/recording thumbnails with drag-out (`DoDragDrop`) and dual `CF_DIB` + `CF_HDROP` PNG copy.
  - **Bar Settings (`Settings >`):** Toggle any island (`CPU`, `RAM`, `GPU`, `Disk`, `Thermal`, `Active Pill`, `Battery`, `Auto-Hide`) live, open Windows Date & Time sync, and toggle **Start with Windows**.
- **Real-Time Hardware Telemetry (No Admin):**
  - `CPU %`, `RAM %` (`PrivateUsage`), `GPU 3D %`, `Disk C:` free space, and per-process inspectors.
  - **Thermal (`CPU` / `SSD` / `NVIDIA GPU`):** Passive ACPI thermal zone + NVMe SSD `IOCTL` on the bar (Optimus-safe, zero dGPU wakeup). One-shot `nvml.dll` reads NVIDIA GPU temp/power/VRAM **only** while the `Thermal Sensors` Inspector is open.
- **Dedicated Calendar Popup & Watchdog Guard:** Click the clock for a standalone interactive month calendar. When running without `--try`, a tiny `--guard` process restores the default Windows taskbar automatically if the main bar exits or crashes.

## Quick Start
Download `sakuga-bar-windows-x64.exe` from Releases (or build locally), then:

```powershell
# Safe preview alongside the Windows taskbar (recommended first)
.\sakuga-bar.exe --try

# Replace the Windows taskbar (press Win -> Quit Bar to exit and restore)
.\sakuga-bar.exe

# Manually restore the default Windows taskbar at any time
.\sakuga-bar.exe --restore
```

### Start with Windows / Uninstall
- Open the center pill (or tray icons) → **`Settings >`** → toggle **`Start with Windows`**.
- This copies the executable to `%LOCALAPPDATA%\SakugaBar\sakuga-bar.exe` and registers `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\SakugaBar` (per-user, no admin required).
- To uninstall cleanly: turn off **`Start with Windows`**, click **`Quit Bar`** in the Start menu, and delete `%LOCALAPPDATA%\SakugaBar\`.

## Configuration
Settings are saved automatically to `%LOCALAPPDATA%\SakugaBar\config.toml`. See [`config.example.toml`](config.example.toml) for all available keys.

## Build from Source
Requires Rust (`stable` MSVC toolchain) on Windows 10/11:

```powershell
cargo test --workspace
cargo build --release
```

The optimized binary is written to `target\release\sakuga-bar.exe`.

## License
MIT — see [`LICENSE`](LICENSE). Vector SFX paths, palettes, and easing concepts are adapted from [`finktheartist/sakuga-vfx`](https://github.com/finktheartist/sakuga-vfx) (MIT).
