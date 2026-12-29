//! Native in-panel Wi-Fi & Bluetooth discovery via dynamic `wlanapi.dll` / `BluetoothApis.dll`
//! (zero compile-time link errors, zero Windows corner flyouts).

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::window::to_wide;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_pct: u8,
    pub connected: bool,
}

#[derive(Debug, Clone)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct WlanInterfaceInfo {
    interface_guid: Guid,
    str_interface_description: [u16; 256],
    is_state: u32,
}

#[repr(C)]
struct WlanInterfaceInfoList {
    dw_number_of_items: u32,
    dw_index: u32,
    interface_info: [WlanInterfaceInfo; 1],
}

#[repr(C)]
struct Dot11Ssid {
    u_ssid_length: u32,
    uc_ssid: [u8; 32],
}

#[repr(C)]
struct WlanAvailableNetwork {
    str_profile_name: [u16; 256],
    dot11_ssid: Dot11Ssid,
    dot11_bss_type: u32,
    u_number_of_bssids: u32,
    b_network_connectable: i32,
    wlan_not_connectable_reason: u32,
    u_number_of_phy_types: u32,
    dot11_phy_types: [u32; 8],
    b_more_phy_types: i32,
    wlan_signal_quality: u32,
    b_security_enabled: i32,
    dot11_default_auth_algorithm: u32,
    dot11_default_cipher_algorithm: u32,
    dw_flags: u32,
    dw_reserved: u32,
}

#[repr(C)]
struct WlanAvailableNetworkList {
    dw_number_of_items: u32,
    dw_index: u32,
    network: [WlanAvailableNetwork; 1],
}

type WlanOpenHandleFn = unsafe extern "system" fn(u32, *mut std::ffi::c_void, *mut u32, *mut isize) -> u32;
type WlanCloseHandleFn = unsafe extern "system" fn(isize, *mut std::ffi::c_void) -> u32;
type WlanEnumInterfacesFn =
    unsafe extern "system" fn(isize, *mut std::ffi::c_void, *mut *mut WlanInterfaceInfoList) -> u32;
type WlanGetAvailableNetworkListFn = unsafe extern "system" fn(
    isize,
    *const Guid,
    u32,
    *mut std::ffi::c_void,
    *mut *mut WlanAvailableNetworkList,
) -> u32;
type WlanFreeMemoryFn = unsafe extern "system" fn(*mut std::ffi::c_void);
type WlanScanFn = unsafe extern "system" fn(
    isize,
    *const Guid,
    *const std::ffi::c_void,
    *const std::ffi::c_void,
    *mut std::ffi::c_void,
) -> u32;
type WlanQueryInterfaceFn = unsafe extern "system" fn(
    isize,
    *const Guid,
    u32,
    *mut std::ffi::c_void,
    *mut u32,
    *mut *mut std::ffi::c_void,
    *mut u32,
) -> u32;

const WLAN_INTF_OPCODE_RADIO_STATE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
struct WlanPhyRadioState {
    dw_phy_index: u32,
    dot11_software_radio_state: u32,
    dot11_hardware_radio_state: u32,
}

#[repr(C)]
struct WlanRadioState {
    dw_number_of_phys: u32,
    phy_radio_state: [WlanPhyRadioState; 64],
}

