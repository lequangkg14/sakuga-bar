//! Lightweight Windows hardware telemetry (100% real Win32 kernel, PDH & NVML APIs):
//! CPU %, RAM % (`PrivateUsage`), GPU 3D % (max per adapter via dynamic `pdh.dll`),
//! live hardware temperatures (CPU/System ACPI, NVIDIA GPU via `nvml.dll`, NVMe SSD IOCTL),
//! Battery status (`GetSystemPowerStatus`), and disk drives.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, FILETIME, INVALID_HANDLE_VALUE, SYSTEMTIME,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::window::to_wide;

const DRIVE_FIXED: u32 = 3;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMetrics {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub gpu_pct: u8,
    pub disk_free_gb: u32,
    pub disk_used_pct: u8,
}

#[derive(Debug, Clone)]
pub struct ProcessUsage {
    pub name: String,
    pub value_label: String,
    pub frac: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BatteryStatus {
    pub present: bool,
    pub pct: u8,
    pub charging: bool,
    pub life_secs: Option<u32>,
}

/// Read real laptop battery percentage, AC/charging flag, and remaining time.
pub fn sample_battery() -> BatteryStatus {
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) == 0 {
            return BatteryStatus::default();
        }
        let present = (s.BatteryFlag & 128) == 0 && s.BatteryLifePercent <= 100;
        BatteryStatus {
            present,
            pct: s.BatteryLifePercent.min(100),
            charging: s.ACLineStatus == 1,
            life_secs: if s.BatteryLifeTime != u32::MAX {
                Some(s.BatteryLifeTime)
            } else {
                None
            },
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ThermalStats {
    pub cpu_c: Option<f32>,
    pub gpu_c: Option<u32>,
    pub gpu_name: String,
    pub gpu_power_w: Option<f32>,
    pub gpu_vram_used_mb: Option<u64>,
    pub gpu_vram_total_mb: Option<u64>,
    pub ssd_c: Option<i16>,
    pub ssd_warn_c: Option<i16>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type NvmlInitV2Fn = unsafe extern "C" fn() -> i32;
type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
type NvmlGetHandleByIndexV2Fn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetNameFn = unsafe extern "C" fn(*mut c_void, *mut i8, u32) -> i32;
type NvmlGetTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlGetPowerFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlGetMemInfoFn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;

/// Real-time non-admin passive hardware temperature sampler (Optimus-safe, zero dGPU wakeup):
/// - CPU / System ACPI thermal zone via dynamic `pdh.dll`
/// - NVMe SSD temperature via `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceTemperatureProperty = 51`)
/// NVIDIA dGPU telemetry is fetched on demand via `sample_nvidia_gpu_once()` only when inspecting.
pub struct ThermalSampler {
    pdh_query: isize,
    pdh_counter: isize,
    pdh_collect: Option<PdhCollectQueryDataFn>,
    pdh_array: Option<PdhGetFormattedCounterArrayWFn>,
    pdh_close: Option<PdhCloseQueryFn>,
}

impl Default for ThermalSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ThermalSampler {
    fn drop(&mut self) {
        unsafe {
            if let (Some(close), q) = (self.pdh_close, self.pdh_query) {
                if q != 0 {
                    close(q);
                }
            }
        }
    }
}

impl ThermalSampler {
    pub fn new() -> Self {
        let mut s = Self {
            pdh_query: 0,
            pdh_counter: 0,
            pdh_collect: None,
            pdh_array: None,
            pdh_close: None,
        };

        // Initialize PDH ACPI Thermal Zone counter (no admin, zero dGPU wakeup).
        unsafe {
            let pdh = LoadLibraryW(to_wide("pdh.dll").as_ptr());
            if !pdh.is_null() {
                if let (Some(p_open), Some(p_add), Some(p_col), Some(p_arr), Some(p_cls)) = (
                    GetProcAddress(pdh, b"PdhOpenQueryW\0".as_ptr()),
                    GetProcAddress(pdh, b"PdhAddEnglishCounterW\0".as_ptr()),
                    GetProcAddress(pdh, b"PdhCollectQueryData\0".as_ptr()),
                    GetProcAddress(pdh, b"PdhGetFormattedCounterArrayW\0".as_ptr()),
                    GetProcAddress(pdh, b"PdhCloseQuery\0".as_ptr()),
                ) {
                    let open_fn: PdhOpenQueryWFn = std::mem::transmute(p_open);
                    let add_fn: PdhAddEnglishCounterWFn = std::mem::transmute(p_add);
                    let collect_fn: PdhCollectQueryDataFn = std::mem::transmute(p_col);
                    let array_fn: PdhGetFormattedCounterArrayWFn = std::mem::transmute(p_arr);
                    let close_fn: PdhCloseQueryFn = std::mem::transmute(p_cls);

                    let mut q: isize = 0;
                    if open_fn(null(), 0, &mut q) == 0 && q != 0 {
                        let hp = to_wide(r"\Thermal Zone Information(*)\High Precision Temperature");
                        let fb = to_wide(r"\Thermal Zone Information(*)\Temperature");
                        let mut c: isize = 0;
                        if add_fn(q, hp.as_ptr(), 0, &mut c) == 0
                            || add_fn(q, fb.as_ptr(), 0, &mut c) == 0
                        {
                            let _ = collect_fn(q);
                            s.pdh_query = q;
                            s.pdh_counter = c;
                            s.pdh_collect = Some(collect_fn);
                            s.pdh_array = Some(array_fn);
                            s.pdh_close = Some(close_fn);
                        } else {
                            close_fn(q);
                        }
                    }
                }
            }
        }

        s
    }

    /// Sample passive sensors without touching `nvml.dll` so NVIDIA Optimus GPUs stay asleep.
    pub fn sample_passive(&mut self, include_ssd: bool, prev: &ThermalStats) -> ThermalStats {
        let mut out = prev.clone();
        out.cpu_c = self.sample_acpi_cpu_c();
        if include_ssd {
            let (ssd_c, ssd_warn) = sample_nvme_temp_c();
            out.ssd_c = ssd_c;
            out.ssd_warn_c = ssd_warn;
        }
        out
    }

    fn sample_acpi_cpu_c(&self) -> Option<f32> {
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
        const PDH_MORE_DATA: i32 = -2147481646; // 0x800007D2

        let (Some(collect), Some(get_arr)) = (self.pdh_collect, self.pdh_array) else {
            return None;
        };
        if self.pdh_query == 0 || self.pdh_counter == 0 {
            return None;
        }
        unsafe {
            if collect(self.pdh_query) != 0 {
                return None;
            }
            let mut buf_size = 0u32;
            let mut count = 0u32;
            let status = get_arr(self.pdh_counter, PDH_FMT_DOUBLE, &mut buf_size, &mut count, null_mut());
            if status != PDH_MORE_DATA || buf_size == 0 {
                return None;
            }
            let mut buf = vec![0u8; buf_size as usize];
            let ptr = buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            if get_arr(self.pdh_counter, PDH_FMT_DOUBLE, &mut buf_size, &mut count, ptr) != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(ptr, count as usize);
            let mut max_c: Option<f32> = None;
            for item in items {
                if item.fmt_value.c_status == 0 {
                    if let Some(c) = parse_thermal_kelvin(item.fmt_value.double_value) {
                        max_c = Some(max_c.map_or(c, |m| m.max(c)));
                    }
                }
            }
            max_c
        }
    }
}

/// One-shot on-demand NVIDIA GPU query via `C:\Windows\System32\nvml.dll`.
/// Loads, queries, shuts down, and frees `nvml.dll` so idle RAM stays low and dGPU returns to sleep.
pub fn sample_nvidia_gpu_once() -> (Option<u32>, String, Option<f32>, Option<u64>, Option<u64>) {
    let mut gpu_c = None;
    let mut gpu_name = String::new();
    let mut gpu_power_w = None;
    let mut gpu_vram_used_mb = None;
    let mut gpu_vram_total_mb = None;

    unsafe {
        let nv = LoadLibraryW(to_wide(r"C:\Windows\System32\nvml.dll").as_ptr());
        if nv.is_null() {
            return (gpu_c, gpu_name, gpu_power_w, gpu_vram_used_mb, gpu_vram_total_mb);
        }
        if let (Some(p_init), Some(p_shut), Some(p_get), Some(p_temp)) = (
            GetProcAddress(nv, b"nvmlInit_v2\0".as_ptr()),
            GetProcAddress(nv, b"nvmlShutdown\0".as_ptr()),
            GetProcAddress(nv, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()),
            GetProcAddress(nv, b"nvmlDeviceGetTemperature\0".as_ptr()),
        ) {
            let init_fn: NvmlInitV2Fn = std::mem::transmute(p_init);
            let shut_fn: NvmlShutdownFn = std::mem::transmute(p_shut);
            let get_fn: NvmlGetHandleByIndexV2Fn = std::mem::transmute(p_get);
            let temp_fn: NvmlGetTempFn = std::mem::transmute(p_temp);

            if init_fn() == 0 {
                let mut dev: *mut c_void = null_mut();
                if get_fn(0, &mut dev) == 0 && !dev.is_null() {
                    let mut t = 0u32;
                    if temp_fn(dev, 0, &mut t) == 0 && t > 0 && t < 130 {
                        gpu_c = Some(t);
                    }
                    if let Some(p_pwr) = GetProcAddress(nv, b"nvmlDeviceGetPowerUsage\0".as_ptr()) {
                        let pwr_fn: NvmlGetPowerFn = std::mem::transmute(p_pwr);
                        let mut mw = 0u32;
                        if pwr_fn(dev, &mut mw) == 0 && mw > 0 {
                            gpu_power_w = Some(mw as f32 / 1000.0);
                        }
                    }
                    if let Some(p_mem) = GetProcAddress(nv, b"nvmlDeviceGetMemoryInfo\0".as_ptr()) {
                        let mem_fn: NvmlGetMemInfoFn = std::mem::transmute(p_mem);
                        let mut mem = NvmlMemory::default();
                        if mem_fn(dev, &mut mem) == 0 && mem.total > 0 {
                            gpu_vram_used_mb = Some(mem.used / (1024 * 1024));
                            gpu_vram_total_mb = Some(mem.total / (1024 * 1024));
                        }
                    }
                    if let Some(p_name) = GetProcAddress(nv, b"nvmlDeviceGetName\0".as_ptr()) {
                        let name_fn: NvmlGetNameFn = std::mem::transmute(p_name);
                        let mut buf = [0i8; 96];
                        if name_fn(dev, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                            let bytes: Vec<u8> = buf
                                .iter()
                                .take_while(|&&c| c != 0)
                                .map(|&c| c as u8)
                                .collect();
                            gpu_name = clean_gpu_name(&String::from_utf8_lossy(&bytes));
                        }
                    }
                }
                let _ = shut_fn();
            }
        }
        FreeLibrary(nv);
    }

    (gpu_c, gpu_name, gpu_power_w, gpu_vram_used_mb, gpu_vram_total_mb)
}

pub fn parse_thermal_kelvin(raw: f64) -> Option<f32> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let c = if raw > 2000.0 {
        raw / 10.0 - 273.15
    } else {
        raw - 273.15
    };
    if (0.0..=125.0).contains(&c) {
        Some(c as f32)
    } else {
        None
    }
}

pub fn clean_gpu_name(raw: &str) -> String {
    let s = raw
        .trim()
        .strip_prefix("NVIDIA ")
        .unwrap_or(raw.trim());
    s.strip_suffix(" Laptop GPU").unwrap_or(s).trim().to_string()
}

fn sample_nvme_temp_c() -> (Option<i16>, Option<i16>) {
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const STORAGE_DEVICE_TEMPERATURE_PROPERTY: u32 = 51;

    let path = to_wide(r"\\.\PhysicalDrive0");
    unsafe {
        let h = CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return (None, None);
        }
        let mut in_buf = [0u8; 12];
        in_buf[0..4].copy_from_slice(&STORAGE_DEVICE_TEMPERATURE_PROPERTY.to_le_bytes());
        // QueryType = PropertyStandardQuery (0)
        let mut out_buf = [0u8; 512];
        let mut ret = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            in_buf.as_ptr() as *const c_void,
            in_buf.len() as u32,
            out_buf.as_mut_ptr() as *mut c_void,
            out_buf.len() as u32,
            &mut ret,
            null_mut(),
        );
        CloseHandle(h);

        if ok == 0 || (ret as usize) < 28 {
            return (None, None);
        }
        let warn_raw = i16::from_le_bytes([out_buf[10], out_buf[11]]);
        let warn_c = if (30..=120).contains(&warn_raw) { Some(warn_raw) } else { None };
        let info_count = u16::from_le_bytes([out_buf[12], out_buf[13]]) as usize;
        let mut max_temp: Option<i16> = None;
        for i in 0..info_count {
            let off = 24 + i * 16;
            if off + 4 > ret as usize {
                break;
            }
            let t = i16::from_le_bytes([out_buf[off + 2], out_buf[off + 3]]);
            if (0..=125).contains(&t) {
                max_temp = Some(max_temp.map_or(t, |m| m.max(t)));
            }
        }
        (max_temp, warn_c)
    }
}

