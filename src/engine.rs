//! Background audio engine.
//!
//! Owns all Windows audio side effects (routing, volumes, meters) on a dedicated
//! thread so routing keeps working while the window is hidden in the tray.
//! The UI and hotkey/tray handlers mutate the shared config through
//! [`Controller::edit`], and the engine reconciles Windows state to match.

use crate::audio::{self, MeterCache, Peaks, Snapshot};
use crate::model::{endpoint_ids_match, group_sessions, resolve_device, ChannelKind, Edit, MixerConfig};
use crate::system;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const METER_INTERVAL: Duration = Duration::from_millis(33);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(750);

/// State shared between the engine thread and the UI.
pub struct Shared {
    pub config: MixerConfig,
    pub snapshot: Snapshot,
    /// Channel id -> device actually in use (after fallback resolution).
    pub effective_devices: HashMap<String, Option<String>>,
    pub peaks: Peaks,
    pub status: String,
    pub error: Option<String>,
    pub last_refresh: Option<Instant>,
    config_dirty: bool,
}

/// Owned copy of [`Shared`] for drawing a frame.
#[derive(Clone)]
pub struct View {
    pub config: MixerConfig,
    pub snapshot: Snapshot,
    pub effective_devices: HashMap<String, Option<String>>,
    pub peaks: Peaks,
    pub status: String,
    pub error: Option<String>,
    pub last_refresh: Option<Instant>,
}

impl View {
    pub fn effective_device(&self, channel_id: &str) -> Option<&str> {
        self.effective_devices.get(channel_id).and_then(|d| d.as_deref())
    }
}

enum Command {
    Refresh,
    Edit(Edit),
    Shutdown,
}

/// Cheap, cloneable, thread-safe handle used by the UI, tray and hotkeys.
#[derive(Clone)]
pub struct Controller {
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Command>,
    ui_visible: Arc<AtomicBool>,
    ctx: egui::Context,
}

impl Controller {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self) -> View {
        let s = self.lock();
        View {
            config: s.config.clone(),
            snapshot: s.snapshot.clone(),
            effective_devices: s.effective_devices.clone(),
            peaks: s.peaks.clone(),
            status: s.status.clone(),
            error: s.error.clone(),
            last_refresh: s.last_refresh,
        }
    }

    /// Applies an edit to the shared config immediately and asks the engine to
    /// reconcile Windows audio state.
    pub fn edit(&self, edit: Edit) {
        {
            let mut s = self.lock();
            let devices = s.snapshot.devices.clone();
            s.config.apply(&edit, &devices);
            s.config_dirty = true;
        }
        let _ = self.tx.send(Command::Edit(edit));
        self.ctx.request_repaint();
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(Command::Refresh);
    }

    pub fn set_status(&self, status: impl Into<String>) {
        self.lock().status = status.into();
        self.ctx.request_repaint();
    }

    pub fn set_ui_visible(&self, visible: bool) {
        if self.ui_visible.swap(visible, Ordering::Relaxed) != visible {
            // Wake the engine so it starts/stops meter polling immediately.
            let _ = self.tx.send(Command::Refresh);
        }
    }

    /// Saves the config synchronously and stops the engine thread.
    pub fn shutdown(&self) {
        let config = self.lock().config.clone();
        config.save();
        let _ = self.tx.send(Command::Shutdown);
    }
}

pub fn start(config: MixerConfig, ctx: egui::Context, ui_visible: bool) -> Controller {
    let shared = Arc::new(Mutex::new(Shared {
        config,
        snapshot: Snapshot::default(),
        effective_devices: HashMap::new(),
        peaks: Peaks::default(),
        status: "Starting audio engine…".into(),
        error: None,
        last_refresh: None,
        config_dirty: false,
    }));
    let (tx, rx) = mpsc::channel();
    let visible = Arc::new(AtomicBool::new(ui_visible));
    let engine = Engine {
        shared: shared.clone(),
        rx,
        ui_visible: visible.clone(),
        ctx: ctx.clone(),
        cache: MeterCache::default(),
        routes: HashMap::new(),
        applied_volumes: HashMap::new(),
        applied_mic: None,
        last_assignments: HashMap::new(),
        effective: HashMap::new(),
        monitored_mic: None,
        last_save: Instant::now(),
        meters_active: false,
    };
    std::thread::Builder::new()
        .name("audio-engine".into())
        .spawn(move || engine.run())
        .expect("failed to spawn audio engine thread");
    Controller { shared, tx, ui_visible: visible, ctx }
}

struct Engine {
    shared: Arc<Mutex<Shared>>,
    rx: Receiver<Command>,
    ui_visible: Arc<AtomicBool>,
    ctx: egui::Context,
    cache: MeterCache,
    /// Actual persisted route per pid (from the last enumeration plus our own writes).
    routes: HashMap<u32, Option<String>>,
    applied_volumes: HashMap<u32, (f32, bool)>,
    applied_mic: Option<(String, f32, bool)>,
    last_assignments: HashMap<String, String>,
    effective: HashMap<String, Option<String>>,
    monitored_mic: Option<String>,
    last_save: Instant,
    meters_active: bool,
}