/// Check if at least one Wi-Fi radio is software & hardware enabled.
pub fn is_wifi_enabled() -> bool {
    unsafe {
        let hmod = LoadLibraryW(to_wide("wlanapi.dll").as_ptr());
        if hmod.is_null() {
            return false;
        }
        let (Some(p_open), Some(p_close), Some(p_enum), Some(p_query), Some(p_free)) = (
            GetProcAddress(hmod, b"WlanOpenHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanCloseHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanEnumInterfaces\0".as_ptr()),
            GetProcAddress(hmod, b"WlanQueryInterface\0".as_ptr()),
            GetProcAddress(hmod, b"WlanFreeMemory\0".as_ptr()),
        ) else {
            return false;
        };
        let open_fn: WlanOpenHandleFn = std::mem::transmute(p_open);
        let close_fn: WlanCloseHandleFn = std::mem::transmute(p_close);
        let enum_fn: WlanEnumInterfacesFn = std::mem::transmute(p_enum);
        let query_fn: WlanQueryInterfaceFn = std::mem::transmute(p_query);
        let free_fn: WlanFreeMemoryFn = std::mem::transmute(p_free);

        let mut negotiated: u32 = 0;
        let mut handle: isize = 0;
        if open_fn(2, null_mut(), &mut negotiated, &mut handle) != 0 {
            return false;
        }
        let mut enabled = false;
        let mut found_iface = false;
        let mut if_list: *mut WlanInterfaceInfoList = null_mut();
        if enum_fn(handle, null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).dw_number_of_items as usize;
            let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
            for info in infos {
                found_iface = true;
                let mut data_size: u32 = 0;
                let mut data_ptr: *mut std::ffi::c_void = null_mut();
                let mut opcode_type: u32 = 0;
                if query_fn(
                    handle,
                    &info.interface_guid,
                    WLAN_INTF_OPCODE_RADIO_STATE,
                    null_mut(),
                    &mut data_size,
                    &mut data_ptr,
                    &mut opcode_type,
                ) == 0
                    && !data_ptr.is_null()
                {
                    let rs = &*(data_ptr as *const WlanRadioState);
                    let n = (rs.dw_number_of_phys as usize).min(64);
                    for i in 0..n {
                        let st = rs.phy_radio_state[i];
                        if st.dot11_software_radio_state == 1 && st.dot11_hardware_radio_state == 1 {
                            enabled = true;
                        }
                    }
                    free_fn(data_ptr);
                } else if info.is_state == 1 {
                    enabled = true;
                }
            }
            free_fn(if_list as *mut _);
        }
        close_fn(handle, null_mut());
        if found_iface { enabled } else { false }
    }
}

/// Trigger an asynchronous active RF scan on all Wi-Fi interfaces via `wlanapi.dll` (`WlanScan`).
/// Windows populates nearby SSIDs within ~1–2 seconds without blocking the UI thread.
pub fn trigger_wifi_scan() {
    unsafe {
        let hmod = LoadLibraryW(to_wide("wlanapi.dll").as_ptr());
        if hmod.is_null() {
            return;
        }
        let (Some(p_open), Some(p_close), Some(p_enum), Some(p_scan), Some(p_free)) = (
            GetProcAddress(hmod, b"WlanOpenHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanCloseHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanEnumInterfaces\0".as_ptr()),
            GetProcAddress(hmod, b"WlanScan\0".as_ptr()),
            GetProcAddress(hmod, b"WlanFreeMemory\0".as_ptr()),
        ) else {
            return;
        };
        let open_fn: WlanOpenHandleFn = std::mem::transmute(p_open);
        let close_fn: WlanCloseHandleFn = std::mem::transmute(p_close);
        let enum_fn: WlanEnumInterfacesFn = std::mem::transmute(p_enum);
        let scan_fn: WlanScanFn = std::mem::transmute(p_scan);
        let free_fn: WlanFreeMemoryFn = std::mem::transmute(p_free);

        let mut negotiated: u32 = 0;
        let mut handle: isize = 0;
        if open_fn(2, null_mut(), &mut negotiated, &mut handle) != 0 {
            return;
        }
        let mut if_list: *mut WlanInterfaceInfoList = null_mut();
        if enum_fn(handle, null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).dw_number_of_items as usize;
            let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
            for info in infos {
                let _ = scan_fn(handle, &info.interface_guid, null(), null(), null_mut());
            }
            free_fn(if_list as *mut _);
        }
        close_fn(handle, null_mut());
    }
}

/// Toggle Wi-Fi radio ON/OFF via Windows 11 WinRT Radio API (no admin required, matches Quick Settings).
pub fn set_wifi_enabled(enable: bool) {
    toggle_winrt_radio("WiFi", enable);
}

fn toggle_winrt_radio(kind: &str, enable: bool) {
    let target = if enable { "On" } else { "Off" };
    let script = format!(
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
         $null = [Windows.Devices.Radios.Radio,Windows.Devices.Radios,ContentType=WindowsRuntime]; \
         $null = [Windows.Devices.Radios.RadioState,Windows.Devices.Radios,ContentType=WindowsRuntime]; \
         $null = [Windows.Devices.Radios.RadioAccessStatus,Windows.Devices.Radios,ContentType=WindowsRuntime]; \
         $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]; \
         $accOp = [Windows.Devices.Radios.Radio]::RequestAccessAsync(); \
         $null = $asTask.MakeGenericMethod([Windows.Devices.Radios.RadioAccessStatus]).Invoke($null, @($accOp)).GetAwaiter().GetResult(); \
         $op = [Windows.Devices.Radios.Radio]::GetRadiosAsync(); \
         $radios = $asTask.MakeGenericMethod([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]).Invoke($null, @($op)).GetAwaiter().GetResult(); \
         $r = $radios | Where-Object {{ $_.Kind -eq '{kind}' }} | Select-Object -First 1; \
         if ($r) {{ \
             $stOp = $r.SetStateAsync([Windows.Devices.Radios.RadioState]::{target}); \
             $null = $asTask.MakeGenericMethod([Windows.Devices.Radios.RadioAccessStatus]).Invoke($null, @($stOp)).GetAwaiter().GetResult(); \
         }}"
    );
    let _ = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Fast native Wi-Fi status summary: `(enabled, signal_pct, connected_ssid)`.
