//! Zero-bloat global media and native Core Audio master volume controls.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};

use crate::window::to_wide;

fn tap_key(vk: u16) {
    unsafe {
        keybd_event(vk as u8, 0, 0, 0);
        keybd_event(vk as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

pub fn media_play_pause() {
    tap_key(VK_MEDIA_PLAY_PAUSE);
}

pub fn media_next() {
    tap_key(VK_MEDIA_NEXT_TRACK);
}

pub fn media_prev() {
    tap_key(VK_MEDIA_PREV_TRACK);
}

pub fn volume_down() {
    tap_key(VK_VOLUME_DOWN);
}

pub fn volume_mute() {
    tap_key(VK_VOLUME_MUTE);
}

pub fn volume_up() {
    tap_key(VK_VOLUME_UP);
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid {
    data1: 0xBCDE_0395,
    data2: 0xE52F,
    data3: 0x467C,
    data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
};

const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid {
    data1: 0xA956_64D2,
    data2: 0x9614,
    data3: 0x4F35,
    data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
};

const IID_IAUDIO_ENDPOINT_VOLUME: Guid = Guid {
    data1: 0x5CDF_2C82,
    data2: 0x841E,
    data3: 0x4546,
    data4: [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
};

type CoInitializeExFn = unsafe extern "system" fn(*mut c_void, u32) -> i32;
type CoCreateInstanceFn =
    unsafe extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut *mut c_void) -> i32;

type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type GetDefaultAudioEndpointFn =
    unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32;
type ActivateFn =
    unsafe extern "system" fn(*mut c_void, *const Guid, u32, *mut c_void, *mut *mut c_void) -> i32;
type SetMasterVolumeScalarFn = unsafe extern "system" fn(*mut c_void, f32, *const Guid) -> i32;
type GetMasterVolumeScalarFn = unsafe extern "system" fn(*mut c_void, *mut f32) -> i32;
type SetMuteFn = unsafe extern "system" fn(*mut c_void, i32, *const Guid) -> i32;
type GetMuteFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;

unsafe fn vtable_entry(obj: *mut c_void, idx: usize) -> *const c_void {
    let vt = *(obj as *const *const *const c_void);
    *vt.add(idx)
}

unsafe fn com_release(obj: *mut c_void) {
    if !obj.is_null() {
        let release: ReleaseFn = std::mem::transmute(vtable_entry(obj, 2));
        release(obj);
    }
}

fn with_endpoint_volume<F, R>(f: F) -> Option<R>
where
    F: FnOnce(*mut c_void) -> Option<R>,
{
    unsafe {
        let ole = LoadLibraryW(to_wide("ole32.dll").as_ptr());
        if ole.is_null() {
            return None;
        }
        let p_init = GetProcAddress(ole, b"CoInitializeEx\0".as_ptr())?;
        let p_create = GetProcAddress(ole, b"CoCreateInstance\0".as_ptr())?;
        let co_init: CoInitializeExFn = std::mem::transmute(p_init);
        let co_create: CoCreateInstanceFn = std::mem::transmute(p_create);

        // COINIT_APARTMENTTHREADED = 2; accept S_OK (0), S_FALSE (1), RPC_E_CHANGED_MODE (0x80010106)
        let hr_init = co_init(null_mut(), 2);
        if hr_init != 0 && hr_init != 1 && hr_init != -2147417850 {
            return None;
        }

        let mut enumerator: *mut c_void = null_mut();
        let hr = co_create(
            &CLSID_MM_DEVICE_ENUMERATOR,
            null_mut(),
            23, // CLSCTX_ALL
            &IID_IMM_DEVICE_ENUMERATOR,
            &mut enumerator,
        );
        if hr != 0 || enumerator.is_null() {
            return None;
        }

        let mut device: *mut c_void = null_mut();
        let get_default: GetDefaultAudioEndpointFn =
            std::mem::transmute(vtable_entry(enumerator, 4));
        let hr_dev = get_default(enumerator, 0 /* eRender */, 1 /* eMultimedia */, &mut device);
        if hr_dev != 0 || device.is_null() {
            com_release(enumerator);
            return None;
        }

        let mut endpoint_vol: *mut c_void = null_mut();
        let activate: ActivateFn = std::mem::transmute(vtable_entry(device, 3));
        let hr_act = activate(
            device,
            &IID_IAUDIO_ENDPOINT_VOLUME,
            23, // CLSCTX_ALL
            null_mut(),
            &mut endpoint_vol,
        );
        let result = if hr_act == 0 && !endpoint_vol.is_null() {
            let r = f(endpoint_vol);
            com_release(endpoint_vol);
            r
        } else {
            None
        };

        com_release(device);
        com_release(enumerator);
        result
    }
}

/// Read live master output volume percentage (`0..=100`) and mute state via Core Audio COM.
pub fn get_audio_state() -> (u8, bool) {
    with_endpoint_volume(|vol| unsafe {
        let get_scalar: GetMasterVolumeScalarFn = std::mem::transmute(vtable_entry(vol, 9));
        let get_mute: GetMuteFn = std::mem::transmute(vtable_entry(vol, 15));
        let mut level: f32 = 0.0;
        let mut muted: i32 = 0;
        if get_scalar(vol, &mut level) != 0 {
            return None;
        }
        let _ = get_mute(vol, &mut muted);
        let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
        Some((pct, muted != 0))
    })
    .unwrap_or((50, false))
}

/// Set master output volume percentage (`0..=100`). Unmutes automatically if `pct > 0`.
pub fn set_master_volume_pct(pct: u8) {
    let clamped = pct.min(100);
    let ok = with_endpoint_volume(|vol| unsafe {
        let set_scalar: SetMasterVolumeScalarFn = std::mem::transmute(vtable_entry(vol, 7));
        let hr = set_scalar(vol, clamped as f32 / 100.0, null());
        if clamped > 0 {
            let set_mute: SetMuteFn = std::mem::transmute(vtable_entry(vol, 14));
            let _ = set_mute(vol, 0, null());
        }
        Some(hr == 0)
    })
    .unwrap_or(false);
    if !ok {
        if clamped == 0 {
            volume_mute();
        }
    }
}

/// Toggle master audio mute and return the new muted state.
pub fn toggle_master_mute() -> bool {
    with_endpoint_volume(|vol| unsafe {
        let get_mute: GetMuteFn = std::mem::transmute(vtable_entry(vol, 15));
        let set_mute: SetMuteFn = std::mem::transmute(vtable_entry(vol, 14));
        let mut muted: i32 = 0;
        let _ = get_mute(vol, &mut muted);
        let next = if muted != 0 { 0 } else { 1 };
        if set_mute(vol, next, null()) == 0 {
            Some(next != 0)
        } else {
            None
        }
    })
    .unwrap_or_else(|| {
        volume_mute();
        false
    })
}
