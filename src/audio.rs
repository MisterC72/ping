//! Safe Rust wrapper around `native/audio_native.cpp` (Windows Core Audio).

use std::collections::HashMap;

#[repr(C)]
struct DeviceInfo {
    id: *mut u16,
    name: *mut u16,
    is_capture: u8,
    is_default: u8,
}

#[repr(C)]
struct SessionInfo {
    process_id: u32,
    exe: *mut u16,
    name: *mut u16,
    device_id: *mut u16,
}

unsafe extern "C" {
    fn audio_refresh(
        devices: *mut *mut DeviceInfo,
        device_count: *mut u32,
        sessions: *mut *mut SessionInfo,
        session_count: *mut u32,
        error: *mut *mut u16,
    ) -> i32;
    fn audio_refresh_and_cache(
        devices: *mut *mut DeviceInfo,
        device_count: *mut u32,
        sessions: *mut *mut SessionInfo,
        session_count: *mut u32,
        cache_session_count: *mut u32,
        cache_device_count: *mut u32,
        error: *mut *mut u16,
    ) -> i32;
    fn audio_read_route(process_id: u32, device_id: *mut *mut u16, error: *mut *mut u16) -> i32;
    fn audio_route(process_id: u32, device_id: *const u16, error: *mut *mut u16) -> i32;
    fn audio_clear_route(process_id: u32, error: *mut *mut u16) -> i32;
    fn audio_set_device_volume(device_id: *const u16, level: f32, muted: i32, error: *mut *mut u16) -> i32;
    fn audio_get_device_volume(device_id: *const u16, level: *mut f32, muted: *mut i32, error: *mut *mut u16) -> i32;
    fn audio_set_process_volume(process_id: u32, level: f32, muted: i32, error: *mut *mut u16) -> i32;
    fn audio_cache_rebuild(session_count: *mut u32, device_count: *mut u32, error: *mut *mut u16) -> i32;
    fn audio_cache_session_pid(index: u32) -> u32;
    fn audio_cache_device_id(index: u32) -> *const u16;
    fn audio_cache_read_peaks(session_peaks: *mut f32, session_cap: u32, device_peaks: *mut f32, device_cap: u32);
    fn audio_cache_set_process_volume(process_id: u32, level: f32, muted: i32) -> i32;
    fn audio_monitor_capture(device_id: *const u16, error: *mut *mut u16) -> i32;
    fn audio_free_string(value: *mut u16);
    fn audio_free_devices(devices: *mut DeviceInfo, count: u32);
    fn audio_free_sessions(sessions: *mut SessionInfo, count: u32);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_capture: bool,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub process_id: u32,
    /// Executable file name, e.g. `msedge.exe`.
    pub exe: String,
    /// Friendly name (session display name or the executable's FileDescription).
    pub name: String,
    /// Persisted per-app output route, if any.
    pub device_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub devices: Vec<Device>,
    pub sessions: Vec<Session>,
}

impl Snapshot {
    pub fn output_devices(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| !d.is_capture)
    }

    pub fn input_devices(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| d.is_capture)
    }
}

unsafe fn wide_to_string(value: *const u16) -> String {
    if value.is_null() {
        return String::new();
    }
    let mut length = 0;
    while *value.add(length) != 0 {
        length += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(value, length))
}

