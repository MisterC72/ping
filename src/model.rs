use crate::audio::{Device, Session};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

pub fn endpoint_id_inner(id: &str) -> &str {
    const PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
    const SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
    id.strip_prefix(PREFIX)
        .and_then(|s| s.strip_suffix(SUFFIX))
        .unwrap_or(id)
}

pub fn endpoint_ids_match(left: &str, right: &str) -> bool {
    endpoint_id_inner(left).eq_ignore_ascii_case(endpoint_id_inner(right))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelKind {
    Master,
    Game,
    Chat,
    Media,
    Mic,
    Aux(usize),
}

impl ChannelKind {
    pub fn is_input(self) -> bool {
        matches!(self, ChannelKind::Mic)
    }

    /// Channels that applications can be routed to.
    pub fn is_routable(self) -> bool {
        !matches!(self, ChannelKind::Master | ChannelKind::Mic)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChannelState {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    /// Preferred (primary) device.
    pub device_id: Option<String>,
    /// Ordered fallback devices used when the primary is unavailable.
    #[serde(default)]
    pub fallback_devices: Vec<String>,
    pub preset: String,
    pub volume: f32,
    pub muted: bool,
}

impl ChannelState {
    fn new(id: &str, name: &str, kind: ChannelKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            device_id: None,
            fallback_devices: Vec::new(),
            preset: "Custom".into(),
            volume: 1.0,
            muted: false,
        }
    }

    /// Primary followed by fallbacks.
    pub fn device_priority(&self) -> Vec<String> {
        self.device_id.iter().cloned().chain(self.fallback_devices.iter().cloned()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub mic_monitor: bool,
    pub light_theme: bool,
    pub show_chatmix: bool,
    pub show_mic: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            start_with_windows: false,
            mic_monitor: false,
            light_theme: false,
            show_chatmix: true,
            show_mic: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerConfig {
    pub channels: Vec<ChannelState>,
    /// Lowercase executable name -> channel id (e.g. "discord.exe" -> "chat").
    pub app_assignments: HashMap<String, String>,
    /// -1.0 = full Game, 0.0 = balanced, +1.0 = full Chat.
    pub chatmix: f32,
    /// Per-app trim within its channel (missing = 1.0).
    pub app_volumes: HashMap<String, f32>,
    pub app_muted: HashSet<String>,
    /// Last known friendly names of devices (so disconnected fallbacks stay readable).
    pub device_names: BTreeMap<String, String>,
    pub settings: Settings,
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            channels: vec![
                ChannelState::new("master", "MASTER", ChannelKind::Master),
                ChannelState::new("game", "GAME", ChannelKind::Game),
                ChannelState::new("chat", "CHAT", ChannelKind::Chat),
                ChannelState::new("media", "MEDIA", ChannelKind::Media),
                ChannelState::new("mic", "MIC", ChannelKind::Mic),
            ],
            app_assignments: HashMap::new(),
            chatmix: 0.0,
            app_volumes: HashMap::new(),
            app_muted: HashSet::new(),
            device_names: BTreeMap::new(),
            settings: Settings::default(),
        }
    }
}

/// A user-facing mutation of the mixer configuration.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    ChannelVolume(String, f32),
    ChannelMute(String, bool),
    ChannelDevice(String, String),
    ChatMix(f32),
    NudgeChatMix(f32),
    AppVolume(String, f32),
    AppMute(String, bool),
    Assign { app_key: String, channel_id: String },
    Unassign(String),
    AddFallback(String, String),
    /// Removes the fallback at this index (0 = first fallback).
    RemoveFallback(String, usize),
    /// Moves an entry of the combined priority list (0 = primary) by `delta`.
    MovePriority(String, usize, isize),
    AddAux,
    RemoveAux(String),
    ToggleMicMute,
    ToggleMasterMute,
    SetCloseToTray(bool),
    SetStartWithWindows(bool),
    SetMicMonitor(bool),
    SetLightTheme(bool),
    SetShowChatMix(bool),
    SetShowMic(bool),
}

impl MixerConfig {
    pub fn config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("AudioRouter").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(contents) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut config: Self = serde_json::from_str(&contents).unwrap_or_default();
        config.normalize();
        config
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Guarantees the built-in channels exist (e.g. after loading an old/partial config).
    fn normalize(&mut self) {
        for default in MixerConfig::default().channels {
            if !self.channels.iter().any(|c| c.kind == default.kind) {
                self.channels.push(default);
            }
        }
        let order = |k: ChannelKind| match k {
            ChannelKind::Master => 0,
            ChannelKind::Game => 1,
            ChannelKind::Chat => 2,
            ChannelKind::Media => 3,
            ChannelKind::Mic => 4,
            ChannelKind::Aux(n) => 5 + n,
        };
        self.channels.sort_by_key(|c| order(c.kind));
    }

    /// Fills unset channel devices with the Windows defaults and records device names.
    /// Returns true when the config changed.
    pub fn ensure_default_devices(&mut self, devices: &[Device]) -> bool {
        let mut changed = false;
        for device in devices {
            if self.device_names.get(&device.id) != Some(&device.name) {
                self.device_names.insert(device.id.clone(), device.name.clone());
                changed = true;
            }
        }
        let pick = |capture: bool| {
            devices
                .iter()
                .find(|d| d.is_capture == capture && d.is_default)
                .or_else(|| devices.iter().find(|d| d.is_capture == capture))
                .map(|d| d.id.clone())
        };
        for channel in &mut self.channels {
            if channel.kind == ChannelKind::Master || channel.device_id.is_some() {
                continue;
            }
            if let Some(id) = pick(channel.kind.is_input()) {
                channel.device_id = Some(id);
                changed = true;
            }
        }
        changed
    }

    pub fn device_name(&self, id: &str) -> String {
        self.device_names
            .iter()
            .find(|(known, _)| endpoint_ids_match(known, id))
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| "Unknown device".into())
    }

    pub fn add_aux_channel(&mut self, default_output: Option<String>) {
        let next = self
            .channels
            .iter()
            .filter_map(|c| match c.kind {
                ChannelKind::Aux(n) => Some(n),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1;
        let mut channel = ChannelState::new(&format!("aux-{next}"), &format!("AUX {next}"), ChannelKind::Aux(next));
        channel.device_id = default_output;
        self.channels.push(channel);
    }

    pub fn channel(&self, id: &str) -> Option<&ChannelState> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn channel_mut(&mut self, id: &str) -> Option<&mut ChannelState> {
        self.channels.iter_mut().find(|c| c.id == id)
    }

    pub fn master(&self) -> &ChannelState {
        self.channels
            .iter()
            .find(|c| c.kind == ChannelKind::Master)
            .expect("Master channel always exists")
    }

    pub fn mic(&self) -> Option<&ChannelState> {
        self.channels.iter().find(|c| c.kind == ChannelKind::Mic)
    }

    /// The routable channel an app is assigned to, if it still exists.
    pub fn assigned_channel(&self, app_key: &str) -> Option<&ChannelState> {
        self.app_assignments
            .get(app_key)
            .and_then(|id| self.channel(id))
            .filter(|c| c.kind.is_routable())
    }

    pub fn app_volume(&self, app_key: &str) -> f32 {
        self.app_volumes.get(app_key).copied().unwrap_or(1.0)
    }

    /// Final `(level, muted)` for an app assigned to a channel.
    pub fn app_gain(&self, app_key: &str) -> Option<(f32, bool)> {
        let channel = self.assigned_channel(app_key)?;
        let (level, muted) = effective_channel_gain(channel, self.master(), self.chatmix);
        Some((
            (level * self.app_volume(app_key)).clamp(0.0, 1.0),
            muted || self.app_muted.contains(app_key),
        ))
    }

    pub fn apply(&mut self, edit: &Edit, devices: &[Device]) {
        match edit {
            Edit::ChannelVolume(id, value) => {
                if let Some(c) = self.channel_mut(id) {
                    c.volume = value.clamp(0.0, 1.0);
                }
            }
            Edit::ChannelMute(id, muted) => {
                if let Some(c) = self.channel_mut(id) {
                    c.muted = *muted;
                }
            }
            Edit::ChannelDevice(id, device) => {
                if let Some(c) = self.channel_mut(id) {
                    c.fallback_devices.retain(|f| !endpoint_ids_match(f, device));
                    c.device_id = Some(device.clone());
                }
            }
            Edit::ChatMix(value) => self.chatmix = value.clamp(-1.0, 1.0),
            Edit::NudgeChatMix(delta) => self.chatmix = (self.chatmix + delta).clamp(-1.0, 1.0),
            Edit::AppVolume(key, value) => {
                if (value - 1.0).abs() < 0.001 {
                    self.app_volumes.remove(key);
                } else {
                    self.app_volumes.insert(key.clone(), value.clamp(0.0, 1.0));
                }
            }
            Edit::AppMute(key, muted) => {
                if *muted {
                    self.app_muted.insert(key.clone());
                } else {
                    self.app_muted.remove(key);
                }
            }
            Edit::Assign { app_key, channel_id } => {
                if self.channel(channel_id).is_some_and(|c| c.kind.is_routable()) {
                    self.app_assignments.insert(app_key.clone(), channel_id.clone());
                }
            }
            Edit::Unassign(key) => {
                self.app_assignments.remove(key);
            }
            Edit::AddFallback(id, device) => {
                if let Some(c) = self.channel_mut(id) {
                    let already = c.device_priority().iter().any(|d| endpoint_ids_match(d, device));
                    if !already {
                        if c.device_id.is_none() {
                            c.device_id = Some(device.clone());
                        } else {
                            c.fallback_devices.push(device.clone());
                        }
                    }
                }
            }
            Edit::RemoveFallback(id, index) => {
                if let Some(c) = self.channel_mut(id) {
                    if *index < c.fallback_devices.len() {
                        c.fallback_devices.remove(*index);
                    }
                }
            }
            Edit::MovePriority(id, index, delta) => {
                if let Some(c) = self.channel_mut(id) {
                    let mut list = c.device_priority();
                    let target = *index as isize + delta;
                    if *index < list.len() && target >= 0 && (target as usize) < list.len() {
                        list.swap(*index, target as usize);
                        c.device_id = list.first().cloned();
                        c.fallback_devices = list.into_iter().skip(1).collect();
                    }
                }
            }
            Edit::AddAux => {
                let default_output = devices
                    .iter()
                    .find(|d| !d.is_capture && d.is_default)
                    .or_else(|| devices.iter().find(|d| !d.is_capture))
                    .map(|d| d.id.clone());
                self.add_aux_channel(default_output);
            }
            Edit::RemoveAux(id) => {
                self.channels.retain(|c| !(c.id == *id && matches!(c.kind, ChannelKind::Aux(_))));
                self.app_assignments.retain(|_, channel| channel != id);
            }
            Edit::ToggleMicMute => {
                if let Some(c) = self.channels.iter_mut().find(|c| c.kind == ChannelKind::Mic) {
                    c.muted = !c.muted;
                }
            }
            Edit::ToggleMasterMute => {
                if let Some(c) = self.channels.iter_mut().find(|c| c.kind == ChannelKind::Master) {
                    c.muted = !c.muted;
                }
            }
            Edit::SetCloseToTray(value) => self.settings.close_to_tray = *value,
            Edit::SetStartWithWindows(value) => self.settings.start_with_windows = *value,
            Edit::SetMicMonitor(value) => self.settings.mic_monitor = *value,
            Edit::SetLightTheme(value) => self.settings.light_theme = *value,
            Edit::SetShowChatMix(value) => self.settings.show_chatmix = *value,
            Edit::SetShowMic(value) => self.settings.show_mic = *value,
        }
    }
}

/// Picks the first connected device from a channel's priority list.
/// Output channels return `None` (= follow the Windows default) when nothing preferred is connected;
/// the mic channel falls back to the default capture device.
pub fn resolve_device(channel: &ChannelState, devices: &[Device]) -> Option<String> {
    if channel.kind == ChannelKind::Master {
        return None;
    }
    let capture = channel.kind.is_input();
    for preferred in channel.device_priority() {
        if let Some(device) = devices
            .iter()
            .find(|d| d.is_capture == capture && endpoint_ids_match(&d.id, &preferred))
        {
            return Some(device.id.clone());
        }
    }
    if capture {
        devices
            .iter()
            .find(|d| d.is_capture && d.is_default)
            .or_else(|| devices.iter().find(|d| d.is_capture))
            .map(|d| d.id.clone())
    } else {
        None
    }
}

/// Audio sessions grouped by executable so multi-process apps appear once.
#[derive(Clone, Debug, PartialEq)]
pub struct AppGroup {
    /// Lowercase executable name; used as the assignment key.
    pub key: String,
    pub name: String,
    pub pids: Vec<u32>,
}

pub fn group_sessions(sessions: &[Session]) -> Vec<AppGroup> {
    let mut groups: Vec<AppGroup> = Vec::new();
    for session in sessions {
        let key = session.exe.to_lowercase();
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => {
                if !group.pids.contains(&session.process_id) {
                    group.pids.push(session.process_id);
                }
            }
            None => groups.push(AppGroup {
                key,
                name: session.name.clone(),
                pids: vec![session.process_id],
            }),
        }
    }
    groups.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    groups
}

/// Returns `(game_gain, chat_gain)` in `0.0..=1.0` for a ChatMix position in `-1.0..=1.0`.
pub fn chatmix_gains(chatmix: f32) -> (f32, f32) {
    let clamped = chatmix.clamp(-1.0, 1.0);
    if clamped < 0.0 {
        (1.0, (1.0 + clamped).clamp(0.0, 1.0))
    } else {
        ((1.0 - clamped).clamp(0.0, 1.0), 1.0)
    }
}

pub fn effective_channel_gain(channel: &ChannelState, master: &ChannelState, chatmix: f32) -> (f32, bool) {
    let (game_gain, chat_gain) = chatmix_gains(chatmix);
    let mix_factor = match channel.kind {
        ChannelKind::Game => game_gain,
        ChannelKind::Chat => chat_gain,
        _ => 1.0,
    };
    let level = (channel.volume * master.volume * mix_factor).clamp(0.0, 1.0);
    (level, channel.muted || master.muted)
}

/// Converts a linear peak (0..1) into a perceptual meter position (0..1, -60 dB floor).
pub fn peak_to_meter(peak: f32) -> f32 {
    if peak <= 0.001 {
        0.0
    } else {
        ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, capture: bool, default: bool) -> Device {
        Device { id: id.into(), name: format!("Device {id}"), is_capture: capture, is_default: default }
    }

    fn session(pid: u32, exe: &str) -> Session {
        Session { process_id: pid, exe: exe.into(), name: exe.trim_end_matches(".exe").into(), device_id: None }
    }

    #[test]
    fn matches_short_and_full_windows_endpoint_ids() {
        let short = "{0.0.0.00000000}.{3ec605fa-64a4-4efe-887f-1d5558c5345b}";
        let full = r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{3ec605fa-64a4-4efe-887f-1d5558c5345b}#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
        assert!(endpoint_ids_match(short, full));
        assert!(!endpoint_ids_match(short, "{0.0.0.00000000}.{aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa}"));
    }

    #[test]
    fn chatmix_balances_game_and_chat() {
        assert_eq!(chatmix_gains(0.0), (1.0, 1.0));
        assert_eq!(chatmix_gains(-1.0), (1.0, 0.0));
        assert_eq!(chatmix_gains(1.0), (0.0, 1.0));
        let (g, c) = chatmix_gains(-0.4);
        assert!((g - 1.0).abs() < 1e-6 && (c - 0.6).abs() < 1e-6);
    }

    #[test]
    fn config_round_trips_and_loads_legacy_json() {
        let mut cfg = MixerConfig::default();
        cfg.chatmix = 0.25;
        cfg.app_assignments.insert("discord.exe".into(), "chat".into());
        cfg.app_volumes.insert("discord.exe".into(), 0.5);
        let parsed: MixerConfig = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(parsed.chatmix, 0.25);
        assert_eq!(parsed.app_volume("discord.exe"), 0.5);

        // Config written by the first version (no fallbacks/app volumes/settings).
        let legacy = r#"{"channels":[{"id":"master","name":"MASTER","kind":"Master","device_id":null,"preset":"Custom","volume":1.0,"muted":false}],"app_assignments":{},"chatmix":0.0}"#;
        let mut parsed: MixerConfig = serde_json::from_str(legacy).unwrap();
        parsed.normalize();
        assert_eq!(parsed.channels.len(), 5);
        assert!(parsed.settings.close_to_tray);
    }

    #[test]
    fn groups_multi_process_apps_by_executable() {
        let sessions = vec![session(10, "msedge.exe"), session(11, "MSEDGE.exe"), session(12, "discord.exe"), session(10, "msedge.exe")];
        let groups = group_sessions(&sessions);
        assert_eq!(groups.len(), 2);
        let edge = groups.iter().find(|g| g.key == "msedge.exe").unwrap();
        assert_eq!(edge.pids, vec![10, 11]);
    }

    #[test]
    fn app_gain_combines_channel_master_chatmix_and_trim() {
        let mut cfg = MixerConfig::default();
        cfg.apply(&Edit::Assign { app_key: "game.exe".into(), channel_id: "game".into() }, &[]);
        cfg.apply(&Edit::ChannelVolume("game".into(), 0.8), &[]);
        cfg.apply(&Edit::ChannelVolume("master".into(), 0.5), &[]);
        cfg.apply(&Edit::AppVolume("game.exe".into(), 0.5), &[]);
        cfg.apply(&Edit::ChatMix(0.5), &[]);
        let (level, muted) = cfg.app_gain("game.exe").unwrap();
        assert!((level - 0.8 * 0.5 * 0.5 * 0.5).abs() < 1e-6);
        assert!(!muted);
        cfg.apply(&Edit::AppMute("game.exe".into(), true), &[]);
        assert!(cfg.app_gain("game.exe").unwrap().1);
        assert!(cfg.app_gain("unassigned.exe").is_none());
    }

    #[test]
    fn resolves_fallback_devices_in_priority_order() {
        let mut cfg = MixerConfig::default();
        cfg.apply(&Edit::ChannelDevice("game".into(), "headset".into()), &[]);
        cfg.apply(&Edit::AddFallback("game".into(), "speakers".into()), &[]);
        let game = cfg.channel("game").unwrap().clone();

        let all = vec![device("headset", false, false), device("speakers", false, true)];
        assert_eq!(resolve_device(&game, &all).as_deref(), Some("headset"));

        let unplugged = vec![device("speakers", false, true)];
        assert_eq!(resolve_device(&game, &unplugged).as_deref(), Some("speakers"));

        let none = vec![device("other", false, true)];
        assert_eq!(resolve_device(&game, &none), None, "outputs fall back to the Windows default");
    }

    #[test]
    fn move_priority_promotes_fallback_to_primary() {
        let mut cfg = MixerConfig::default();
        cfg.apply(&Edit::ChannelDevice("chat".into(), "a".into()), &[]);
        cfg.apply(&Edit::AddFallback("chat".into(), "b".into()), &[]);
        cfg.apply(&Edit::AddFallback("chat".into(), "a".into()), &[]); // duplicate ignored
        cfg.apply(&Edit::MovePriority("chat".into(), 1, -1), &[]);
        let chat = cfg.channel("chat").unwrap();
        assert_eq!(chat.device_id.as_deref(), Some("b"));
        assert_eq!(chat.fallback_devices, vec!["a".to_string()]);
    }

    #[test]
    fn removing_aux_unassigns_its_apps() {
        let mut cfg = MixerConfig::default();
        cfg.apply(&Edit::AddAux, &[device("out", false, true)]);
        let aux_id = cfg.channels.last().unwrap().id.clone();
        cfg.apply(&Edit::Assign { app_key: "obs.exe".into(), channel_id: aux_id.clone() }, &[]);
        cfg.apply(&Edit::RemoveAux(aux_id), &[]);
        assert!(cfg.app_assignments.is_empty());
        assert_eq!(cfg.channels.len(), 5);
    }

    #[test]
    fn peak_meter_uses_db_scale() {
        assert_eq!(peak_to_meter(0.0), 0.0);
        assert!((peak_to_meter(1.0) - 1.0).abs() < 1e-6);
        assert!((peak_to_meter(0.1) - (40.0 / 60.0)).abs() < 1e-4);
    }
}
