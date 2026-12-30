use crate::engine::{self, Controller, View};
use crate::model::{group_sessions, peak_to_meter, AppGroup, ChannelKind, Edit, MixerConfig};
use crate::system;
use crate::ui::channel_strip::{draw_channel_strip, StripProps};
use crate::ui::channel_view::{draw_channel_detail, DetailProps};
use crate::ui::chatmix::draw_chatmix;
use crate::ui::header::{draw_header, ActiveTab};
use crate::ui::theme::Palette;
use egui::RichText;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct AudioRouterApp {
    ctl: Controller,
    active_tab: ActiveTab,
    /// Smoothed meter levels keyed by channel id or `app:<key>`.
    meter_display: HashMap<String, f32>,
    last_frame: Instant,
    show_settings: bool,
    _hotkeys: Option<system::Hotkeys>,
    screenshot_path: Option<PathBuf>,
    rendered_frames: u8,
    screenshot_requested: bool,
    started: Instant,
}

impl AudioRouterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot_path: Option<PathBuf>, start_minimized: bool) -> Self {
        system::capture_window(cc);
        let config = MixerConfig::load();
        let ctl = engine::start(config, cc.egui_ctx.clone(), !start_minimized);

        let mut hotkeys = None;
        if screenshot_path.is_none() {
            let mut problems = Vec::new();
            if let Err(e) = system::create_tray(ctl.clone()) {
                problems.push(format!("tray icon unavailable ({e})"));
            }
            match system::register_hotkeys(ctl.clone()) {
                Ok((manager, failed)) => {
                    hotkeys = Some(manager);
                    if !failed.is_empty() {
                        problems.push(format!("hotkeys already in use: {}", failed.join(", ")));
                    }
                }
                Err(e) => problems.push(format!("global hotkeys unavailable ({e})")),
            }
            if !problems.is_empty() {
                ctl.set_status(format!("Note: {}", problems.join("; ")));
            }
        }

