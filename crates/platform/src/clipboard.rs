//! Lightweight Win32 clipboard (text + image capture persistence + `CF_HDROP` file copy),
//! recent screenshot/screen-recording scanner with hardware shell thumbnails (`IShellItemImageFactory`),
//! and native OLE `DoDragDrop` file drag-out support.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Foundation::{HWND, SIZE, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

use crate::window::to_wide;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const MAX_CLIP_CHARS: usize = 240;

#[derive(Debug, Clone)]
pub struct MediaClip {
    pub path: String,
    pub name: String,
    pub is_video: bool,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub thumb_rgba: Option<Vec<u8>>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_IUNKNOWN: Guid = Guid {
    data1: 0x0000_0000,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_IDROP_SOURCE: Guid = Guid {
    data1: 0x0000_0121,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_IDATA_OBJECT: Guid = Guid {
    data1: 0x0000_010E,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_ISHELL_ITEM_IMAGE_FACTORY: Guid = Guid {
    data1: 0xBCC1_8B79,
    data2: 0xBA16,
    data3: 0x442F,
    data4: [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B],
};
const IID_ISHELL_FOLDER: Guid = Guid {
    data1: 0x0002_14E6,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

/// Initialize OLE on the UI thread (required for native `DoDragDrop`).
pub fn init_ole() {
    type OleInitializeFn = unsafe extern "system" fn(*mut c_void) -> i32;
    unsafe {
        let ole = LoadLibraryW(to_wide("ole32.dll").as_ptr());
        if !ole.is_null() {
            if let Some(p) = GetProcAddress(ole, b"OleInitialize\0".as_ptr()) {
                let f: OleInitializeFn = std::mem::transmute(p);
                let _ = f(null_mut());
            }
        }
    }
}

/// Monotonic OS sequence number — returns cheaply without opening the clipboard.
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Read current clipboard Unicode text (trimmed, capped to 240 chars).
pub fn read_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let result = (|| {
            let h = GetClipboardData(CF_UNICODETEXT);
            if h.is_null() {
                return None;
            }
            let ptr = GlobalLock(h) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 2048 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            GlobalUnlock(h);
            let clean = s.replace(['\r', '\n'], " ");
            let trimmed = clean.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.chars().take(MAX_CLIP_CHARS).collect())
            }
        })();
        CloseClipboard();
        result
    }
}

/// Write Unicode text back to the clipboard.
pub fn write_clipboard_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(hmem) as *mut u16;
        if dst.is_null() {
            CloseClipboard();
            return false;
        }
        copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        GlobalUnlock(hmem);
        let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
        CloseClipboard();
        ok
    }
}

fn clips_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("SakugaBar").join("clips"))
}

/// Remove legacy `.bmp` files created by earlier versions of `sakuga-bar`.
pub fn cleanup_legacy_bmp_clips() {
    let Some(dir) = clips_dir() else { return };
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("bmp") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

fn has_recent_screenshot_file(max_age: Duration) -> bool {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return false;
    };
    let h = PathBuf::from(home);
    let dirs = [
        h.join("Pictures").join("Screenshots"),
        h.join("OneDrive").join("Pictures").join("Screenshots"),
    ];
    let now = SystemTime::now();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(ext) = p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()) else {
                continue;
            };
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(mtime) = meta.modified() else { continue };
            if let Ok(age) = now.duration_since(mtime) {
                if age <= max_age {
                    return true;
                }
            }
        }
    }
    false
}