pub fn wifi_status_summary() -> (bool, u8, Option<String>) {
    if !is_wifi_enabled() {
        return (false, 0, None);
    }
    let nets = scan_wifi_connected_fast();
    if let Some(conn) = nets.into_iter().find(|n| n.connected) {
        (true, conn.signal_pct, Some(conn.ssid))
    } else {
        (true, 0, None)
    }
}

/// Fast native Bluetooth status summary: `(enabled, any_device_connected)`.
pub fn bt_status_summary() -> (bool, bool) {
    if !is_bt_enabled() {
        return (false, false);
    }
    let any_conn = scan_bluetooth_devices().iter().any(|d| d.connected);
    (true, any_conn)
}

#[repr(C)]
struct BluetoothFindRadioParams {
    dw_size: u32,
}

type BtFindFirstRadioFn =
    unsafe extern "system" fn(*const BluetoothFindRadioParams, *mut isize) -> isize;
type BtFindRadioCloseFn = unsafe extern "system" fn(isize) -> i32;

/// Check if an active Bluetooth radio is currently available.
pub fn is_bt_enabled() -> bool {
    unsafe {
        let hmod = LoadLibraryW(to_wide("BluetoothApis.dll").as_ptr());
        if hmod.is_null() {
            return false;
        }
        let (Some(p_first), Some(p_close)) = (
            GetProcAddress(hmod, b"BluetoothFindFirstRadio\0".as_ptr()),
            GetProcAddress(hmod, b"BluetoothFindRadioClose\0".as_ptr()),
        ) else {
            return false;
        };
        let first_fn: BtFindFirstRadioFn = std::mem::transmute(p_first);
        let close_fn: BtFindRadioCloseFn = std::mem::transmute(p_close);
        let params = BluetoothFindRadioParams {
            dw_size: std::mem::size_of::<BluetoothFindRadioParams>() as u32,
        };
        let mut h_radio: isize = 0;
        let find_handle = first_fn(&params, &mut h_radio);
        if find_handle != 0 && find_handle != -1 {
            if h_radio != 0 && h_radio != -1 {
                windows_sys::Win32::Foundation::CloseHandle(h_radio as _);
            }
            close_fn(find_handle);
            true
        } else {
            false
        }
    }
}

/// Toggle Bluetooth radio ON/OFF quietly via WinRT Radio API (no console flash).
pub fn set_bt_enabled(enable: bool) {
    toggle_winrt_radio("Bluetooth", enable);
}

