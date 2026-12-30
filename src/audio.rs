#[repr(C)]
struct DeviceInfo {
    id: *mut u16,
    name: *mut u16,
    is_capture: u8,
}

#[repr(C)]
struct SessionInfo {
    process_id: u32,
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
    fn audio_read_route(process_id: u32, device_id: *mut *mut u16, error: *mut *mut u16) -> i32;
    fn audio_route(process_id: u32, device_id: *const u16, error: *mut *mut u16) -> i32;
    fn audio_set_device_volume(
        device_id: *const u16,
        level: f32,
        muted: i32,
        error: *mut *mut u16,
    ) -> i32;
    fn audio_set_process_volume(
        process_id: u32,
        level: f32,
        muted: i32,
        error: *mut *mut u16,
    ) -> i32;
    fn audio_free_string(value: *mut u16);
    fn audio_free_devices(devices: *mut DeviceInfo, count: u32);
    fn audio_free_sessions(sessions: *mut SessionInfo, count: u32);
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_capture: bool,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub process_id: u32,
    pub name: String,
    pub device_id: Option<String>,
}

pub struct Audio {
    devices: Vec<Device>,
    sessions: Vec<Session>,
    error: Option<String>,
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
        let msg = wide_to_string(error);
        audio_free_string(error);
        msg
    }
}

impl Audio {
    pub fn new() -> Self {
        let mut result = Self {
            devices: vec![],
            sessions: vec![],
            error: None,
        };
        if let Err(error) = result.refresh() {
            result.error = Some(error);
        }
        result
    }

    pub fn output_devices(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| !d.is_capture)
    }

    pub fn input_devices(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| d.is_capture)
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        unsafe {
            let mut devices = std::ptr::null_mut();
            let mut device_count = 0;
            let mut sessions = std::ptr::null_mut();
            let mut session_count = 0;
            let mut error = std::ptr::null_mut();

            let hr = audio_refresh(
                &mut devices,
                &mut device_count,
                &mut sessions,
                &mut session_count,
                &mut error,
            );
            if hr < 0 {
                let message = take_error(error, "Windows audio is unavailable.");
                self.error = Some(message.clone());
                return Err(message);
            }

            self.devices = (0..device_count)
                .map(|i| {
                    let item = &*devices.add(i as usize);
                    Device {
                        id: wide_to_string(item.id),
                        name: wide_to_string(item.name),
                        is_capture: item.is_capture != 0,
                    }
                })
                .collect();

            self.sessions = (0..session_count)
                .map(|i| {
                    let item = &*sessions.add(i as usize);
                    Session {
                        process_id: item.process_id,
                        name: wide_to_string(item.name),
                        device_id: if item.device_id.is_null() {
                            None
                        } else {
                            Some(wide_to_string(item.device_id))
                        },
                    }
                })
                .collect();

            audio_free_devices(devices, device_count);
            audio_free_sessions(sessions, session_count);
            self.error = None;
            Ok(())
        }
    }

    pub fn read_route(&self, process_id: u32) -> Result<Option<String>, String> {
        unsafe {
            let mut device_id = std::ptr::null_mut();
            let mut error = std::ptr::null_mut();
            let hr = audio_read_route(process_id, &mut device_id, &mut error);
            if hr < 0 {
                return Err(take_error(error, "Could not read the persisted audio route."));
            }
            let result = if device_id.is_null() {
                None
            } else {
                let s = wide_to_string(device_id);
                audio_free_string(device_id);
                Some(s)
            };
            Ok(result)
        }
    }

    pub fn route(&self, process_id: u32, device_id: &str) -> Result<(), String> {
        unsafe {
            let wide: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
            let mut error = std::ptr::null_mut();
            let hr = audio_route(process_id, wide.as_ptr(), &mut error);
            if hr < 0 {
                return Err(take_error(error, "Windows refused the route change."));
            }
            Ok(())
        }
    }

    pub fn set_device_volume(&self, device_id: &str, level: f32, muted: bool) -> Result<(), String> {
        unsafe {
            let wide: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
            let mut error = std::ptr::null_mut();
            let hr = audio_set_device_volume(
                wide.as_ptr(),
                level.clamp(0.0, 1.0),
                if muted { 1 } else { 0 },
                &mut error,
            );
            if hr < 0 {
                return Err(take_error(error, "Could not set device volume."));
            }
            Ok(())
        }
    }

    pub fn set_process_volume(&self, process_id: u32, level: f32, muted: bool) -> Result<(), String> {
        unsafe {
            let mut error = std::ptr::null_mut();
            let hr = audio_set_process_volume(
                process_id,
                level.clamp(0.0, 1.0),
                if muted { 1 } else { 0 },
                &mut error,
            );
            if hr < 0 {
                return Err(take_error(error, "Could not set application volume."));
            }
            Ok(())
        }
    }
}