/// If the clipboard currently holds a standalone image (`CF_DIB`, not accompanied by
/// `CF_HDROP` or a brand-new Snipping Tool file), encode it as a compressed `.png`
/// in `%LOCALAPPDATA%\SakugaBar\clips\Clip_HHMMSS.png` and return its path.
pub fn save_clipboard_image_if_any(seq: u32) -> Option<String> {
    // Skip if clipboard already carries files (e.g. clicking a capture card) or
    // if Windows Snipping Tool just saved a native PNG within the last 4 seconds.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) } != 0 {
        return None;
    }
    if has_recent_screenshot_file(Duration::from_secs(4)) {
        return None;
    }

    let dir = clips_dir()?;

    type GlobalSizeFn = unsafe extern "system" fn(*mut c_void) -> usize;
    let saved = unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let res = (|| -> Option<Vec<u8>> {
            let h = GetClipboardData(CF_DIB);
            if h.is_null() {
                return None;
            }
            let k32 = LoadLibraryW(to_wide("kernel32.dll").as_ptr());
            if k32.is_null() {
                return None;
            }
            let p_sz = GetProcAddress(k32, b"GlobalSize\0".as_ptr())?;
            let global_size: GlobalSizeFn = std::mem::transmute(p_sz);
            let dib_size = global_size(h);
            if dib_size < std::mem::size_of::<BITMAPINFOHEADER>() || dib_size > 48 * 1024 * 1024 {
                return None;
            }
            let ptr = GlobalLock(h) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let dib = std::slice::from_raw_parts(ptr, dib_size).to_vec();
            GlobalUnlock(h);
            Some(dib)
        })();
        CloseClipboard();
        res
    }?;

    let (w, h, rgba) = dib_to_rgba(&saved)?;
    let png_bytes = encode_rgba_png(w, h, &rgba)?;

    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    let mut out_path = dir.join(format!("Clip_{:02}{:02}{:02}.png", st.wHour, st.wMinute, st.wSecond));
    if out_path.exists() {
        out_path = dir.join(format!("Clip_{:02}{:02}{:02}_{seq}.png", st.wHour, st.wMinute, st.wSecond));
    }

    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(&out_path, png_bytes).ok()?;

    // Keep at most 10 cached clipboard images so disk stays clean.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<(SystemTime, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let m = e.metadata().ok()?.modified().ok()?;
                Some((m, p))
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old) in files.into_iter().skip(10) {
            let _ = std::fs::remove_file(old);
        }
    }

    Some(out_path.to_string_lossy().into_owned())
}

