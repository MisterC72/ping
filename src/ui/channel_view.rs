//! Detail view shown for the Game / Chat / Media / Mic / Aux tabs:
//! per-app sub-mix sliders and device fallback priority.

use crate::audio::Device;
use crate::model::{endpoint_ids_match, AppGroup, ChannelKind, ChannelState, Edit, MixerConfig};
use crate::ui::channel_strip::{horizontal_meter, truncate};
use crate::ui::icons;
use crate::ui::theme::Palette;
use egui::{Color32, RichText, Stroke};

pub struct DetailProps<'a> {
    pub palette: Palette,
    pub channel: &'a ChannelState,
    pub config: &'a MixerConfig,
    pub devices: &'a [Device],
    pub apps: &'a [(AppGroup, f32)],
    pub all_apps: &'a [AppGroup],
    pub effective_device: Option<&'a str>,
}

pub fn draw_channel_detail(ui: &mut egui::Ui, props: DetailProps<'_>, edits: &mut Vec<Edit>) {
    let DetailProps { palette, channel, config, devices, apps, all_apps, effective_device } = props;
    egui::ScrollArea::vertical().id_salt("channel_detail").show(ui, |ui| {
        if channel.kind != ChannelKind::Mic {
            section(ui, palette, "APPLICATIONS", |ui| {
                app_list(ui, palette, channel, config, apps, all_apps, edits);
            });
            ui.add_space(12.0);
        }
        section(
            ui,
            palette,
            if channel.kind.is_input() { "INPUT DEVICE PRIORITY" } else { "OUTPUT DEVICE PRIORITY" },
            |ui| device_priority(ui, palette, channel, config, devices, effective_device, edits),
        );
    });
}

fn section(ui: &mut egui::Ui, palette: Palette, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(palette.bg_strip)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(11.0).strong().color(palette.text_muted));
            ui.add_space(8.0);
            add_contents(ui);
        });
}

fn app_list(
    ui: &mut egui::Ui,
    palette: Palette,
    channel: &ChannelState,
    config: &MixerConfig,
    apps: &[(AppGroup, f32)],
    all_apps: &[AppGroup],
    edits: &mut Vec<Edit>,
) {
    let accent = palette.channel_accent(channel.kind);
    if apps.is_empty() {
        ui.label(
            RichText::new("No applications are routed to this channel. Drag apps here in the Mixer, or add one below.")
                .size(11.5)
                .color(palette.text_muted),
        );
    } else {
        for (app, meter) in apps {
            let muted = config.app_muted.contains(&app.key);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(200.0, 34.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(truncate(&app.name, 26))
                                    .size(12.5)
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&app.key);
                        let detail = if app.pids.len() > 1 {
                            format!("{} · {} processes", app.key, app.pids.len())
                        } else {
                            format!("{} · PID {}", app.key, app.pids[0])
                        };
                        ui.add(
                            egui::Label::new(RichText::new(detail).size(9.5).color(palette.text_muted))
                                .truncate(),
                        );
                    },
                );

                ui.add_space(10.0);
                let mut volume = config.app_volume(&app.key);
                ui.spacing_mut().slider_width = 200.0;
                let slider = ui.add(egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false));
                if slider.changed() {
                    edits.push(Edit::AppVolume(app.key.clone(), volume));
                }
                if slider.double_clicked() {
                    edits.push(Edit::AppVolume(app.key.clone(), 1.0));
                }
                ui.add_sized(
                    [38.0, 20.0],
                    egui::Label::new(
                        RichText::new(format!("{:>3}%", (volume * 100.0).round() as i32))
                            .size(11.0)
                            .color(palette.text_muted),
                    ),
                );

                let mute_clicked = icons::speaker_button(
                    ui,
                    egui::vec2(28.0, 22.0),
                    if muted { palette.muted_red } else { palette.bg_pill },
                    Stroke::new(1.0, palette.border_subtle),
                    if muted { Color32::WHITE } else { palette.text_primary },
                    muted,
                    if muted { "Unmute app" } else { "Mute app" },
                );
                if mute_clicked {
                    edits.push(Edit::AppMute(app.key.clone(), !muted));
                }

                ui.add_space(8.0);
                horizontal_meter(ui, palette, *meter, accent, 100.0);
                ui.add_space(8.0);

                if ui.small_button("Unassign").clicked() {
                    edits.push(Edit::Unassign(app.key.clone()));
                }
            });
            ui.add_space(6.0);
        }
    }

    ui.add_space(10.0);
    let candidates: Vec<&AppGroup> = all_apps
        .iter()
        .filter(|a| config.app_assignments.get(&a.key) != Some(&channel.id))
        .collect();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("add_app", &channel.id))
            .selected_text(RichText::new("+  Add application").size(11.5))
            .width(240.0)
            .show_ui(ui, |ui| {
                if candidates.is_empty() {
                    ui.label(RichText::new("No other active audio apps").color(palette.text_muted));
                }
                for app in candidates {
                    let current = config
                        .assigned_channel(&app.key)
                        .map(|c| format!("  ({})", c.name))
                        .unwrap_or_default();
                    if ui.selectable_label(false, format!("{}{current}", app.name)).clicked() {
                        edits.push(Edit::Assign { app_key: app.key.clone(), channel_id: channel.id.clone() });
                    }
                }
            });
        ui.label(
            RichText::new("Routing is remembered per executable and re-applied automatically when the app starts.")
                .size(10.5)
                .color(palette.text_muted),
        );
    });
}

