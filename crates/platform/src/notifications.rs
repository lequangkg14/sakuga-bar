//! Zero-dependency native Windows toast notification reader via dynamic `winsqlite3.dll`
//! reading a read-only snapshot of `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`.

use std::ffi::{c_void, CString};
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Time::FileTimeToSystemTime;

use crate::window::to_wide;

const SQLITE_OPEN_READONLY: i32 = 1;
const SQLITE_ROW: i32 = 100;

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub id: i64,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub time_label: String,
}

type SqliteOpenV2Fn =
    unsafe extern "C" fn(*const i8, *mut *mut c_void, i32, *const i8) -> i32;
type SqlitePrepareV2Fn =
    unsafe extern "C" fn(*mut c_void, *const i8, i32, *mut *mut c_void, *mut *const i8) -> i32;
type SqliteStepFn = unsafe extern "C" fn(*mut c_void) -> i32;
type SqliteColumnInt64Fn = unsafe extern "C" fn(*mut c_void, i32) -> i64;
type SqliteColumnTextFn = unsafe extern "C" fn(*mut c_void, i32) -> *const u8;
type SqliteColumnBytesFn = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type SqliteFinalizeFn = unsafe extern "C" fn(*mut c_void) -> i32;
type SqliteCloseFn = unsafe extern "C" fn(*mut c_void) -> i32;

/// Read recent Windows toast notifications without locking `WpnUserService`.
pub fn read_windows_notifications(limit: usize) -> Vec<NotificationItem> {
    if limit == 0 {
        return Vec::new();
    }
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return Vec::new();
    };
    let db_path = PathBuf::from(local_app_data)
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    if !db_path.exists() {
        return Vec::new();
    }

    let tmp_base = std::env::temp_dir().join("sakuga_wpn_ro.db");
    let tmp_wal = std::env::temp_dir().join("sakuga_wpn_ro.db-wal");
    let tmp_shm = std::env::temp_dir().join("sakuga_wpn_ro.db-shm");

    let _ = std::fs::remove_file(&tmp_base);
    let _ = std::fs::remove_file(&tmp_wal);
    let _ = std::fs::remove_file(&tmp_shm);

    if std::fs::copy(&db_path, &tmp_base).is_err() {
        return Vec::new();
    }
    let src_wal = PathBuf::from(format!("{}-wal", db_path.to_string_lossy()));
    let src_shm = PathBuf::from(format!("{}-shm", db_path.to_string_lossy()));
    if src_wal.exists() {
        let _ = std::fs::copy(&src_wal, &tmp_wal);
    }
    if src_shm.exists() {
        let _ = std::fs::copy(&src_shm, &tmp_shm);
    }

    let items = query_snapshot(&tmp_base, limit);

    let _ = std::fs::remove_file(&tmp_base);
    let _ = std::fs::remove_file(&tmp_wal);
    let _ = std::fs::remove_file(&tmp_shm);

    items
}

fn query_snapshot(tmp_db: &PathBuf, limit: usize) -> Vec<NotificationItem> {
    let Ok(c_path) = CString::new(tmp_db.to_string_lossy().as_bytes()) else {
        return Vec::new();
    };
    let sql = "SELECT n.Id, n.ArrivalTime, COALESCE(h.PrimaryId, ''), COALESCE(CAST(n.Payload AS TEXT), '') \
               FROM Notification n \
               LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
               WHERE n.Type = 'toast' \
               ORDER BY n.ArrivalTime DESC \
               LIMIT 60";
    let Ok(c_sql) = CString::new(sql) else {
        return Vec::new();
    };

    let mut now_st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut now_st);
    }

    unsafe {
        let lib = LoadLibraryW(to_wide(r"C:\Windows\System32\winsqlite3.dll").as_ptr());
        if lib.is_null() {
            return Vec::new();
        }
        let (
            Some(p_open),
            Some(p_prep),
            Some(p_step),
            Some(p_int64),
            Some(p_text),
            Some(p_bytes),
            Some(p_fin),
            Some(p_close),
        ) = (
            GetProcAddress(lib, b"sqlite3_open_v2\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_prepare_v2\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_step\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_column_int64\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_column_text\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_column_bytes\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_finalize\0".as_ptr()),
            GetProcAddress(lib, b"sqlite3_close\0".as_ptr()),
        )
        else {
            return Vec::new();
        };

        let sqlite_open: SqliteOpenV2Fn = std::mem::transmute(p_open);
        let sqlite_prep: SqlitePrepareV2Fn = std::mem::transmute(p_prep);
        let sqlite_step: SqliteStepFn = std::mem::transmute(p_step);
        let sqlite_col_i64: SqliteColumnInt64Fn = std::mem::transmute(p_int64);
        let sqlite_col_text: SqliteColumnTextFn = std::mem::transmute(p_text);
        let sqlite_col_bytes: SqliteColumnBytesFn = std::mem::transmute(p_bytes);
        let sqlite_finalize: SqliteFinalizeFn = std::mem::transmute(p_fin);
        let sqlite_close: SqliteCloseFn = std::mem::transmute(p_close);

        let mut db: *mut c_void = null_mut();
        if sqlite_open(c_path.as_ptr(), &mut db, SQLITE_OPEN_READONLY, null()) != 0 || db.is_null() {
            return Vec::new();
        }

        let mut stmt: *mut c_void = null_mut();
        let rc = sqlite_prep(db, c_sql.as_ptr(), -1, &mut stmt, null_mut());
        if rc != 0 || stmt.is_null() {
            sqlite_close(db);
            return Vec::new();
        }

        let read_utf8 = |col: i32| -> String {
            let ptr = sqlite_col_text(stmt, col);
            if ptr.is_null() {
                return String::new();
            }
            let len = sqlite_col_bytes(stmt, col);
            if len <= 0 {
                return String::new();
            }
            let slice = std::slice::from_raw_parts(ptr, len as usize);
            String::from_utf8_lossy(slice).into_owned()
        };

        let mut out = Vec::new();
        while sqlite_step(stmt) == SQLITE_ROW {
            if out.len() >= limit {
                break;
            }
            let id = sqlite_col_i64(stmt, 0);
            let arrival_ft = sqlite_col_i64(stmt, 1);
            let primary_id = read_utf8(2);
            let payload_xml = read_utf8(3);

            let texts = extract_xml_texts(&payload_xml);
            if texts.is_empty() {
                continue;
            }
            let title = texts[0].clone();
            let body = if texts.len() > 1 {
                texts[1..].join(" · ")
            } else {
                String::new()
            };
            let app_name = friendly_app_name(&primary_id);
            let time_label = format_filetime_local(arrival_ft, &now_st);

            out.push(NotificationItem {
                id,
                app_name,
                title,
                body,
                time_label,
            });
        }

        sqlite_finalize(stmt);
        sqlite_close(db);
        out
    }
}