fn dib_to_rgba(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let bih = unsafe { &*(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let header_sz = bih.biSize as usize;
    if header_sz < 40 || header_sz > dib.len() {
        return None;
    }
    let width = bih.biWidth;
    let height_raw = bih.biHeight;
    if width <= 0 || height_raw == 0 {
        return None;
    }
    let w = width as u32;
    let top_down = height_raw < 0;
    let h = height_raw.unsigned_abs();
    if w > 8192 || h > 8192 {
        return None;
    }

    let bpp = bih.biBitCount;
    let comp = bih.biCompression;
    if bpp != 24 && bpp != 32 {
        return None;
    }
    if comp != BI_RGB && comp != 3 {
        return None;
    }

    let colors = if bih.biClrUsed > 0 {
        bih.biClrUsed as usize
    } else if comp == 3 && header_sz == 40 {
        3usize
    } else {
        0usize
    };
    let pixel_off = header_sz + colors * 4;
    if pixel_off >= dib.len() {
        return None;
    }
    let src = &dib[pixel_off..];

    let row_bytes = ((w as usize * bpp as usize + 31) / 32) * 4;
    if src.len() < row_bytes * h as usize {
        return None;
    }

    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut any_alpha = false;

    for y in 0..h as usize {
        let src_y = if top_down { y } else { h as usize - 1 - y };
        let src_row = &src[src_y * row_bytes..];
        let dst_row = &mut rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
        if bpp == 32 {
            for x in 0..w as usize {
                let b = src_row[x * 4];
                let g = src_row[x * 4 + 1];
                let r = src_row[x * 4 + 2];
                let a = src_row[x * 4 + 3];
                if a != 0 {
                    any_alpha = true;
                }
                dst_row[x * 4] = r;
                dst_row[x * 4 + 1] = g;
                dst_row[x * 4 + 2] = b;
                dst_row[x * 4 + 3] = a;
            }
        } else {
            for x in 0..w as usize {
                let b = src_row[x * 3];
                let g = src_row[x * 3 + 1];
                let r = src_row[x * 3 + 2];
                dst_row[x * 4] = r;
                dst_row[x * 4 + 1] = g;
                dst_row[x * 4 + 2] = b;
                dst_row[x * 4 + 3] = 255;
            }
            any_alpha = true;
        }
    }

    if bpp == 32 && !any_alpha {
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }

    Some((w, h, rgba))
}

fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn decode_png_to_dib(path: &str) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_len = reader.output_buffer_size();
    if buf_len > 64 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; buf_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let pixels = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }

    // Build standard bottom-up 24-bit BI_RGB DIB for maximum Ctrl+V compatibility.
    let stride = ((w * 3 + 3) / 4) * 4;
    let img_bytes = stride * h;
    let header_sz = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut dib = vec![0u8; header_sz + img_bytes];
    let bih = BITMAPINFOHEADER {
        biSize: header_sz as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB,
        biSizeImage: img_bytes as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    unsafe {
        copy_nonoverlapping(&bih as *const _ as *const u8, dib.as_mut_ptr(), header_sz);
    }

    let bpp = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Indexed => return None,
    };

    for y in 0..h {
        let src_row = &pixels[y * w * bpp..(y + 1) * w * bpp];
        let dst_y = h - 1 - y;
        let dst_row = &mut dib[header_sz + dst_y * stride..header_sz + (dst_y + 1) * stride];
        for x in 0..w {
            let (r, g, b) = match bpp {
                3 | 4 => (src_row[x * bpp], src_row[x * bpp + 1], src_row[x * bpp + 2]),
                1 | 2 => {
                    let v = src_row[x * bpp];
                    (v, v, v)
                }
                _ => (0, 0, 0),
            };
            dst_row[x * 3] = b;
            dst_row[x * 3 + 1] = g;
            dst_row[x * 3 + 2] = r;
        }
    }

    Some(dib)
}

/// Write a media capture to the Windows clipboard:
/// - Images: both `CF_DIB` (pastes inline in chat/web apps) and `CF_HDROP` (pastes the `.png` file in Explorer).
/// - Videos: `CF_HDROP`.
pub fn write_clipboard_media(path: &str, is_video: bool) -> bool {
    let dib_opt = if !is_video && path.to_ascii_lowercase().ends_with(".png") {
        decode_png_to_dib(path)
    } else {
        None
    };

    // DROPFILES struct = 20 bytes: pFiles=20, pt=(0,0), fNC=0, fWide=1
    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(&20u32.to_le_bytes());
    header[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide = TRUE

    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);
    wide.push(0); // double null terminator

    let drop_byte_len = header.len() + wide.len() * 2;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();

        let mut ok_any = false;
        if let Some(dib) = dib_opt {
            let h_dib = GlobalAlloc(GMEM_MOVEABLE, dib.len());
            if !h_dib.is_null() {
                let dst = GlobalLock(h_dib) as *mut u8;
                if !dst.is_null() {
                    copy_nonoverlapping(dib.as_ptr(), dst, dib.len());
                    GlobalUnlock(h_dib);
                    if !SetClipboardData(CF_DIB, h_dib).is_null() {
                        ok_any = true;
                    }
                }
            }
        }

        let h_drop = GlobalAlloc(GMEM_MOVEABLE, drop_byte_len);
        if !h_drop.is_null() {
            let dst = GlobalLock(h_drop) as *mut u8;
            if !dst.is_null() {
                copy_nonoverlapping(header.as_ptr(), dst, header.len());
                copy_nonoverlapping(wide.as_ptr() as *const u8, dst.add(header.len()), wide.len() * 2);
                GlobalUnlock(h_drop);
                if !SetClipboardData(CF_HDROP, h_drop).is_null() {
                    ok_any = true;
                }
            }
        }

        CloseClipboard();
        ok_any
    }
}