pub struct CpuSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    initialized: bool,
    prev_proc_times: HashMap<u32, u64>,
    prev_sys_total: u64,
}

impl Default for CpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuSampler {
    pub fn new() -> Self {
        let mut s = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            initialized: false,
            prev_proc_times: HashMap::new(),
            prev_sys_total: 0,
        };
        let _ = s.sample_cpu_pct();
        s
    }

    pub fn sample_cpu_pct(&mut self) -> u8 {
        unsafe {
            let mut idle: FILETIME = std::mem::zeroed();
            let mut kernel: FILETIME = std::mem::zeroed();
            let mut user: FILETIME = std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                return 0;
            }
            let i = filetime_to_u64(idle);
            let k = filetime_to_u64(kernel);
            let u = filetime_to_u64(user);
            if !self.initialized {
                self.prev_idle = i;
                self.prev_kernel = k;
                self.prev_user = u;
                self.initialized = true;
                return 0;
            }
            let di = i.saturating_sub(self.prev_idle);
            let dk = k.saturating_sub(self.prev_kernel);
            let du = u.saturating_sub(self.prev_user);
            self.prev_idle = i;
            self.prev_kernel = k;
            self.prev_user = u;
            let total = dk.saturating_add(du);
            if total == 0 {
                return 0;
            }
            let busy = total.saturating_sub(di);
            ((busy * 100) / total).min(100) as u8
        }
    }

    pub fn sample_all(&mut self, gpu: &mut GpuSampler) -> SystemMetrics {
        let cpu_pct = self.sample_cpu_pct();
        let ram_pct = sample_ram_pct();
        let gpu_pct = gpu.sample_total_pct();
        let (disk_free_gb, disk_used_pct) = sample_disk_c();
        SystemMetrics {
            cpu_pct,
            ram_pct,
            gpu_pct,
            disk_free_gb,
            disk_used_pct,
        }
    }

    /// Snapshot top CPU-consuming processes grouped by executable name.
    pub fn top_cpu_processes(&mut self, limit: usize) -> Vec<ProcessUsage> {
        let procs = list_processes();
        let sys_total = unsafe {
            let mut idle: FILETIME = std::mem::zeroed();
            let mut kernel: FILETIME = std::mem::zeroed();
            let mut user: FILETIME = std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                0
            } else {
                filetime_to_u64(kernel).saturating_add(filetime_to_u64(user))
            }
        };

        let mut cur_times: HashMap<u32, u64> = HashMap::with_capacity(procs.len());
        let mut by_name: HashMap<String, f32> = HashMap::new();
        let d_sys = sys_total.saturating_sub(self.prev_sys_total).max(1) as f32;

        for (pid, name) in procs {
            if pid <= 4 {
                continue;
            }
            let Some(t) = get_process_cpu_time(pid) else {
                continue;
            };
            if let Some(&prev) = self.prev_proc_times.get(&pid) {
                if self.prev_sys_total > 0 && t >= prev {
                    let pct = ((t - prev) as f32 / d_sys) * 100.0;
                    if pct >= 0.05 {
                        *by_name.entry(clean_proc_name(&name)).or_insert(0.0) += pct;
                    }
                }
            }
            cur_times.insert(pid, t);
        }

        self.prev_proc_times = cur_times;
        self.prev_sys_total = sys_total;

        let mut rows: Vec<(String, f32)> = by_name.into_iter().collect();
        rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let max_v = rows.first().map(|r| r.1).unwrap_or(1.0).max(1.0);
        rows.into_iter()
            .take(limit)
            .map(|(name, pct)| ProcessUsage {
                name,
                value_label: format!("{:.1}%", pct.min(100.0)),
                frac: (pct / max_v).clamp(0.05, 1.0),
            })
            .collect()
    }
}

