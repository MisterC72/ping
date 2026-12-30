use crate::audio::{Audio, Session};
use crate::model::{effective_channel_gain, endpoint_ids_match, ChannelKind, MixerConfig};
use crate::ui::channel_strip::draw_channel_strip;
use crate::ui::chatmix::draw_chatmix;
use crate::ui::header::{draw_header, ActiveTab};
use crate::ui::theme;
use egui::{RichText, Stroke};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct AudioRouterApp {
    audio: Audio,
    config: MixerConfig,
    active_tab: ActiveTab,
    status: String,
    last_refresh: Instant,
    screenshot_path: Option<PathBuf>,
    rendered_frames: u8,
    screenshot_requested: bool,
    screenshot_started: Instant,
}

impl AudioRouterApp {
    pub fn new(screenshot_path: Option<PathBuf>) -> Self {
        let audio = Audio::new();
        let mut config = MixerConfig::load();
        config.ensure_default_devices(audio.devices());

        let status = match audio.error() {
            Some(err) => format!("Audio error: {err}"),
            None => format!(
                "Loaded {} devices and {} active sessions",
                audio.devices().len(),
                audio.sessions().len()
            ),
        };

        let mut app = Self {
            audio,
            config,
            active_tab: ActiveTab::Mixer,
            status,
            last_refresh: Instant::now(),
            screenshot_path,
            rendered_frames: 0,
            screenshot_requested: false,
            screenshot_started: Instant::now(),
        };
        app.sync_persisted_assignments();
        app
    }

    fn sync_persisted_assignments(&mut self) {
        for session in self.audio.sessions() {
            let key = session.name.to_lowercase();
            if self.config.app_assignments.contains_key(&key) {
                continue;
            }
            if let Some(route_id) = session.device_id.as_deref() {
                if let Some(ch) = self.config.channels.iter().find(|c| {
                    c.kind.is_routable()
                        && c.device_id
                            .as_deref()
                            .is_some_and(|d| endpoint_ids_match(d, route_id))
                }) {
                    self.config.app_assignments.insert(key, ch.id.clone());
                }
            }
        }
    }

    fn refresh_audio(&mut self) {
        match self.audio.refresh() {
            Ok(()) => {
                self.last_refresh = Instant::now();
                self.config.ensure_default_devices(self.audio.devices());
                self.sync_persisted_assignments();
                self.status = format!(
                    "Refreshed: {} devices, {} sessions",
                    self.audio.devices().len(),
                    self.audio.sessions().len()
                );
            }
            Err(err) => {
                self.status = format!("Refresh failed: {err}");
            }
        }
    }

    fn unique_sessions(&self) -> Vec<Session> {
        let mut seen = HashSet::new();
        self.audio
            .sessions()
            .iter()
            .filter(|s| seen.insert(s.process_id))
            .cloned()
            .collect()
    }

    fn route_process_to_channel(&mut self, process_id: u32, app_key: &str, channel_id: &str) {
        let Some(channel) = self.config.channel(channel_id).cloned() else {
            return;
        };
        let Some(device_id) = channel.device_id.as_deref() else {
            self.status = format!("Select a device on {} before routing apps to it.", channel.name);
            return;
        };

        let result = self
            .audio
            .route(process_id, device_id)
            .and_then(|()| self.audio.read_route(process_id))
            .and_then(|actual| match actual.as_deref() {
                Some(actual_id) if endpoint_ids_match(device_id, actual_id) => Ok(()),
                Some(actual_id) => Err(format!("Windows saved {actual_id} instead of {device_id}")),
                None => Err("Windows did not report a saved route.".into()),
            });

        match result {
            Ok(()) => {
                self.config
                    .app_assignments
                    .insert(app_key.to_string(), channel_id.to_string());
                self.config.save();
                self.apply_channel_volumes(channel_id);
                self.status = format!("Routed {app_key} (PID {process_id}) to {}", channel.name);
                let _ = self.audio.refresh();
            }
            Err(err) => {
                self.status = format!("Could not route {app_key}: {err}");
            }
        }
    }