/// Scan recent screenshots, screen recordings, and copied clipboard images,
/// returning up to `limit` newest items with decoded shell thumbnails.
pub fn scan_recent_media_clips(limit: usize) -> Vec<MediaClip> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let h = PathBuf::from(home);
        dirs.push(h.join("Pictures").join("Screenshots"));
        dirs.push(h.join("OneDrive").join("Pictures").join("Screenshots"));
        dirs.push(h.join("Videos").join("Screen Recordings"));
        dirs.push(h.join("Videos").join("Captures"));
    }
    if let Some(c) = clips_dir() {
        dirs.push(c);
    }

    let mut found: Vec<(SystemTime, PathBuf, bool)> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(ext) = p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()) else {
                continue;
            };
            let is_video = matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi");
            let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");
            if !is_video && !is_img {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(mtime) = meta.modified() else { continue };
            found.push((mtime, p, is_video));
        }
    }

    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.dedup_by(|a, b| a.1 == b.1);

    found
        .into_iter()
        .take(limit)
        .map(|(_, p, is_video)| {
            let path_str = p.to_string_lossy().into_owned();
            let name = short_media_name(&p, is_video);
            let (tw, th, rgba) = extract_shell_thumbnail(&path_str, 112, 72);
            MediaClip {
                path: path_str,
                name,
                is_video,
                thumb_w: tw,
                thumb_h: th,
                thumb_rgba: rgba,
            }
        })
        .collect()
}

fn short_media_name(path: &Path, is_video: bool) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Capture");
    if let Some(rest) = stem.strip_prefix("Screenshot ") {
        if rest.len() >= 17 {
            let t = &rest[11..17];
            return format!("{}:{}", &t[0..2], &t[2..4]);
        }
    }
    if let Some(rest) = stem.strip_prefix("Screen Recording ") {
        if rest.len() >= 17 {
            let t = &rest[11..17];
            return format!("Rec {}:{}", &t[0..2], &t[2..4]);
        }
    }
    if let Some(rest) = stem.strip_prefix("Clip_") {
        if rest.len() >= 4 {
            return format!("{}:{}", &rest[0..2], &rest[2..4]);
        }
    }
    if is_video {
        stem.chars().take(12).collect()
    } else {
        stem.chars().take(12).collect()
    }
}

unsafe fn vtable_entry(obj: *mut c_void, idx: usize) -> *const c_void {
    let vt = *(obj as *const *const *const c_void);
    *vt.add(idx)
}

unsafe fn com_release(obj: *mut c_void) {
    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
    if !obj.is_null() {
        let rel: ReleaseFn = std::mem::transmute(vtable_entry(obj, 2));
        rel(obj);
    }
}

fn extract_shell_thumbnail(path: &str, max_w: i32, max_h: i32) -> (u32, u32, Option<Vec<u8>>) {
    type ShCreateItemFn =
        unsafe extern "system" fn(*const u16, *mut c_void, *const Guid, *mut *mut c_void) -> i32;
    type GetImageFn = unsafe extern "system" fn(*mut c_void, SIZE, u32, *mut HBITMAP) -> i32;

    unsafe {
        let s32 = LoadLibraryW(to_wide("shell32.dll").as_ptr());
        if s32.is_null() {
            return (0, 0, None);
        }
        let Some(p_create) = GetProcAddress(s32, b"SHCreateItemFromParsingName\0".as_ptr()) else {
            return (0, 0, None);
        };
        let create_fn: ShCreateItemFn = std::mem::transmute(p_create);
        let wide = to_wide(path);
        let mut factory: *mut c_void = null_mut();
        if create_fn(wide.as_ptr(), null_mut(), &IID_ISHELL_ITEM_IMAGE_FACTORY, &mut factory) != 0
            || factory.is_null()
        {
            return (0, 0, None);
        }
        let get_img: GetImageFn = std::mem::transmute(vtable_entry(factory, 3));
        let mut hbm: HBITMAP = null_mut();
        // SIIGBF_RESIZETOFIT = 0
        let hr = get_img(factory, SIZE { cx: max_w, cy: max_h }, 0, &mut hbm);
        com_release(factory);
        if hr != 0 || hbm.is_null() {
            return (0, 0, None);
        }
        let rgba = hbitmap_to_rgba(hbm);
        DeleteObject(hbm);
        match rgba {
            Some((w, h, buf)) => (w, h, Some(buf)),
            None => (0, 0, None),
        }
    }
}