/// Top RAM-consuming processes grouped by executable name using `PrivateUsage`
/// (closely matches Windows Task Manager's Memory column).
pub fn top_ram_processes(limit: usize) -> Vec<ProcessUsage> {
    let procs = list_processes();
    let mut by_name: HashMap<String, u64> = HashMap::new();
    for (pid, name) in procs {
        if pid == 0 {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                continue;
            }
            let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            if GetProcessMemoryInfo(h, &mut pmc as *mut _ as *mut _, pmc.cb) != 0 {
                let bytes = pmc.PrivateUsage as u64;
                *by_name.entry(clean_proc_name(&name)).or_insert(0) += bytes;
            }
            CloseHandle(h);
        }
    }
    let mut rows: Vec<(String, u64)> = by_name.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    let max_b = rows.first().map(|r| r.1).unwrap_or(1).max(1) as f32;
    rows.into_iter()
        .take(limit)
        .map(|(name, bytes)| {
            let mb = bytes as f64 / (1024.0 * 1024.0);
            let label = if mb >= 1024.0 {
                format!("{:.1} GB", mb / 1024.0)
            } else {
                format!("{:.0} MB", mb)
            };
            ProcessUsage {
                name,
                value_label: label,
                frac: (bytes as f32 / max_b).clamp(0.05, 1.0),
            }
        })
        .collect()
}