    fn reroute_channel_apps(&mut self, channel_id: &str) {
        let sessions = self.unique_sessions();
        for session in sessions {
            let key = session.name.to_lowercase();
            if self.config.app_assignments.get(&key).map(String::as_str) == Some(channel_id) {
                self.route_process_to_channel(session.process_id, &key, channel_id);
            }
        }
        self.config.save();
    }

    fn apply_channel_volumes(&self, channel_id: &str) {
        let Some(channel) = self.config.channel(channel_id) else {
            return;
        };
        let master = self.config.master();
        let (level, muted) = effective_channel_gain(channel, master, self.config.chatmix);

        if channel.kind == ChannelKind::Mic {
            if let Some(dev_id) = channel.device_id.as_deref() {
                let _ = self.audio.set_device_volume(dev_id, level, muted);
            }
            return;
        }

        if channel.kind == ChannelKind::Master {
            for ch in &self.config.channels {
                if ch.kind != ChannelKind::Master && ch.kind != ChannelKind::Mic {
                    self.apply_channel_volumes(&ch.id);
                }
            }
            return;
        }

        for session in self.audio.sessions() {
            let key = session.name.to_lowercase();
            if self.config.app_assignments.get(&key).map(String::as_str) == Some(channel_id) {
                let _ = self.audio.set_process_volume(session.process_id, level, muted);
            }
        }
    }

    fn apply_chatmix_volumes(&self) {
        self.apply_channel_volumes("game");
        self.apply_channel_volumes("chat");
    }

    fn draw_mixer_view(&mut self, ui: &mut egui::Ui) {
        let sessions = self.unique_sessions();
        let devices = self.audio.devices().to_vec();
        let channels_snapshot = self.config.channels.clone();

        let available_w = ui.available_width();
        let aux_col_w = 175.0_f32;
        let spacing = 2.0_f32;
        let num_channels = self.config.channels.len().max(1) as f32;
        let strip_w = ((available_w - aux_col_w - spacing * num_channels) / num_channels)
            .clamp(175.0, 225.0);

        let mut actions_assign: Vec<(String, String, u32)> = Vec::new();
        let mut actions_unassign: Vec<(String, u32)> = Vec::new();
        let mut actions_reroute: Vec<String> = Vec::new();
        let mut actions_vol: Vec<String> = Vec::new();
        let mut actions_remove_aux: Vec<String> = Vec::new();
        let mut add_aux_clicked = false;
        let mut chatmix_changed = false;

        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;

                    // Column 0: MASTER
                    if let Some(master_idx) = self
                        .config
                        .channels
                        .iter()
                        .position(|c| c.kind == ChannelKind::Master)
                    {
                        let unassigned: Vec<&Session> = sessions
                            .iter()
                            .filter(|s| {
                                let key = s.name.to_lowercase();
                                !self.config.app_assignments.contains_key(&key)
                            })
                            .collect();
                        let out = draw_channel_strip(
                            ui,
                            &mut self.config.channels[master_idx],
                            &devices,
                            &unassigned,
                            &channels_snapshot,
                            strip_w,
                        );
                        if out.volume_changed || out.mute_toggled {
                            actions_vol.push(self.config.channels[master_idx].id.clone());
                        }
                        if let Some((target_and_key, pid)) = out.assign_app {
                            if let Some((target, key)) = target_and_key.split_once(':') {
                                actions_assign.push((target.to_string(), key.to_string(), pid));
                            }
                        }
                    }

                    // Columns 1 & 2: GAME + CHAT with CHATMIX bar spanning underneath
                    let game_idx = self.config.channels.iter().position(|c| c.kind == ChannelKind::Game);
                    let chat_idx = self.config.channels.iter().position(|c| c.kind == ChannelKind::Chat);
                    if let (Some(g_idx), Some(c_idx)) = (game_idx, chat_idx) {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = spacing;
                                for idx in [g_idx, c_idx] {
                                    let ch_id = self.config.channels[idx].id.clone();
                                    let ch_sessions: Vec<&Session> = sessions
                                        .iter()
                                        .filter(|s| {
                                            self.config
                                                .app_assignments
                                                .get(&s.name.to_lowercase())
                                                .map(String::as_str)
                                                == Some(ch_id.as_str())
                                        })
                                        .collect();
                                    let out = draw_channel_strip(
                                        ui,
                                        &mut self.config.channels[idx],
                                        &devices,
                                        &ch_sessions,
                                        &channels_snapshot,
                                        strip_w,
                                    );
                                    if out.volume_changed || out.mute_toggled {
                                        actions_vol.push(ch_id.clone());
                                    }
                                    if out.device_changed.is_some() {
                                        actions_reroute.push(ch_id.clone());
                                    }
                                    if let Some((target_and_key, pid)) = out.assign_app {
                                        if let Some((target, key)) = target_and_key.split_once(':') {
                                            actions_assign.push((target.to_string(), key.to_string(), pid));
                                        }
                                    }
                                    if let Some((key, pid)) = out.unassign_app {
                                        actions_unassign.push((key, pid));
                                    }
                                }
                            });