fn device_priority(
    ui: &mut egui::Ui,
    palette: Palette,
    channel: &ChannelState,
    config: &MixerConfig,
    devices: &[Device],
    effective_device: Option<&str>,
    edits: &mut Vec<Edit>,
) {
    let capture = channel.kind.is_input();
    let priority = channel.device_priority();

    ui.label(
        RichText::new(if capture {
            "The channel uses the first connected microphone in this list."
        } else {
            "The channel uses the first connected device in this list. If none are connected, its apps follow the Windows default output."
        })
        .size(11.0)
        .color(palette.text_muted),
    );
    ui.add_space(8.0);

    egui::Grid::new(("priority_grid", &channel.id))
        .num_columns(4)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            for (index, id) in priority.iter().enumerate() {
                let connected = devices.iter().any(|d| d.is_capture == capture && endpoint_ids_match(&d.id, id));
                let active = effective_device.is_some_and(|e| endpoint_ids_match(e, id));
                ui.label(
                    RichText::new(if index == 0 { "Primary".to_string() } else { format!("Fallback {index}") })
                        .size(10.5)
                        .color(palette.text_muted),
                );
                ui.label(
                    RichText::new(config.device_name(id))
                        .size(12.0)
                        .color(if connected { palette.text_primary } else { palette.text_muted }),
                );
                let (chip, color) = if active {
                    ("• In use", palette.success)
                } else if connected {
                    ("Connected", palette.text_muted)
                } else {
                    ("Disconnected", palette.warning)
                };
                ui.label(RichText::new(chip).size(10.5).color(color));
                ui.horizontal(|ui| {
                    if ui.add_enabled(index > 0, egui::Button::new("^").small()).on_hover_text("Move up").clicked() {
                        edits.push(Edit::MovePriority(channel.id.clone(), index, -1));
                    }
                    if ui
                        .add_enabled(index + 1 < priority.len(), egui::Button::new("v").small())
                        .on_hover_text("Move down")
                        .clicked()
                    {
                        edits.push(Edit::MovePriority(channel.id.clone(), index, 1));
                    }
                    if index > 0 && ui.small_button("×").on_hover_text("Remove fallback").clicked() {
                        edits.push(Edit::RemoveFallback(channel.id.clone(), index - 1));
                    }
                });
                ui.end_row();
            }
        });

    ui.add_space(8.0);
    let available: Vec<&Device> = devices
        .iter()
        .filter(|d| d.is_capture == capture && !priority.iter().any(|p| endpoint_ids_match(p, &d.id)))
        .collect();
    egui::ComboBox::from_id_salt(("add_fallback", &channel.id))
        .selected_text(RichText::new("+  Add fallback device").size(11.5))
        .width(240.0)
        .show_ui(ui, |ui| {
            if available.is_empty() {
                ui.label(RichText::new("No other connected devices").color(palette.text_muted));
            }
            for device in available {
                if ui.selectable_label(false, &device.name).clicked() {
                    edits.push(Edit::AddFallback(channel.id.clone(), device.id.clone()));
                }
            }
        });
}