/// Enumerate fixed disk drives (e.g. `C:\`, `D:\`) with free/total GB.
pub fn list_drives() -> Vec<ProcessUsage> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root_str = format!("{letter}:\\");
        let root_w = to_wide(&root_str);
        if unsafe { GetDriveTypeW(root_w.as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(root_w.as_ptr(), &mut avail, &mut total, &mut free) } != 0
            && total > 0
        {
            let used = total.saturating_sub(free);
            let free_gb = free as f64 / (1024.0 * 1024.0 * 1024.0);
            let total_gb = total as f64 / (1024.0 * 1024.0 * 1024.0);
            let frac = (used as f64 / total as f64) as f32;
            out.push(ProcessUsage {
                name: format!("Drive {letter}:"),
                value_label: format!("{free_gb:.0}/{total_gb:.0}G"),
                frac: frac.clamp(0.05, 1.0),
            });
        }
    }
    out
}

/// Dynamic `pdh.dll` GPU 3D utilization sampler (zero link-time dependency).
type PdhOpenQueryWFn = unsafe extern "system" fn(*const u16, usize, *mut isize) -> i32;
type PdhAddEnglishCounterWFn = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> i32;
type PdhCollectQueryDataFn = unsafe extern "system" fn(isize) -> i32;
type PdhGetFormattedCounterArrayWFn =
    unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut PdhFmtCounterValueItemW) -> i32;