unsafe fn take_error(error: *mut u16, fallback: &str) -> String {
    if error.is_null() {
        fallback.to_string()
    } else {
        let message = wide_to_string(error);
        audio_free_string(error);
        message
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

unsafe fn unpack_snapshot(
    devices: *mut DeviceInfo,
    device_count: u32,
    sessions: *mut SessionInfo,
    session_count: u32,
) -> Snapshot {
    let devices_out = (0..device_count)
        .map(|i| {
            let item = &*devices.add(i as usize);
            Device {
                id: wide_to_string(item.id),
                name: wide_to_string(item.name),
                is_capture: item.is_capture != 0,
                is_default: item.is_default != 0,
            }
        })
        .collect();
    let sessions_out = (0..session_count)
        .map(|i| {
            let item = &*sessions.add(i as usize);
            Session {
                process_id: item.process_id,
                exe: wide_to_string(item.exe),
                name: wide_to_string(item.name),
                device_id: (!item.device_id.is_null()).then(|| wide_to_string(item.device_id)),
            }
        })
        .collect();
    audio_free_devices(devices, device_count);
    audio_free_sessions(sessions, session_count);
    Snapshot { devices: devices_out, sessions: sessions_out }
}

/// Enumerates active devices and audio sessions (with persisted routes).
pub fn enumerate() -> Result<Snapshot, String> {
    unsafe {
        let mut devices = std::ptr::null_mut();
        let mut device_count = 0;
        let mut sessions = std::ptr::null_mut();
        let mut session_count = 0;
        let mut error = std::ptr::null_mut();
        let hr = audio_refresh(&mut devices, &mut device_count, &mut sessions, &mut session_count, &mut error);
        if hr < 0 {
            return Err(take_error(error, "Windows audio is unavailable."));
        }
        Ok(unpack_snapshot(devices, device_count, sessions, session_count))
    }
}

pub fn read_route(process_id: u32) -> Result<Option<String>, String> {
    unsafe {
        let mut device_id = std::ptr::null_mut();
        let mut error = std::ptr::null_mut();
        if audio_read_route(process_id, &mut device_id, &mut error) < 0 {
            return Err(take_error(error, "Could not read the persisted audio route."));
        }
        if device_id.is_null() {
            return Ok(None);
        }
        let value = wide_to_string(device_id);
        audio_free_string(device_id);
        Ok(Some(value))
    }
}

pub fn route(process_id: u32, device_id: &str) -> Result<(), String> {
    let id = wide(device_id);
    unsafe {
        let mut error = std::ptr::null_mut();
        if audio_route(process_id, id.as_ptr(), &mut error) < 0 {
            return Err(take_error(error, "Windows refused the route change."));
        }
    }
    Ok(())
}

/// Removes a per-app route so the process follows the Windows default device.
pub fn clear_route(process_id: u32) -> Result<(), String> {
    unsafe {
        let mut error = std::ptr::null_mut();
        if audio_clear_route(process_id, &mut error) < 0 {
            return Err(take_error(error, "Windows refused to clear the route."));
        }
    }
    Ok(())
}

pub fn set_device_volume(device_id: &str, level: f32, muted: bool) -> Result<(), String> {
    let id = wide(device_id);
    unsafe {
        let mut error = std::ptr::null_mut();
        if audio_set_device_volume(id.as_ptr(), level.clamp(0.0, 1.0), muted as i32, &mut error) < 0 {
            return Err(take_error(error, "Could not set device volume."));
        }
    }
    Ok(())
}

pub fn get_device_volume(device_id: &str) -> Result<(f32, bool), String> {
    let id = wide(device_id);
    unsafe {
        let mut level = 0.0f32;
        let mut muted = 0i32;
        let mut error = std::ptr::null_mut();
        if audio_get_device_volume(id.as_ptr(), &mut level, &mut muted, &mut error) < 0 {
            return Err(take_error(error, "Could not read device volume."));
        }
        Ok((level, muted != 0))
    }
}

/// Slow path: enumerates every session to find the process. Prefer [`MeterCache::set_process_volume`].
pub fn set_process_volume(process_id: u32, level: f32, muted: bool) -> Result<(), String> {
    unsafe {
        let mut error = std::ptr::null_mut();
        if audio_set_process_volume(process_id, level.clamp(0.0, 1.0), muted as i32, &mut error) < 0 {
            return Err(take_error(error, "Could not set application volume."));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct Peaks {
    /// Highest session peak per process id (0.0..=1.0, pre-volume).
    pub sessions: HashMap<u32, f32>,
    /// Endpoint peak per device id.
    pub devices: HashMap<String, f32>,
}

/// Holds live COM session/device objects (owned by the native layer) for cheap
/// peak-meter reads and volume changes. Must be used from a single thread.
#[derive(Default)]
pub struct MeterCache {
    pids: Vec<u32>,
    device_ids: Vec<String>,
    session_buffer: Vec<f32>,
    device_buffer: Vec<f32>,
}

impl MeterCache {
    /// Enumerates active devices/sessions and rebuilds the live COM cache in a single pass.
    pub fn refresh_and_rebuild(&mut self) -> Result<Snapshot, String> {
        unsafe {
            let mut devices = std::ptr::null_mut();
            let mut device_count = 0;
            let mut sessions = std::ptr::null_mut();
            let mut session_count = 0;
            let mut cache_session_count = 0;
            let mut cache_device_count = 0;
            let mut error = std::ptr::null_mut();
            let hr = audio_refresh_and_cache(
                &mut devices,
                &mut device_count,
                &mut sessions,
                &mut session_count,
                &mut cache_session_count,
                &mut cache_device_count,
                &mut error,
            );
            self.pids = (0..cache_session_count).map(|i| audio_cache_session_pid(i)).collect();
            self.device_ids = (0..cache_device_count).map(|i| wide_to_string(audio_cache_device_id(i))).collect();
            self.session_buffer = vec![0.0; self.pids.len()];
            self.device_buffer = vec![0.0; self.device_ids.len()];
            if hr < 0 {
                return Err(take_error(error, "Windows audio is unavailable."));
            }
            Ok(unpack_snapshot(devices, device_count, sessions, session_count))
        }
    }

    pub fn rebuild(&mut self) -> Result<(), String> {
        unsafe {
            let mut session_count = 0;
            let mut device_count = 0;
            let mut error = std::ptr::null_mut();
            let hr = audio_cache_rebuild(&mut session_count, &mut device_count, &mut error);
            self.pids = (0..session_count).map(|i| audio_cache_session_pid(i)).collect();
            self.device_ids = (0..device_count).map(|i| wide_to_string(audio_cache_device_id(i))).collect();
            self.session_buffer = vec![0.0; self.pids.len()];
            self.device_buffer = vec![0.0; self.device_ids.len()];
            if hr < 0 {
                return Err(take_error(error, "Could not cache audio sessions."));
            }
        }
        Ok(())
    }

    pub fn read(&mut self) -> Peaks {
        unsafe {
            audio_cache_read_peaks(
                self.session_buffer.as_mut_ptr(),
                self.session_buffer.len() as u32,
                self.device_buffer.as_mut_ptr(),
                self.device_buffer.len() as u32,
            );
        }
        let mut peaks = Peaks::default();
        for (pid, peak) in self.pids.iter().zip(&self.session_buffer) {
            let entry = peaks.sessions.entry(*pid).or_insert(0.0);
            *entry = entry.max(*peak);
        }
        for (id, peak) in self.device_ids.iter().zip(&self.device_buffer) {
            peaks.devices.insert(id.clone(), *peak);
        }
        peaks
    }

    /// Returns `false` when the process is not in the cache.
    pub fn set_process_volume(&self, process_id: u32, level: f32, muted: bool) -> bool {
        unsafe { audio_cache_set_process_volume(process_id, level.clamp(0.0, 1.0), muted as i32) == 0 }
    }

    /// Keeps a silent capture stream open so the mic endpoint meter reports levels.
    pub fn monitor_capture(&self, device_id: Option<&str>) -> Result<(), String> {
        let id = device_id.map(wide);
        unsafe {
            let mut error = std::ptr::null_mut();
            let ptr = id.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
            if audio_monitor_capture(ptr, &mut error) < 0 {
                return Err(take_error(error, "Could not monitor the microphone."));
            }
        }
        Ok(())
    }
}
