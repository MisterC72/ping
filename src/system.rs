//! Windows shell integration: window show/hide, tray icon, global hotkeys and autostart.

use crate::engine::Controller;
use crate::model::Edit;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

// ---------------------------------------------------------------------------
// Window visibility (raw Win32 so it works even while eframe isn't repainting).
// ---------------------------------------------------------------------------
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

#[link(name = "user32")]
unsafe extern "system" {
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
}

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_RESTORE: i32 = 9;

pub fn capture_window(handle: &impl HasWindowHandle) {
    if let Ok(handle) = handle.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            MAIN_HWND.store(win32.hwnd.get(), Ordering::Relaxed);
        }
    }
}

pub fn has_window() -> bool {
    MAIN_HWND.load(Ordering::Relaxed) != 0
}

pub fn hide_window() {
    let hwnd = MAIN_HWND.load(Ordering::Relaxed);
    if hwnd != 0 {
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

pub fn show_window() {
    let hwnd = MAIN_HWND.load(Ordering::Relaxed);
    if hwnd != 0 {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn window_visible() -> bool {
    let hwnd = MAIN_HWND.load(Ordering::Relaxed);
    hwnd != 0 && unsafe { IsWindowVisible(hwnd) } != 0
}

fn reveal(controller: &Controller) {
    show_window();
    controller.set_ui_visible(true);
}

// ---------------------------------------------------------------------------
// App icon (generated, so no binary assets are needed).
// ---------------------------------------------------------------------------
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let center = (s - 1.0) / 2.0;
    let radius = s / 2.0 - 0.5;
    let bars = [(0.30, 0.62), (0.50, 0.30), (0.70, 0.50)]; // (x, knob y) as fractions
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32, y as f32);
            let dist = ((fx - center).powi(2) + (fy - center).powi(2)).sqrt();
            let coverage = (radius - dist + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let mut color = [106u8, 123, 255];
            for (bx, knob) in bars {
                let bar_x = bx * s;
                let in_track = (fx - bar_x).abs() <= s * 0.035 && fy >= s * 0.24 && fy <= s * 0.76;
                let in_knob = (fx - bar_x).abs() <= s * 0.09 && (fy - knob * s).abs() <= s * 0.06;
                if in_knob {
                    color = [255, 255, 255];
                } else if in_track {
                    color = [205, 212, 255];
                }
            }
            let i = ((y * size + x) * 4) as usize;
            rgba[i..i + 3].copy_from_slice(&color);
            rgba[i + 3] = (coverage * 255.0) as u8;
        }
    }
    rgba
}

// ---------------------------------------------------------------------------
// Tray icon. Lives in a thread-local because tray/menu objects are !Send and all
// of their callbacks run on the main (UI) thread.
// ---------------------------------------------------------------------------
struct TrayState {
    _icon: TrayIcon,
    mic_item: CheckMenuItem,
    master_item: CheckMenuItem,
}

thread_local! {
    static TRAY: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

pub fn create_tray(controller: Controller) -> Result<(), String> {
    let menu = Menu::new();
    let show_item = MenuItem::new("Show mixer", true, None);
    let mic_item = CheckMenuItem::new("Mute microphone", true, false, None);
    let master_item = CheckMenuItem::new("Mute master", true, false, None);
    let quit_item = MenuItem::new("Quit", true, None);
    menu.append_items(&[
        &show_item,
        &PredefinedMenuItem::separator(),
        &mic_item,
        &master_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ])
    .map_err(|e| e.to_string())?;

    let icon = Icon::from_rgba(icon_rgba(32), 32, 32).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Audio Router")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())?;

    let (show_id, mic_id, master_id, quit_id) = (
        show_item.id().clone(),
        mic_item.id().clone(),
        master_item.id().clone(),
        quit_item.id().clone(),
    );
    let menu_controller = controller.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == show_id {
            reveal(&menu_controller);
        } else if event.id == mic_id {
            menu_controller.edit(Edit::ToggleMicMute);
        } else if event.id == master_id {
            menu_controller.edit(Edit::ToggleMasterMute);
        } else if event.id == quit_id {
            quit(&menu_controller);
        }
    }));

    let click_controller = controller;
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
        | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => reveal(&click_controller),
        _ => {}
    }));

    TRAY.with(|t| {
        *t.borrow_mut() = Some(TrayState { _icon: tray, mic_item, master_item });
    });
    Ok(())
}