type PdhCloseQueryFn = unsafe extern "system" fn(isize) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    double_value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

pub struct GpuSampler {
    query: isize,
    counter: isize,
    collect_fn: Option<PdhCollectQueryDataFn>,
    array_fn: Option<PdhGetFormattedCounterArrayWFn>,
    close_fn: Option<PdhCloseQueryFn>,
    last_by_pid: HashMap<u32, f32>,
    last_total: u8,
}

impl Default for GpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuSampler {
    pub fn new() -> Self {
        let mut s = Self {
            query: 0,
            counter: 0,
            collect_fn: None,
            array_fn: None,
            close_fn: None,
            last_by_pid: HashMap::new(),
            last_total: 0,
        };
        unsafe {
            let hmod = LoadLibraryW(to_wide("pdh.dll").as_ptr());
            if hmod.is_null() {
                return s;
            }
            let (Some(p_open), Some(p_add), Some(p_col), Some(p_arr), Some(p_cls)) = (
                GetProcAddress(hmod, b"PdhOpenQueryW\0".as_ptr()),
                GetProcAddress(hmod, b"PdhAddEnglishCounterW\0".as_ptr()),
                GetProcAddress(hmod, b"PdhCollectQueryData\0".as_ptr()),
                GetProcAddress(hmod, b"PdhGetFormattedCounterArrayW\0".as_ptr()),
                GetProcAddress(hmod, b"PdhCloseQuery\0".as_ptr()),
            ) else {
                return s;
            };
            let open_fn: PdhOpenQueryWFn = std::mem::transmute(p_open);
            let add_fn: PdhAddEnglishCounterWFn = std::mem::transmute(p_add);
            let collect_fn: PdhCollectQueryDataFn = std::mem::transmute(p_col);
            let array_fn: PdhGetFormattedCounterArrayWFn = std::mem::transmute(p_arr);
            let close_fn: PdhCloseQueryFn = std::mem::transmute(p_cls);

            let mut query: isize = 0;
            if open_fn(std::ptr::null(), 0, &mut query) != 0 {
                return s;
            }
            let path = to_wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
            let mut counter: isize = 0;
            if add_fn(query, path.as_ptr(), 0, &mut counter) != 0 {
                close_fn(query);
                return s;
            }
            let _ = collect_fn(query); // prime counter
            s.query = query;
            s.counter = counter;
            s.collect_fn = Some(collect_fn);
            s.array_fn = Some(array_fn);
            s.close_fn = Some(close_fn);
        }
        s
    }