unsafe fn hbitmap_to_rgba(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm: BITMAP = std::mem::zeroed();
    if GetObjectW(hbm, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _) == 0 {
        return None;
    }
    let w = bm.bmWidth.max(0) as u32;
    let h = bm.bmHeight.max(0) as u32;
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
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
    let hdc = CreateCompatibleDC(null_mut());
    if hdc.is_null() {
        return None;
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let rows = GetDIBits(
        hdc,
        hbm,
        0,
        h,
        buf.as_mut_ptr() as *mut _,
        &mut bmi,
        DIB_RGB_COLORS,
    );
    DeleteDC(hdc);
    if rows == 0 {
        return None;
    }
    let any_alpha = buf.chunks_exact(4).any(|px| px[3] != 0);
    for px in buf.chunks_exact_mut(4) {
        let b = px[0];
        let g = px[1];
        let r = px[2];
        let a = if any_alpha { px[3] } else { 255 };
        if a == 255 {
            px[0] = r;
            px[1] = g;
            px[2] = b;
            px[3] = 255;
        } else {
            let af = a as f32 / 255.0;
            px[0] = (r as f32 * af) as u8;
            px[1] = (g as f32 * af) as u8;
            px[2] = (b as f32 * af) as u8;
            px[3] = a;
        }
    }
    Some((w, h, buf))
}

// --- Minimal COM IDropSource implementation for native OLE DoDragDrop ---

#[repr(C)]
struct DropSourceVtbl {
    query_interface: unsafe extern "system" fn(*mut DropSourceObj, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut DropSourceObj) -> u32,
    release: unsafe extern "system" fn(*mut DropSourceObj) -> u32,
    query_continue_drag: unsafe extern "system" fn(*mut DropSourceObj, i32, u32) -> i32,
    give_feedback: unsafe extern "system" fn(*mut DropSourceObj, u32) -> i32,
}

#[repr(C)]
struct DropSourceObj {
    vtbl: *const DropSourceVtbl,
    refs: AtomicU32,
}

fn guid_eq(a: &Guid, b: &Guid) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

unsafe extern "system" fn ds_qi(
    this: *mut DropSourceObj,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> i32 {
    if riid.is_null() || ppv.is_null() {
        return -2147467261; // E_POINTER
    }
    if guid_eq(&*riid, &IID_IUNKNOWN) || guid_eq(&*riid, &IID_IDROP_SOURCE) {
        *ppv = this as *mut c_void;
        ds_add_ref(this);
        0
    } else {
        *ppv = null_mut();
        -2147467262 // E_NOINTERFACE
    }
}

unsafe extern "system" fn ds_add_ref(this: *mut DropSourceObj) -> u32 {
    (*this).refs.fetch_add(1, Ordering::SeqCst) + 1
}

unsafe extern "system" fn ds_release(this: *mut DropSourceObj) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::SeqCst);
    if prev == 1 {
        drop(Box::from_raw(this));
    }
    prev - 1
}

unsafe extern "system" fn ds_query_continue(_this: *mut DropSourceObj, esc_pressed: i32, key_state: u32) -> i32 {
    if esc_pressed != 0 {
        return 0x0004_0101; // DRAGDROP_S_CANCEL
    }
    if (key_state & 1) == 0 {
        // MK_LBUTTON released -> drop!
        return 0x0004_0100; // DRAGDROP_S_DROP
    }
    0 // S_OK
}