                            if draw_chatmix(ui, &mut self.config.chatmix, strip_w * 2.0 + spacing) {
                                chatmix_changed = true;
                            }
                        });
                    }

                    // Remaining channels: MEDIA, MIC, AUX...
                    for idx in 0..self.config.channels.len() {
                        let kind = self.config.channels[idx].kind;
                        if matches!(kind, ChannelKind::Master | ChannelKind::Game | ChannelKind::Chat) {
                            continue;
                        }
                        let ch_id = self.config.channels[idx].id.clone();
                        let ch_sessions: Vec<&Session> = sessions
                            .iter()
                            .filter(|s| {
                                self.config
                                    .app_assignments
                                    .get(&s.name.to_lowercase())
                                    .map(String::as_str)
                                    == Some(ch_id.as_str())
                            })
                            .collect();
                        let out = draw_channel_strip(
                            ui,
                            &mut self.config.channels[idx],
                            &devices,
                            &ch_sessions,
                            &channels_snapshot,
                            strip_w,
                        );
                        if out.volume_changed || out.mute_toggled {
                            actions_vol.push(ch_id.clone());
                        }
                        if out.device_changed.is_some() {
                            actions_reroute.push(ch_id.clone());
                        }
                        if let Some((target_and_key, pid)) = out.assign_app {
                            if let Some((target, key)) = target_and_key.split_once(':') {
                                actions_assign.push((target.to_string(), key.to_string(), pid));
                            }
                        }
                        if let Some((key, pid)) = out.unassign_app {
                            actions_unassign.push((key, pid));
                        }
                        if out.remove_aux {
                            actions_remove_aux.push(ch_id);
                        }
                    }

                    // Far right: + Add aux channel panel
                    egui::Frame::NONE
                        .fill(theme::BG_AUX_PANEL)
                        .stroke(Stroke::new(1.0, theme::BG_WINDOW))
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(aux_col_w, 505.0));
                            ui.centered_and_justified(|ui| {
                                let btn = egui::Button::new(
                                    RichText::new("+  Add aux channel")
                                        .size(12.5)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .fill(theme::BG_STRIP)
                                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                .corner_radius(egui::CornerRadius::same(6))
                                .min_size(egui::vec2(142.0, 32.0));
                                if ui.add(btn).clicked() {
                                    add_aux_clicked = true;
                                }
                            });
                        });
                });
            });

        // Process deferred state & Windows audio updates
        for (target_id, app_key, pid) in actions_assign {
            self.route_process_to_channel(pid, &app_key, &target_id);
        }
        for (app_key, pid) in actions_unassign {
            self.config.app_assignments.remove(&app_key);
            self.config.save();
            let _ = self.audio.set_process_volume(pid, 1.0, false);
            self.status = format!("Unassigned {app_key} (PID {pid})");
        }
        for ch_id in actions_reroute {
            self.reroute_channel_apps(&ch_id);
        }
        for ch_id in actions_vol {
            self.apply_channel_volumes(&ch_id);
            self.config.save();
        }
        if chatmix_changed {
            self.apply_chatmix_volumes();
            self.config.save();
        }
        if add_aux_clicked {
            let default_out = self.audio.output_devices().next().map(|d| d.id.clone());
            self.config.add_aux_channel(default_out);
            self.config.save();
        }
        for aux_id in actions_remove_aux {
            self.config.channels.retain(|c| c.id != aux_id);
            self.config.app_assignments.retain(|_, ch| ch != &aux_id);
            self.config.save();
        }
    }

    fn draw_single_channel_view(&mut self, ui: &mut egui::Ui, channel_id: &str) {
        let sessions = self.unique_sessions();
        let devices = self.audio.devices().to_vec();
        let channels_snapshot = self.config.channels.clone();

        let Some(idx) = self.config.channels.iter().position(|c| c.id == channel_id) else {
            self.active_tab = ActiveTab::Mixer;
            return;
        };

        let ch_sessions: Vec<&Session> = sessions
            .iter()
            .filter(|s| {
                self.config
                    .app_assignments
                    .get(&s.name.to_lowercase())
                    .map(String::as_str)
                    == Some(channel_id)
            })
            .collect();

        ui.add_space(8.0);
        let out = draw_channel_strip(
            ui,
            &mut self.config.channels[idx],
            &devices,
            &ch_sessions,
            &channels_snapshot,
            320.0,
        );
        if out.volume_changed || out.mute_toggled {
            self.apply_channel_volumes(channel_id);
            self.config.save();
        }
        if out.device_changed.is_some() {
            self.reroute_channel_apps(channel_id);
        }
        if let Some((key, pid)) = out.unassign_app {
            self.config.app_assignments.remove(&key);
            self.config.save();
            let _ = self.audio.set_process_volume(pid, 1.0, false);
        }
    }
}