    pub fn sample_total_pct(&mut self) -> u8 {
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
        const PDH_MORE_DATA: i32 = -2147481646; // 0x800007D2

        let (Some(collect), Some(get_arr)) = (self.collect_fn, self.array_fn) else {
            return 0;
        };
        if self.query == 0 || self.counter == 0 {
            return 0;
        }
        unsafe {
            if collect(self.query) != 0 {
                return self.last_total;
            }
            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let status = get_arr(self.counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, null_mut());
            if status != PDH_MORE_DATA || buf_size == 0 {
                return self.last_total;
            }
            let mut buf = vec![0u8; buf_size as usize];
            let items_ptr = buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            if get_arr(self.counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, items_ptr) != 0 {
                return self.last_total;
            }
            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut by_luid: HashMap<String, f64> = HashMap::new();
            let mut by_pid: HashMap<u32, f32> = HashMap::new();
            for item in items {
                if item.fmt_value.c_status == 0 {
                    let v = item.fmt_value.double_value;
                    if v > 0.0 {
                        if !item.sz_name.is_null() {
                            if let Some(pid) = parse_pid_from_pdh_name(item.sz_name) {
                                *by_pid.entry(pid).or_insert(0.0) += v as f32;
                            }
                            let luid = parse_luid_from_pdh_name(item.sz_name);
                            *by_luid.entry(luid).or_insert(0.0) += v;
                        } else {
                            *by_luid.entry(String::new()).or_insert(0.0) += v;
                        }
                    }
                }
            }
            // Take the busiest single GPU adapter (avoids double-counting dual-GPU laptops).
            let max_adapter = by_luid.values().copied().fold(0.0_f64, f64::max);
            self.last_by_pid = by_pid;
            self.last_total = max_adapter.round().clamp(0.0, 100.0) as u8;
            self.last_total
        }
    }