        Self {
            ctl,
            active_tab: ActiveTab::Mixer,
            meter_display: HashMap::new(),
            last_frame: Instant::now(),
            show_settings: false,
            _hotkeys: hotkeys,
            screenshot_path,
            rendered_frames: 0,
            screenshot_requested: false,
            started: Instant::now(),
        }
    }

    /// Computes raw meter levels for every channel and app, then applies peak-hold decay.
    fn update_meters(&mut self, view: &View, groups: &[AppGroup]) {
        let mut raw: HashMap<String, f32> = HashMap::new();
        let config = &view.config;
        for app in groups {
            let peak = app.pids.iter().filter_map(|p| view.peaks.sessions.get(p)).fold(0.0f32, |a, b| a.max(*b));
            let Some((level, muted)) = config.app_gain(&app.key) else { continue };
            let meter = if muted { 0.0 } else { peak_to_meter(peak * level) };
            raw.insert(format!("app:{}", app.key), meter);
            if let Some(channel) = config.assigned_channel(&app.key) {
                let entry = raw.entry(channel.id.clone()).or_insert(0.0);
                *entry = entry.max(meter);
            }
        }
        let master = config
            .channels
            .iter()
            .filter(|c| c.kind.is_routable())
            .filter_map(|c| raw.get(&c.id))
            .fold(0.0f32, |a, b| a.max(*b));
        raw.insert(config.master().id.clone(), master);
        if let Some(mic) = config.mic() {
            let peak = view
                .effective_device(&mic.id)
                .and_then(|id| view.peaks.devices.get(id))
                .copied()
                .unwrap_or(0.0);
            raw.insert(mic.id.clone(), if mic.muted { 0.0 } else { peak_to_meter(peak) });
        }

        let dt = self.last_frame.elapsed().as_secs_f32().min(0.25);
        self.last_frame = Instant::now();
        let decay = 1.6 * dt;
        self.meter_display.retain(|k, _| raw.contains_key(k));
        for (key, value) in raw {
            let shown = self.meter_display.entry(key).or_insert(0.0);
            *shown = if value >= *shown { value } else { (*shown - decay).max(value) };
        }
    }

    fn meter(&self, key: &str) -> f32 {
        self.meter_display.get(key).copied().unwrap_or(0.0)
    }

    fn apps_for(view: &View, groups: &[AppGroup], channel_id: Option<&str>) -> Vec<AppGroup> {
        groups
            .iter()
            .filter(|g| view.config.assigned_channel(&g.key).map(|c| c.id.as_str()) == channel_id)
            .cloned()
            .collect()
    }

    fn draw_mixer(&self, ui: &mut egui::Ui, palette: Palette, view: &View, groups: &[AppGroup], edits: &mut Vec<Edit>) {
        let config = &view.config;
        let devices = &view.snapshot.devices;
        let available_w = ui.available_width();
        let available_h = ui.available_height();
        let spacing = 2.0_f32;
        let stroke_w = 2.0_f32; // 1px left + 1px right border on each strip frame
        let count = config.channels.len().max(1) as f32;
        let safety = 4.0_f32;
        let strip_w = ((available_w - safety - stroke_w * count - spacing * (count - 1.0)) / count).clamp(180.0, 260.0);

        // Allocate vertical space uniformly across every column; ChatMix sits
        // in its own bar below the mixer so all faders and boxes line up.
        let chatmix_h = 64.0_f32;
        let chatmix_gap = 8.0_f32;
        let strip_fixed_overhead = 222.0_f32; // header + device row + volume label + mute + labels + margins
        let apps_height = 104.0_f32;
        let fader_height = (available_h - strip_fixed_overhead - apps_height - chatmix_h - chatmix_gap - 8.0).clamp(150.0, 420.0);

        let strip = |ui: &mut egui::Ui, channel_id: &str, edits: &mut Vec<Edit>| {
            let Some(channel) = config.channel(channel_id) else { return };
            let apps = if channel.kind == ChannelKind::Master {
                Self::apps_for(view, groups, None)
            } else {
                Self::apps_for(view, groups, Some(channel_id))
            };
            draw_channel_strip(
                ui,
                StripProps {
                    palette,
                    channel,
                    config,
                    devices,
                    apps: &apps,
                    effective_device: view.effective_device(channel_id),
                    meter: self.meter(channel_id),
                    width: strip_w,
                    fader_height,
                    apps_height,
                },
                edits,
            );
        };

        egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    for channel in &config.channels {
                        strip(ui, &channel.id, edits);
                    }
                });

                ui.add_space(chatmix_gap);
                let total_w = ((strip_w + stroke_w) * count + spacing * (count - 1.0) - stroke_w).max(240.0);
                let mut chatmix = config.chatmix;
                if draw_chatmix(ui, palette, &mut chatmix, total_w) {
                    edits.push(Edit::ChatMix(chatmix));
                }
            });
        });
    }

    fn draw_channel_tab(&mut self, ui: &mut egui::Ui, palette: Palette, view: &View, groups: &[AppGroup], channel_id: &str, edits: &mut Vec<Edit>) {
        let config = &view.config;
        let Some(channel) = config.channel(channel_id) else {
            self.active_tab = ActiveTab::Mixer;
            return;
        };
        let apps = Self::apps_for(view, groups, Some(channel_id));
        let apps_with_meters: Vec<(AppGroup, f32)> =
            apps.iter().map(|a| (a.clone(), self.meter(&format!("app:{}", a.key)))).collect();

        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            draw_channel_strip(
                ui,
                StripProps {
                    palette,
                    channel,
                    config,
                    devices: &view.snapshot.devices,
                    apps: &apps,
                    effective_device: view.effective_device(channel_id),
                    meter: self.meter(channel_id),
                    width: 250.0,
                    fader_height: 240.0,
                    apps_height: 112.0,
                },
                edits,
            );
            ui.add_space(12.0);
            ui.vertical(|ui| {
                draw_channel_detail(
                    ui,
                    DetailProps {
                        palette,
                        channel,
                        config,
                        devices: &view.snapshot.devices,
                        apps: &apps_with_meters,
                        all_apps: groups,
                        effective_device: view.effective_device(channel_id),
                    },
                    edits,
                );
            });
        });
    }

    fn draw_settings(&mut self, ctx: &egui::Context, palette: Palette, view: &View, edits: &mut Vec<Edit>) {
        let mut open = self.show_settings;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-18.0, 70.0])
            .show(ctx, |ui| {
                let settings = &view.config.settings;
                let mut light_theme = settings.light_theme;
                if ui.checkbox(&mut light_theme, "Light theme").changed() {
                    edits.push(Edit::SetLightTheme(light_theme));
                }
                let tray = system::has_tray();
                let mut close_to_tray = settings.close_to_tray;
                if ui
                    .add_enabled(tray, egui::Checkbox::new(&mut close_to_tray, "Keep running in the system tray when closed"))
                    .changed()
                {
                    edits.push(Edit::SetCloseToTray(close_to_tray));
                }
                let mut autostart = settings.start_with_windows;
                if ui.checkbox(&mut autostart, "Start with Windows (minimized to tray)").changed() {
                    edits.push(Edit::SetStartWithWindows(autostart));
                }
                let mut mic_monitor = settings.mic_monitor;
                if ui
                    .checkbox(&mut mic_monitor, "Monitor microphone level meter")
                    .on_hover_text("Keeps a silent capture stream open while the window is visible (triggers the Windows mic-in-use indicator).")
                    .changed()
                {
                    edits.push(Edit::SetMicMonitor(mic_monitor));
                }
                ui.add_space(10.0);
                ui.label(RichText::new("GLOBAL HOTKEYS").size(10.5).strong().color(palette.text_muted));
                egui::Grid::new("hotkey_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (keys, action) in system::HOTKEYS {
                        ui.label(RichText::new(*keys).monospace().size(11.0));
                        ui.label(RichText::new(*action).size(11.0).color(palette.text_muted));
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                if let Some(path) = MixerConfig::config_path() {
                    ui.label(RichText::new(format!("Config: {}", path.display())).size(10.0).color(palette.text_muted));
                }
            });
        self.show_settings = open;
    }

    fn handle_close_request(&mut self, ctx: &egui::Context, view: &View) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let to_tray = view.config.settings.close_to_tray && system::has_tray() && self.screenshot_path.is_none();
        if to_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            system::hide_window();
            self.ctl.set_ui_visible(false);
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot_path.clone() else { return };
        self.rendered_frames = self.rendered_frames.saturating_add(1);
        let captured = ctx.input(|input| {
            input.raw.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = captured {
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let file = std::fs::File::create(&path)?;
                let mut encoder = png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header()?;
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                writer.write_image_data(&pixels)?;
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("Could not save screenshot: {error}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.rendered_frames >= 12 && self.started.elapsed() >= Duration::from_millis(1500) && !self.screenshot_requested {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for AudioRouterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let visible = !minimized && (!system::has_window() || system::window_visible());
        self.ctl.set_ui_visible(visible);

        let view = self.ctl.view();
        let palette = Palette::for_mode(view.config.settings.light_theme);
        let mut visuals = if palette.is_light { egui::Visuals::light() } else { egui::Visuals::dark() };
        visuals.panel_fill = palette.bg_window;
        visuals.window_fill = palette.bg_strip;
        visuals.widgets.noninteractive.bg_fill = palette.bg_strip;
        visuals.selection.bg_fill = palette.tab_active_bg;
        ctx.set_visuals(visuals);

        let groups = group_sessions(&view.snapshot.sessions);
        self.update_meters(&view, &groups);
        let mut edits = Vec::new();

        egui::TopBottomPanel::top("sonar_header")
            .frame(egui::Frame::NONE.fill(palette.bg_window).inner_margin(egui::Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                let action = draw_header(ui, palette, &mut self.active_tab, &view.config.channels);
                if action.settings_clicked {
                    self.show_settings = !self.show_settings;
                }
                if action.add_aux_clicked {
                    edits.push(Edit::AddAux);
                }
            });

        egui::TopBottomPanel::bottom("sonar_status")
            .frame(egui::Frame::NONE.fill(palette.bg_strip_header).inner_margin(egui::Margin::symmetric(18, 6)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot, text) = match &view.error {
                        Some(error) => (palette.muted_red, format!("Audio error: {error}")),
                        None => (palette.success, view.status.clone()),
                    };
                    ui.label(RichText::new("•").size(14.0).color(dot));
                    ui.label(RichText::new(text).size(11.0).color(palette.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mic_muted = view.config.mic().is_some_and(|m| m.muted);
                        if mic_muted {
                            ui.label(RichText::new("MIC MUTED").size(10.5).strong().color(palette.muted_red));
                        }
                        let updated = view
                            .last_refresh
                            .map(|t| format!("Auto-routing active · updated {}s ago", t.elapsed().as_secs()))
                            .unwrap_or_else(|| "Waiting for audio engine…".into());
                        ui.label(RichText::new(updated).size(10.5).color(palette.text_muted));
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(palette.bg_window).inner_margin(egui::Margin::symmetric(18, 8)))
            .show(ctx, |ui| match self.active_tab.clone() {
                ActiveTab::Mixer => self.draw_mixer(ui, palette, &view, &groups, &mut edits),
                ActiveTab::Channel(id) => self.draw_channel_tab(ui, palette, &view, &groups, &id, &mut edits),
            });

        if self.show_settings {
            self.draw_settings(ctx, palette, &view, &mut edits);
        }

        for edit in edits {
            self.ctl.edit(edit);
        }

        system::sync_tray(
            view.config.mic().is_some_and(|m| m.muted),
            view.config.master().muted,
        );
        self.handle_close_request(ctx, &view);
        self.handle_screenshot(ctx);
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ctl.shutdown();
    }
}