/// Fast `wlanapi.dll`-only query for background status polling (no subprocess).
fn scan_wifi_connected_fast() -> Vec<WifiNetwork> {
    let mut best: HashMap<String, WifiNetwork> = HashMap::new();
    unsafe {
        let hmod = LoadLibraryW(to_wide("wlanapi.dll").as_ptr());
        if hmod.is_null() {
            return Vec::new();
        }
        let (Some(p_open), Some(p_close), Some(p_enum), Some(p_avail), Some(p_free)) = (
            GetProcAddress(hmod, b"WlanOpenHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanCloseHandle\0".as_ptr()),
            GetProcAddress(hmod, b"WlanEnumInterfaces\0".as_ptr()),
            GetProcAddress(hmod, b"WlanGetAvailableNetworkList\0".as_ptr()),
            GetProcAddress(hmod, b"WlanFreeMemory\0".as_ptr()),
        ) else {
            return Vec::new();
        };
        let open_fn: WlanOpenHandleFn = std::mem::transmute(p_open);
        let close_fn: WlanCloseHandleFn = std::mem::transmute(p_close);
        let enum_fn: WlanEnumInterfacesFn = std::mem::transmute(p_enum);
        let avail_fn: WlanGetAvailableNetworkListFn = std::mem::transmute(p_avail);
        let free_fn: WlanFreeMemoryFn = std::mem::transmute(p_free);

        let mut negotiated: u32 = 0;
        let mut handle: isize = 0;
        if open_fn(2, null_mut(), &mut negotiated, &mut handle) != 0 {
            return Vec::new();
        }

        let mut if_list: *mut WlanInterfaceInfoList = null_mut();
        if enum_fn(handle, null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).dw_number_of_items as usize;
            let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
            for info in infos {
                let mut net_list: *mut WlanAvailableNetworkList = null_mut();
                if avail_fn(handle, &info.interface_guid, 0, null_mut(), &mut net_list) == 0
                    && !net_list.is_null()
                {
                    let n_count = (*net_list).dw_number_of_items as usize;
                    let nets = std::slice::from_raw_parts((*net_list).network.as_ptr(), n_count);
                    for net in nets {
                        let slen = (net.dot11_ssid.u_ssid_length as usize).min(32);
                        if slen == 0 {
                            continue;
                        }
                        let ssid = String::from_utf8_lossy(&net.dot11_ssid.uc_ssid[..slen])
                            .trim()
                            .to_string();
                        if ssid.is_empty() {
                            continue;
                        }
                        let connected = (net.dw_flags & 1) != 0; // WLAN_AVAILABLE_NETWORK_CONNECTED
                        let sig = net.wlan_signal_quality.min(100) as u8;
                        let entry = best.entry(ssid.clone()).or_insert(WifiNetwork {
                            ssid,
                            signal_pct: sig,
                            connected,
                        });
                        if connected {
                            entry.connected = true;
                        }
                        if sig > entry.signal_pct {
                            entry.signal_pct = sig;
                        }
                    }
                    free_fn(net_list as *mut _);
                }
            }
            free_fn(if_list as *mut _);
        }
        close_fn(handle, null_mut());
    }

    best.into_values().collect()
}

/// Scan all nearby Wi-Fi networks by combining `wlanapi.dll` connection state with
/// `netsh wlan show networks mode=bssid` (shows full nearby SSID list including unsaved networks).
pub fn scan_wifi_networks() -> Vec<WifiNetwork> {
    let mut best: HashMap<String, WifiNetwork> = HashMap::new();
    for net in scan_wifi_connected_fast() {
        best.insert(net.ssid.clone(), net);
    }

    if let Ok(output) = std::process::Command::new("netsh")
        .args(["wlan", "show", "networks", "mode=bssid"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        for (ssid, sig) in parse_netsh_networks(&stdout) {
            let entry = best.entry(ssid.clone()).or_insert(WifiNetwork {
                ssid,
                signal_pct: sig,
                connected: false,
            });
            if sig > entry.signal_pct {
                entry.signal_pct = sig;
            }
        }
    }

    let mut out: Vec<WifiNetwork> = best.into_values().collect();
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal_pct.cmp(&a.signal_pct))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    out
}

/// Parse `netsh wlan show networks mode=bssid` output into deduplicated `(ssid, max_signal_pct)`.
pub fn parse_netsh_networks(output: &str) -> Vec<(String, u8)> {
    let mut best: HashMap<String, u8> = HashMap::new();
    let mut current_ssid: Option<String> = None;

    for raw in output.lines() {
        let line = raw.trim();
        if line.starts_with("SSID ") {
            if let Some((_, rhs)) = line.split_once(':') {
                let ssid = rhs.trim();
                if ssid.is_empty() {
                    current_ssid = None;
                } else {
                    let s = ssid.to_string();
                    best.entry(s.clone()).or_insert(0);
                    current_ssid = Some(s);
                }
            }
            continue;
        }
        if let Some((_lhs, rhs)) = line.split_once(':') {
            // Locale-independent match: matches "Signal : 95%" in any Windows UI language
            // while ignoring lines like "Channel Utilization : 5 (1 %)".
            if let Some(num_str) = rhs.trim().strip_suffix('%') {
                let num_str = num_str.trim();
                if !num_str.is_empty() && num_str.bytes().all(|b| b.is_ascii_digit()) {
                    if let Some(ssid) = current_ssid.as_ref() {
                        if let Ok(val) = num_str.parse::<u8>() {
                            let clamped = val.min(100);
                            let entry = best.entry(ssid.clone()).or_insert(0);
                            if clamped > *entry {
                                *entry = clamped;
                            }
                        }
                    }
                }
            }
        }
    }

    best.into_iter().collect()
}

