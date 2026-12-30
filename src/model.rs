use crate::audio::Device;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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

    pub fn is_routable(self) -> bool {
        !matches!(self, ChannelKind::Master | ChannelKind::Mic)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChannelState {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    pub device_id: Option<String>,
    pub preset: String,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MixerConfig {
    pub channels: Vec<ChannelState>,
    /// Maps lowercase process/app name -> channel id (e.g. "discord.exe" -> "chat")
    pub app_assignments: HashMap<String, String>,
    /// -1.0 = full Game, 0.0 = balanced, +1.0 = full Chat
    pub chatmix: f32,
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            channels: vec![
                ChannelState {
                    id: "master".into(),
                    name: "MASTER".into(),
                    kind: ChannelKind::Master,
                    device_id: None,
                    preset: "Custom".into(),
                    volume: 1.0,
                    muted: false,
                },
                ChannelState {
                    id: "game".into(),
                    name: "GAME".into(),
                    kind: ChannelKind::Game,
                    device_id: None,
                    preset: "Custom".into(),
                    volume: 1.0,
                    muted: false,
                },
                ChannelState {
                    id: "chat".into(),
                    name: "CHAT".into(),
                    kind: ChannelKind::Chat,
                    device_id: None,
                    preset: "Custom".into(),
                    volume: 1.0,
                    muted: false,
                },
                ChannelState {
                    id: "media".into(),
                    name: "MEDIA".into(),
                    kind: ChannelKind::Media,
                    device_id: None,
                    preset: "Custom".into(),
                    volume: 1.0,
                    muted: false,
                },
                ChannelState {
                    id: "mic".into(),
                    name: "MIC".into(),
                    kind: ChannelKind::Mic,
                    device_id: None,
                    preset: "Custom".into(),
                    volume: 1.0,
                    muted: false,
                },
            ],
            app_assignments: HashMap::new(),
            chatmix: 0.0,
        }
    }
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
        serde_json::from_str(&contents).unwrap_or_default()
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

    pub fn ensure_default_devices(&mut self, devices: &[Device]) {
        let first_output = devices.iter().find(|d| !d.is_capture).map(|d| d.id.clone());
        let first_input = devices.iter().find(|d| d.is_capture).map(|d| d.id.clone());

        for channel in &mut self.channels {
            if channel.kind == ChannelKind::Master {
                continue;
            }
            let valid_existing = channel.device_id.as_deref().is_some_and(|id| {
                devices
                    .iter()
                    .any(|d| d.is_capture == channel.kind.is_input() && endpoint_ids_match(&d.id, id))
            });
            if !valid_existing {
                channel.device_id = if channel.kind.is_input() {
                    first_input.clone()
                } else {
                    first_output.clone()
                };
            }
        }
    }

    pub fn add_aux_channel(&mut self, default_output: Option<String>) {
        let next_idx = self
            .channels
            .iter()
            .filter_map(|c| match c.kind {
                ChannelKind::Aux(n) => Some(n),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1;
        self.channels.push(ChannelState {
            id: format!("aux-{next_idx}"),
            name: format!("AUX {next_idx}"),
            kind: ChannelKind::Aux(next_idx),
            device_id: default_output,
            preset: "Custom".into(),
            volume: 1.0,
            muted: false,
        });
    }

    pub fn channel(&self, id: &str) -> Option<&ChannelState> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn master(&self) -> &ChannelState {
        self.channels
            .iter()
            .find(|c| c.kind == ChannelKind::Master)
            .expect("Master channel always exists")
    }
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
    let muted = channel.muted || master.muted;
    (level, muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_short_and_full_windows_endpoint_ids() {
        let short = "{0.0.0.00000000}.{3ec605fa-64a4-4efe-887f-1d5558c5345b}";
        let full = r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{3ec605fa-64a4-4efe-887f-1d5558c5345b}#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
        assert!(endpoint_ids_match(short, full));
    }

    #[test]
    fn chatmix_balances_game_and_chat() {
        assert_eq!(chatmix_gains(0.0), (1.0, 1.0));
        assert_eq!(chatmix_gains(-1.0), (1.0, 0.0));
        assert_eq!(chatmix_gains(1.0), (0.0, 1.0));
        let (g, c) = chatmix_gains(-0.4);
        assert!((g - 1.0).abs() < 1e-6);
        assert!((c - 0.6).abs() < 1e-6);
    }

    #[test]
    fn config_round_trips_json() {
        let mut cfg = MixerConfig::default();
        cfg.chatmix = 0.25;
        cfg.app_assignments.insert("discord.exe".into(), "chat".into());
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: MixerConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.chatmix, 0.25);
        assert_eq!(parsed.app_assignments.get("discord.exe").map(String::as_str), Some("chat"));
    }
}