fn format_filetime_local(ft_i64: i64, now: &SYSTEMTIME) -> String {
    if ft_i64 <= 0 {
        return String::new();
    }
    let raw = ft_i64 as u64;
    let utc = FILETIME {
        dwLowDateTime: (raw & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (raw >> 32) as u32,
    };
    let mut local_ft: FILETIME = unsafe { std::mem::zeroed() };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        if FileTimeToLocalFileTime(&utc, &mut local_ft) == 0 {
            return String::new();
        }
        if FileTimeToSystemTime(&local_ft, &mut st) == 0 {
            return String::new();
        }
    }
    if st.wYear == now.wYear && st.wMonth == now.wMonth && st.wDay == now.wDay {
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    } else {
        format!("{:02}/{:02} {:02}:{:02}", st.wDay, st.wMonth, st.wHour, st.wMinute)
    }
}

pub fn extract_xml_texts(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<text") {
        let after = &rest[pos + 5..];
        let Some(first_ch) = after.chars().next() else {
            break;
        };
        if !matches!(first_ch, '>' | ' ' | '\t' | '\r' | '\n' | '/') {
            rest = after;
            continue;
        }
        let Some(gt_rel) = after.find('>') else {
            break;
        };
        if gt_rel > 0 && after.as_bytes()[gt_rel - 1] == b'/' {
            rest = &after[gt_rel + 1..];
            continue;
        }
        let content_start = &after[gt_rel + 1..];
        let Some(end_rel) = content_start.find("</text>") else {
            break;
        };
        let raw_inner = &content_start[..end_rel];
        let decoded = decode_xml_entities(raw_inner);
        let clean: String = decoded
            .replace(['\r', '\n', '\t'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !clean.is_empty() {
            out.push(clean);
        }
        rest = &content_start[end_rel + 7..];
    }
    out
}

pub fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let replaced = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = replaced {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn friendly_app_name(primary_id: &str) -> String {
    let id = primary_id.trim();
    if id.is_empty() {
        return "System".to_string();
    }
    let lower = id.to_ascii_lowercase();
    if lower == "com.vng.zalo" || lower.contains("zalo") {
        return "Zalo".to_string();
    }
    if lower.contains("msedge") || lower.contains("microsoft.microsoftedge") {
        return "Edge".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    if lower.contains("discord") {
        return "Discord".to_string();
    }
    if lower.contains("telegram") {
        return "Telegram".to_string();
    }
    if lower.contains("antigravity") {
        return "Antigravity".to_string();
    }
    if lower.contains("screensketch") || lower.contains("snippingtool") {
        return "Snipping".to_string();
    }
    if lower.ends_with(".exe") {
        if let Some(stem) = std::path::Path::new(id).file_stem().and_then(|s| s.to_str()) {
            return stem.to_string();
        }
    }

    let mut clean = id;
    for prefix in [
        "Windows.SystemToast.",
        "Microsoft.Windows.",
        "Microsoft.",
        "Windows.",
    ] {
        if let Some(stripped) = clean.strip_prefix(prefix) {
            clean = stripped;
            break;
        }
    }
    if let Some((head, _)) = clean.split_once('!') {
        clean = head;
    }
    if let Some((head, _)) = clean.split_once('_') {
        clean = head;
    }
    let tail = clean.rsplit('.').next().unwrap_or(clean);
    if tail.is_empty() {
        "System".to_string()
    } else {
        tail.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_unescapes_toast_texts() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text>Alice</text><text id="2">Hi &amp; bye &lt;3&#33;</text><text/></binding></visual></toast>"#;
        let texts = extract_xml_texts(xml);
        assert_eq!(texts, vec!["Alice", "Hi & bye <3!"]);
    }

    #[test]
    fn maps_friendly_app_names() {
        assert_eq!(friendly_app_name("com.vng.zalo"), "Zalo");
        assert_eq!(friendly_app_name("MSEdge"), "Edge");
        assert_eq!(friendly_app_name("Windows.SystemToast.SecurityAndMaintenance"), "SecurityAndMaintenance");
        assert_eq!(friendly_app_name("Microsoft.WindowsStore_8wekyb3d8bbwe!App"), "WindowsStore");
        assert_eq!(friendly_app_name(r"C:\Apps\MyTool.exe"), "MyTool");
    }
}