unsafe extern "system" fn ds_give_feedback(_this: *mut DropSourceObj, _effect: u32) -> i32 {
    0x0004_0102 // DRAGDROP_S_USEDEFAULTCURSORS
}

static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
    query_interface: ds_qi,
    add_ref: ds_add_ref,
    release: ds_release,
    query_continue_drag: ds_query_continue,
    give_feedback: ds_give_feedback,
};

/// Start a native Windows OLE file drag-and-drop operation for `path`
/// so users can drag screenshots/recordings directly into Discord, Edge, Explorer, etc.
pub fn start_file_drag(hwnd: HWND, path: &str) -> bool {
    type ShParseDisplayNameFn =
        unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut c_void, u32, *mut u32) -> i32;
    type ShBindToParentFn =
        unsafe extern "system" fn(*const c_void, *const Guid, *mut *mut c_void, *mut *const c_void) -> i32;
    type GetUIObjectOfFn = unsafe extern "system" fn(
        *mut c_void,
        HWND,
        u32,
        *const *const c_void,
        *const Guid,
        *mut u32,
        *mut *mut c_void,
    ) -> i32;
    type DoDragDropFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> i32;
    type CoTaskMemFreeFn = unsafe extern "system" fn(*mut c_void);

    unsafe {
        let s32 = LoadLibraryW(to_wide("shell32.dll").as_ptr());
        let ole = LoadLibraryW(to_wide("ole32.dll").as_ptr());
        if s32.is_null() || ole.is_null() {
            return false;
        }
        let (Some(p_parse), Some(p_bind), Some(p_drag), Some(p_free)) = (
            GetProcAddress(s32, b"SHParseDisplayName\0".as_ptr()),
            GetProcAddress(s32, b"SHBindToParent\0".as_ptr()),
            GetProcAddress(ole, b"DoDragDrop\0".as_ptr()),
            GetProcAddress(ole, b"CoTaskMemFree\0".as_ptr()),
        ) else {
            return false;
        };
        let parse_fn: ShParseDisplayNameFn = std::mem::transmute(p_parse);
        let bind_fn: ShBindToParentFn = std::mem::transmute(p_bind);
        let drag_fn: DoDragDropFn = std::mem::transmute(p_drag);
        let free_fn: CoTaskMemFreeFn = std::mem::transmute(p_free);

        let wide = to_wide(path);
        let mut pidl: *mut c_void = null_mut();
        if parse_fn(wide.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) != 0 || pidl.is_null() {
            return false;
        }

        let mut folder: *mut c_void = null_mut();
        let mut child_pidl: *const c_void = null();
        if bind_fn(pidl, &IID_ISHELL_FOLDER, &mut folder, &mut child_pidl) != 0 || folder.is_null() {
            free_fn(pidl);
            return false;
        }

        let mut data_obj: *mut c_void = null_mut();
        let get_ui: GetUIObjectOfFn = std::mem::transmute(vtable_entry(folder, 10));
        let hr = get_ui(
            folder,
            hwnd,
            1,
            &child_pidl,
            &IID_IDATA_OBJECT,
            null_mut(),
            &mut data_obj,
        );
        com_release(folder);
        if hr != 0 || data_obj.is_null() {
            free_fn(pidl);
            return false;
        }

        let ds = Box::into_raw(Box::new(DropSourceObj {
            vtbl: &DROP_SOURCE_VTBL,
            refs: AtomicU32::new(1),
        }));

        let mut effect: u32 = 0;
        // DROPEFFECT_COPY (1) | DROPEFFECT_LINK (4)
        let _ = drag_fn(data_obj, ds as *mut c_void, 1 | 4, &mut effect);

        ds_release(ds);
        com_release(data_obj);
        free_fn(pidl);
        true
    }
}