/// Connect to a saved Wi-Fi profile quietly via `netsh` (no console flash).
/// Returns `true` if `netsh` succeeded, `false` if the network requires setup/password.
pub fn wifi_connect(ssid: &str) -> bool {
    std::process::Command::new("netsh")
        .args(["wlan", "connect", &format!("name={ssid}")])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Disconnect current Wi-Fi quietly via `netsh` (no console flash).
pub fn wifi_disconnect() {
    let _ = std::process::Command::new("netsh")
        .args(["wlan", "disconnect"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[repr(C)]
struct SystemTimeRaw {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[repr(C)]
struct BluetoothDeviceSearchParams {
    dw_size: u32,
    f_return_authenticated: i32,
    f_return_remembered: i32,
    f_return_unknown: i32,
    f_return_connected: i32,
    f_issue_inquiry: i32,
    c_timeout_multiplier: u8,
    h_radio: isize,
}

#[repr(C)]
struct BluetoothDeviceInfo {
    dw_size: u32,
    address: u64,
    ul_class_of_device: u32,
    f_connected: i32,
    f_remembered: i32,
    f_authenticated: i32,
    st_last_seen: SystemTimeRaw,
    st_last_used: SystemTimeRaw,
    sz_name: [u16; 248],
}

type BtFindFirstFn =
    unsafe extern "system" fn(*const BluetoothDeviceSearchParams, *mut BluetoothDeviceInfo) -> isize;
type BtFindNextFn = unsafe extern "system" fn(isize, *mut BluetoothDeviceInfo) -> i32;
type BtFindCloseFn = unsafe extern "system" fn(isize) -> i32;

/// List paired/connected Bluetooth devices via dynamic `BluetoothApis.dll`.
pub fn scan_bluetooth_devices() -> Vec<BtDevice> {
    let mut out = Vec::new();
    unsafe {
        let hmod = LoadLibraryW(to_wide("BluetoothApis.dll").as_ptr());
        if hmod.is_null() {
            return out;
        }
        let (Some(p_first), Some(p_next), Some(p_close)) = (
            GetProcAddress(hmod, b"BluetoothFindFirstDevice\0".as_ptr()),
            GetProcAddress(hmod, b"BluetoothFindNextDevice\0".as_ptr()),
            GetProcAddress(hmod, b"BluetoothFindDeviceClose\0".as_ptr()),
        ) else {
            return out;
        };
        let first_fn: BtFindFirstFn = std::mem::transmute(p_first);
        let next_fn: BtFindNextFn = std::mem::transmute(p_next);
        let close_fn: BtFindCloseFn = std::mem::transmute(p_close);

        let params = BluetoothDeviceSearchParams {
            dw_size: std::mem::size_of::<BluetoothDeviceSearchParams>() as u32,
            f_return_authenticated: 1,
            f_return_remembered: 1,
            f_return_unknown: 0,
            f_return_connected: 1,
            f_issue_inquiry: 0, // instant cached list, never stalls UI
            c_timeout_multiplier: 1,
            h_radio: 0,
        };
        let mut info: BluetoothDeviceInfo = std::mem::zeroed();
        info.dw_size = std::mem::size_of::<BluetoothDeviceInfo>() as u32;

        let handle = first_fn(&params, &mut info);
        if handle != 0 && handle != -1 {
            loop {
                let len = info
                    .sz_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.sz_name.len());
                let name = String::from_utf16_lossy(&info.sz_name[..len]).trim().to_string();
                if !name.is_empty() {
                    out.push(BtDevice {
                        name,
                        connected: info.f_connected != 0,
                    });
                }
                if next_fn(handle, &mut info) == 0 {
                    break;
                }
            }
            close_fn(handle);
        }
    }
    let _ = null::<u8>();
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netsh_networks_dedup_and_skips_hidden() {
        let sample = "\
Interface name : Wi-Fi
There are 4 networks currently visible.

SSID 1 :
    BSSID 1 : e2:19:54:ee:e0:55
         Signal : 29%

SSID 2 : CoffeeShop_WiFi
    BSSID 1 : e0:19:54:ee:e0:55
         Signal : 31%
    BSSID 2 : c8:98:28:44:20:15
         Signal : 82%
         Channel Utilization : 5 (1 %)

SSID 3 : HomeWiFi_5G
    BSSID 1 : 24:0b:2b:12:5e:bd
         Signal : 95%
    BSSID 2 : 24:0b:2b:12:5e:bc
         Signal : 98%

SSID 4 : Berlin_Guest
    BSSID 1 : 10:20:30:40:50:60
         Signalstärke : 74%
";
        let mut parsed = parse_netsh_networks(sample);
        parsed.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            parsed,
            vec![
                ("Berlin_Guest".to_string(), 74),
                ("CoffeeShop_WiFi".to_string(), 82),
                ("HomeWiFi_5G".to_string(), 98),
            ]
        );
    }
}