pub fn has_tray() -> bool {
    TRAY.with(|t| t.borrow().is_some())
}

/// Keeps the tray check marks in sync with the mixer state.
pub fn sync_tray(mic_muted: bool, master_muted: bool) {
    TRAY.with(|t| {
        if let Some(state) = t.borrow().as_ref() {
            if state.mic_item.is_checked() != mic_muted {
                state.mic_item.set_checked(mic_muted);
            }
            if state.master_item.is_checked() != master_muted {
                state.master_item.set_checked(master_muted);
            }
        }
    });
}

/// Saves, removes the tray icon and exits the process.
pub fn quit(controller: &Controller) -> ! {
    controller.shutdown();
    TRAY.with(|t| t.borrow_mut().take());
    std::process::exit(0);
}

// ---------------------------------------------------------------------------
// Global hotkeys.
// ---------------------------------------------------------------------------
pub const HOTKEYS: &[(&str, &str)] = &[
    ("Ctrl + Alt + M", "Toggle microphone mute"),
    ("Ctrl + Alt + Shift + M", "Toggle master mute"),
    ("Ctrl + Alt + ,", "Shift ChatMix toward Game"),
    ("Ctrl + Alt + .", "Shift ChatMix toward Chat"),
];

pub struct Hotkeys {
    _manager: GlobalHotKeyManager,
}

/// Registers the global hotkeys. Returns the manager plus labels of any hotkeys
/// that could not be registered (e.g. already taken by another app).
pub fn register_hotkeys(controller: Controller) -> Result<(Hotkeys, Vec<String>), String> {
    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let ctrl_alt = Modifiers::CONTROL | Modifiers::ALT;
    let bindings = [
        (HotKey::new(Some(ctrl_alt), Code::KeyM), Edit::ToggleMicMute, HOTKEYS[0].0),
        (HotKey::new(Some(ctrl_alt | Modifiers::SHIFT), Code::KeyM), Edit::ToggleMasterMute, HOTKEYS[1].0),
        (HotKey::new(Some(ctrl_alt), Code::Comma), Edit::NudgeChatMix(-0.1), HOTKEYS[2].0),
        (HotKey::new(Some(ctrl_alt), Code::Period), Edit::NudgeChatMix(0.1), HOTKEYS[3].0),
    ];
    let mut actions = Vec::new();
    let mut failed = Vec::new();
    for (hotkey, edit, label) in bindings {
        let id = hotkey.id();
        match manager.register(hotkey) {
            Ok(()) => actions.push((id, edit)),
            Err(_) => failed.push(label.to_string()),
        }
    }
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state != HotKeyState::Pressed {
            return;
        }
        if let Some((_, edit)) = actions.iter().find(|(id, _)| *id == event.id) {
            controller.edit(edit.clone());
        }
    }));
    Ok((Hotkeys { _manager: manager }, failed))
}

// ---------------------------------------------------------------------------
// Start with Windows (HKCU Run key).
// ---------------------------------------------------------------------------
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegSetKeyValueW(key: isize, sub_key: *const u16, value_name: *const u16, kind: u32, data: *const u16, size: u32) -> i32;
    fn RegDeleteKeyValueW(key: isize, sub_key: *const u16, value_name: *const u16) -> i32;
}

const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const REG_SZ: u32 = 1;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "AudioRouter";

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let name = wide(RUN_VALUE);
    let status = if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = wide(&format!("\"{}\" --minimized", exe.display()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr(),
                (command.len() * 2) as u32,
            )
        }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => 0,
            other => other,
        }
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("registry error {status}"))
    }
}