impl eframe::App for AudioRouterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = theme::BG_WINDOW;
        visuals.window_fill = theme::BG_STRIP;
        visuals.widgets.noninteractive.bg_fill = theme::BG_STRIP;
        visuals.selection.bg_fill = theme::TAB_ACTIVE_BG;
        ctx.set_visuals(visuals);

        egui::TopBottomPanel::top("sonar_header")
            .frame(egui::Frame::NONE.fill(theme::BG_WINDOW).inner_margin(egui::Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                let header_out = draw_header(ui, &mut self.active_tab, &self.config.channels);
                if header_out.refresh_clicked {
                    self.refresh_audio();
                }
            });

        egui::TopBottomPanel::bottom("sonar_status")
            .frame(egui::Frame::NONE.fill(theme::BG_STRIP_HEADER).inner_margin(egui::Margin::symmetric(18, 6)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = if self.audio.error().is_some() {
                        theme::MUTED_RED
                    } else {
                        theme::channel_accent(crate::model::ChannelKind::Game)
                    };
                    ui.label(RichText::new("•").size(14.0).color(dot_color));
                    ui.label(RichText::new(&self.status).size(11.0).color(theme::TEXT_MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Updated {}s ago", self.last_refresh.elapsed().as_secs()))
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BG_WINDOW).inner_margin(egui::Margin::symmetric(18, 8)))
            .show(ctx, |ui| {
                match self.active_tab.clone() {
                    ActiveTab::Mixer => self.draw_mixer_view(ui),
                    ActiveTab::Channel(id) => self.draw_single_channel_view(ui, &id),
                }
            });

        self.rendered_frames = self.rendered_frames.saturating_add(1);
        let captured = ctx.input(|input| {
            input.raw.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let (Some(path), Some(image)) = (self.screenshot_path.as_ref(), captured) {
            let save_result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let file = std::fs::File::create(path)?;
                let mut encoder = png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header()?;
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                writer.write_image_data(&pixels)?;
                Ok(())
            })();
            if let Err(error) = save_result {
                eprintln!("Could not save screenshot: {error}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.screenshot_path.is_some()
            && self.rendered_frames >= 12
            && self.screenshot_started.elapsed() >= Duration::from_secs(1)
            && !self.screenshot_requested
        {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        } else if self.screenshot_path.is_some() && !self.screenshot_requested {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