impl Engine {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(mut self) {
        let mut next_refresh = Instant::now();
        loop {
            let visible = self.ui_visible.load(Ordering::Relaxed);
            let until_refresh = next_refresh.saturating_duration_since(Instant::now());
            let timeout = if visible { until_refresh.min(METER_INTERVAL) } else { until_refresh };

            let mut commands = Vec::new();
            match self.rx.recv_timeout(timeout) {
                Ok(cmd) => commands.push(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            while let Ok(cmd) = self.rx.try_recv() {
                commands.push(cmd);
            }

            let mut reconcile = false;
            let mut refresh = false;
            for cmd in commands {
                match cmd {
                    Command::Refresh => refresh = true,
                    Command::Edit(edit) => {
                        reconcile = true;
                        if let Edit::SetStartWithWindows(enabled) = edit {
                            if let Err(e) = system::set_autostart(enabled) {
                                self.lock().status = format!("Could not update Start with Windows: {e}");
                            }
                        }
                    }
                    Command::Shutdown => {
                        let _ = self.cache.monitor_capture(None);
                        return;
                    }
                }
            }

            if refresh || Instant::now() >= next_refresh {
                self.refresh();
                next_refresh = Instant::now() + REFRESH_INTERVAL;
                reconcile = true;
            }
            if reconcile {
                self.reconcile();
            }
            let visible = self.ui_visible.load(Ordering::Relaxed);
            self.update_mic_monitor(visible);
            if visible {
                self.poll_meters();
            }
            self.maybe_save();
        }
    }

    fn refresh(&mut self) {
        match audio::enumerate() {
            Ok(snapshot) => {
                let pids: Vec<u32> = snapshot.sessions.iter().map(|s| s.process_id).collect();
                // The enumeration's persisted routes are the source of truth, so
                // external changes (e.g. Windows Settings) get corrected.
                self.routes = snapshot.sessions.iter().map(|s| (s.process_id, s.device_id.clone())).collect();
                self.applied_volumes.retain(|pid, _| pids.contains(pid));
                // Rebuild every refresh so sessions that moved devices or restarted
                // under the same PID (common in Chrome/Edge) always have live meter
                // and volume handles.
                if let Err(e) = self.cache.rebuild() {
                    self.lock().status = e;
                }
                self.applied_volumes.clear();
                let mut s = self.lock();
                if s.config.ensure_default_devices(&snapshot.devices) {
                    s.config_dirty = true;
                }
                if s.last_refresh.is_none() {
                    s.status = format!(
                        "Ready — {} devices, {} audio apps",
                        snapshot.devices.len(),
                        group_sessions(&snapshot.sessions).len()
                    );
                }
                s.snapshot = snapshot;
                s.error = None;
                s.last_refresh = Some(Instant::now());
            }
            Err(e) => self.lock().error = Some(e),
        }
        self.ctx.request_repaint();
    }

    fn reconcile(&mut self) {
        let (config, snapshot) = {
            let s = self.lock();
            (s.config.clone(), s.snapshot.clone())
        };

        // 1. Resolve each channel's active device (primary -> fallbacks -> default).
        let mut effective = HashMap::new();
        for channel in config.channels.iter().filter(|c| c.kind != ChannelKind::Master) {
            effective.insert(channel.id.clone(), resolve_device(channel, &snapshot.devices));
        }

        let groups = group_sessions(&snapshot.sessions);
        let current: HashMap<String, String> = groups
            .iter()
            .filter_map(|g| config.assigned_channel(&g.key).map(|c| (g.key.clone(), c.id.clone())))
            .collect();
        let mut errors = Vec::new();
        let mut routed = Vec::new();

        // 2. Apps that left Sonar control: follow the Windows default again at full volume.
        let removed: Vec<String> = self
            .last_assignments
            .keys()
            .filter(|k| !config.app_assignments.contains_key(*k) || !current.contains_key(*k))
            .cloned()
            .collect();
        for key in removed {
            if current.contains_key(&key) {
                continue;
            }
            if let Some(group) = groups.iter().find(|g| g.key == key) {
                for pid in &group.pids {
                    if self.routes.get(pid).cloned().flatten().is_some() {
                        match audio::clear_route(*pid) {
                            Ok(()) => {
                                self.routes.insert(*pid, None);
                            }
                            Err(e) => errors.push(format!("{}: {e}", group.name)),
                        }
                    }
                    self.set_volume(*pid, 1.0, false);
                    self.applied_volumes.remove(pid);
                }
            }
        }
        self.last_assignments = current.clone();

        // 3. Route every process of every assigned app, then apply volumes.
        for group in &groups {
            let Some(channel_id) = current.get(&group.key) else { continue };
            let target = effective.get(channel_id).cloned().flatten();
            for pid in &group.pids {
                let actual = self.routes.get(pid).cloned().flatten();
                let in_place = match (&target, &actual) {
                    (Some(t), Some(a)) => endpoint_ids_match(t, a),
                    (None, None) => true,
                    _ => false,
                };
                if !in_place {
                    let result = match &target {
                        Some(device) => audio::route(*pid, device),
                        None => audio::clear_route(*pid),
                    };
                    match result {
                        Ok(()) => {
                            self.routes.insert(*pid, target.clone());
                            if !routed.contains(&group.name) {
                                routed.push(group.name.clone());
                            }
                        }
                        Err(e) => errors.push(format!("{}: {e}", group.name)),
                    }
                }
                if let Some((level, muted)) = config.app_gain(&group.key) {
                    if self.applied_volumes.get(pid) != Some(&(level, muted)) {
                        self.set_volume(*pid, level, muted);
                        self.applied_volumes.insert(*pid, (level, muted));
                    }
                }
            }
        }

        // 4. Mic: adopt the device's current level the first time we see it, then enforce ours.
        let mut adopted_mic: Option<(String, f32, bool)> = None;
        if let Some(mic) = config.mic() {
            if let Some(device) = effective.get(&mic.id).cloned().flatten() {
                let first_sight = self.applied_mic.as_ref().is_none_or(|(id, _, _)| !endpoint_ids_match(id, &device));
                if first_sight {
                    if let Ok((level, muted)) = audio::get_device_volume(&device) {
                        adopted_mic = Some((mic.id.clone(), level, muted));
                        self.applied_mic = Some((device.clone(), level, muted));
                    }
                } else if self.applied_mic.as_ref() != Some(&(device.clone(), mic.volume, mic.muted)) {
                    match audio::set_device_volume(&device, mic.volume, mic.muted) {
                        Ok(()) => self.applied_mic = Some((device.clone(), mic.volume, mic.muted)),
                        Err(e) => errors.push(format!("Microphone: {e}")),
                    }
                }
            }
        }

        if !routed.is_empty() {
            // Re-cache right away so the newly moved session on the target device
            // gets live meter and volume handles immediately.
            let _ = self.cache.rebuild();
            self.applied_volumes.clear();
            for group in &groups {
                if let Some((level, muted)) = config.app_gain(&group.key) {
                    for pid in &group.pids {
                        self.set_volume(*pid, level, muted);
                        self.applied_volumes.insert(*pid, (level, muted));
                    }
                }
            }
        }

        self.effective = effective.clone();
        let mut s = self.lock();
        s.effective_devices = effective;
        if let Some((mic_id, level, muted)) = adopted_mic {
            if let Some(channel) = s.config.channel_mut(&mic_id) {
                channel.volume = level;
                channel.muted = muted;
            }
        }
        if !errors.is_empty() {
            s.status = format!("Routing problem — {}", errors.join("; "));
        } else if !routed.is_empty() {
            s.status = format!("Routed {}", routed.join(", "));
        }
        drop(s);
        self.ctx.request_repaint();
    }

    fn set_volume(&self, pid: u32, level: f32, muted: bool) {
        if !self.cache.set_process_volume(pid, level, muted) {
            let _ = audio::set_process_volume(pid, level, muted);
        }
    }

    /// Mic meters need an open capture stream; only keep it when the user opts in
    /// and the UI is visible, so the Windows "microphone in use" indicator stays off.
    fn update_mic_monitor(&mut self, visible: bool) {
        let (mic_id, enabled) = {
            let s = self.lock();
            (s.config.mic().map(|c| c.id.clone()), s.config.settings.mic_monitor)
        };
        let wanted = if visible && enabled {
            mic_id.and_then(|id| self.effective.get(&id).cloned().flatten())
        } else {
            None
        };
        if wanted != self.monitored_mic {
            let _ = self.cache.monitor_capture(wanted.as_deref());
            self.monitored_mic = wanted;
        }
    }

    fn poll_meters(&mut self) {
        let peaks = self.cache.read();
        let active = peaks.sessions.values().chain(peaks.devices.values()).any(|p| *p > 0.0005);
        self.lock().peaks = peaks;
        if active || self.meters_active {
            self.ctx.request_repaint();
        }
        self.meters_active = active;
    }

    fn maybe_save(&mut self) {
        if self.last_save.elapsed() < SAVE_DEBOUNCE {
            return;
        }
        let config = {
            let mut s = self.lock();
            if !s.config_dirty {
                return;
            }
            s.config_dirty = false;
            s.config.clone()
        };
        config.save();
        self.last_save = Instant::now();
    }
}