    pub fn top_gpu_processes(&self, limit: usize) -> Vec<ProcessUsage> {
        let name_map: HashMap<u32, String> = list_processes().into_iter().collect();
        let mut by_name: HashMap<String, f32> = HashMap::new();
        for (&pid, &pct) in &self.last_by_pid {
            if pct < 0.05 {
                continue;
            }
            let name = name_map
                .get(&pid)
                .map(|s| clean_proc_name(s))
                .unwrap_or_else(|| format!("PID {pid}"));
            *by_name.entry(name).or_insert(0.0) += pct;
        }
        let mut rows: Vec<(String, f32)> = by_name.into_iter().collect();
        rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let max_v = rows.first().map(|r| r.1).unwrap_or(1.0).max(1.0);
        rows.into_iter()
            .take(limit)
            .map(|(name, pct)| ProcessUsage {
                name,
                value_label: format!("{:.1}%", pct.min(100.0)),
                frac: (pct / max_v).clamp(0.05, 1.0),
            })
            .collect()
    }
}

impl Drop for GpuSampler {
    fn drop(&mut self) {
        if self.query != 0 {
            if let Some(close) = self.close_fn {
                unsafe {
                    close(self.query);
                }
            }
            self.query = 0;
        }
    }
}

unsafe fn parse_pid_from_pdh_name(ptr: *const u16) -> Option<u32> {
    let mut len = 0usize;
    while len < 512 && *ptr.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
    let start = s.find("pid_")? + 4;
    let digits: String = s[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

unsafe fn parse_luid_from_pdh_name(ptr: *const u16) -> String {
    let mut len = 0usize;
    while len < 512 && *ptr.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
    if let Some(start) = s.find("luid_") {
        let tail = &s[start..];
        let end = tail.find("_phys").unwrap_or(tail.len());
        tail[..end].to_string()
    } else {
        String::new()
    }
}

fn list_processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1isize as _ || snap.is_null() {
            return out;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
                out.push((pe.th32ProcessID, name));
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

fn get_process_cpu_time(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut create, mut exit, mut kernel, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) =
            std::mem::zeroed();
        let ok = GetProcessTimes(h, &mut create, &mut exit, &mut kernel, &mut user);
        CloseHandle(h);
        if ok == 0 {
            None
        } else {
            Some(filetime_to_u64(kernel).saturating_add(filetime_to_u64(user)))
        }
    }
}

fn clean_proc_name(raw: &str) -> String {
    raw.strip_suffix(".exe")
        .or_else(|| raw.strip_suffix(".EXE"))
        .unwrap_or(raw)
        .to_string()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn sample_ram_pct() -> u8 {
    unsafe {
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) == 0 {
            return 0;
        }
        ms.dwMemoryLoad.min(100) as u8
    }
}

fn sample_disk_c() -> (u32, u8) {
    let root = to_wide("C:\\");
    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;
    unsafe {
        if GetDiskFreeSpaceExW(
            root.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            &mut total_free,
        ) == 0
        {
            return (0, 0);
        }
    }
    let free_gb = (total_free / (1024 * 1024 * 1024)) as u32;
    let used_pct = if total_bytes > 0 {
        let used = total_bytes.saturating_sub(total_free);
        ((used as u128 * 100) / total_bytes as u128).min(100) as u8
    } else {
        0
    };
    (free_gb, used_pct)
}

/// Return local date formatted as `"DD/MM"`.
pub fn local_date_short() -> String {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    format!("{:02}/{:02}", st.wDay, st.wMonth)
}

/// Return local date & time as `(year, month, day, hour, minute, second)`.
pub fn local_datetime() -> (i32, u32, u32, u32, u32, u32) {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        st.wYear as i32,
        st.wMonth as u32,
        st.wDay as u32,
        st.wHour as u32,
        st.wMinute as u32,
        st.wSecond as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_acpi_kelvin_and_cleans_gpu_name() {
        let hp = parse_thermal_kelvin(3222.0).unwrap();
        assert!((hp - 49.05).abs() < 0.1);
        let std_k = parse_thermal_kelvin(324.0).unwrap();
        assert!((std_k - 50.85).abs() < 0.1);
        assert!(parse_thermal_kelvin(0.0).is_none());
        assert_eq!(clean_gpu_name("NVIDIA RTX A1000 Laptop GPU"), "RTX A1000");
    }
}
