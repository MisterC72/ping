use crate::audio::Device;
use crate::model::{endpoint_ids_match, AppGroup, ChannelKind, ChannelState, Edit, MixerConfig};
use crate::ui::theme;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

#[derive(Clone)]
pub struct DraggedApp {
    pub app_key: String,
}

pub struct StripProps<'a> {
    pub channel: &'a ChannelState,
    pub config: &'a MixerConfig,
    pub devices: &'a [Device],
    pub apps: &'a [AppGroup],
    pub effective_device: Option<&'a str>,
    /// Perceptual meter level 0..1.
    pub meter: f32,
    pub width: f32,
}

pub fn draw_channel_strip(ui: &mut egui::Ui, props: StripProps<'_>, edits: &mut Vec<Edit>) {
    let StripProps { channel, config, devices, apps, effective_device, meter, width } = props;
    let accent = theme::channel_accent(channel.kind);
    let icon = theme::channel_icon(channel.kind);
    let is_master = channel.kind == ChannelKind::Master;

    egui::Frame::NONE
        .fill(theme::BG_STRIP)
        .stroke(Stroke::new(1.0, theme::BG_WINDOW))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                // 1. Header
                egui::Frame::NONE
                    .fill(theme::BG_STRIP_HEADER)
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                ui.label(RichText::new(format!("{icon}  {}", channel.name)).size(13.5).strong().color(accent));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if matches!(channel.kind, ChannelKind::Aux(_)) {
                                    if ui
                                        .small_button(RichText::new("×").size(12.0).color(theme::TEXT_MUTED))
                                        .on_hover_text("Remove aux channel")
                                        .clicked()
                                    {
                                        edits.push(Edit::RemoveAux(channel.id.clone()));
                                    }
                                }
                            });
                        });
                    });

                // 2. Presets row
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    if is_master {
                        ui.label(RichText::new("PRESETS").size(10.5).color(theme::TEXT_MUTED));
                    } else {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(format!("{icon}  {}", channel.preset))
                                    .size(11.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });
                    }
                });
                h_divider(ui, width);

                // 3. Device row
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    if is_master {
                        ui.label(RichText::new("DEVICES").size(10.5).color(theme::TEXT_MUTED));
                    } else {
                        device_row(ui, channel, config, devices, effective_device, width, edits);
                    }
                });
                h_divider(ui, width);

                // 4. Fader + meter + mute
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    let mut volume = channel.volume;
                    if vertical_fader(ui, &mut volume, meter, accent, 200.0) {
                        edits.push(Edit::ChannelVolume(channel.id.clone(), volume));
                    }
                    ui.add_space(12.0);
                    let mute_btn = egui::Button::new(
                        RichText::new(if channel.muted { "🔇" } else { "🔊" })
                            .size(13.0)
                            .color(if channel.muted { Color32::WHITE } else { theme::TEXT_PRIMARY }),
                    )
                    .fill(if channel.muted { theme::MUTED_RED } else { theme::BG_PILL })
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(5))
                    .min_size(egui::vec2(30.0, 26.0));
                    if ui.add(mute_btn).on_hover_text(if channel.muted { "Unmute" } else { "Mute" }).clicked() {
                        edits.push(Edit::ChannelMute(channel.id.clone(), !channel.muted));
                    }
                });
                ui.add_space(12.0);

                // 5. Apps box (drop target)
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    ui.label(
                        RichText::new(if is_master { "Apps to be routed" } else { "Apps" })
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(5.0);
                    apps_box(ui, channel, config, apps, width, edits);
                });
            });
        });
}

fn device_row(
    ui: &mut egui::Ui,
    channel: &ChannelState,
    config: &MixerConfig,
    devices: &[Device],
    effective_device: Option<&str>,
    width: f32,
    edits: &mut Vec<Edit>,
) {
    let capture = channel.kind.is_input();
    let candidates: Vec<&Device> = devices.iter().filter(|d| d.is_capture == capture).collect();
    let on_fallback = match (effective_device, channel.device_id.as_deref()) {
        (Some(active), Some(primary)) => !endpoint_ids_match(active, primary),
        (None, Some(_)) => true,
        _ => false,
    };
    let selected_name = match effective_device {
        Some(id) => config.device_name(id),
        None => "System default".to_string(),
    };

    ui.horizontal(|ui| {
        let combo_w = (width - if on_fallback { 86.0 } else { 68.0 }).max(80.0);
        egui::ComboBox::from_id_salt(("dev_pick", &channel.id))
            .width(combo_w)
            .selected_text(RichText::new(truncate(&selected_name, 20)).size(11.0).color(theme::TEXT_PRIMARY))
            .show_ui(ui, |ui| {
                for device in &candidates {
                    let is_selected = channel.device_id.as_deref().is_some_and(|id| endpoint_ids_match(&device.id, id));
                    if ui.selectable_label(is_selected, &device.name).clicked() && !is_selected {
                        edits.push(Edit::ChannelDevice(channel.id.clone(), device.id.clone()));
                    }
                }
            })
            .response
            .on_hover_text(&selected_name);
        if on_fallback {
            let primary = channel.device_id.as_deref().map(|id| config.device_name(id)).unwrap_or_default();
            ui.label(RichText::new("⤵").size(12.0).color(theme::WARNING))
                .on_hover_text(format!("{primary} is unavailable — using fallback"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}%", (channel.volume * 100.0).round() as i32))
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
        });
    });
}

fn apps_box(
    ui: &mut egui::Ui,
    channel: &ChannelState,
    config: &MixerConfig,
    apps: &[AppGroup],
    width: f32,
    edits: &mut Vec<Edit>,
) {
    let is_master = channel.kind == ChannelKind::Master;
    let accepts_drop = channel.kind.is_routable() || is_master;
    let box_height = 102.0;

    let (_, dropped) = ui.dnd_drop_zone::<DraggedApp, ()>(
        egui::Frame::NONE
            .fill(theme::BG_APPS_BOX)
            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::same(6)),
        |ui| {
            ui.set_min_size(egui::vec2(width - 34.0, box_height));
            egui::ScrollArea::vertical()
                .id_salt(("apps_scroll", &channel.id))
                .max_height(box_height)
                .show(ui, |ui| {
                    if apps.is_empty() {
                        let hint = if is_master {
                            "No unrouted apps"
                        } else if channel.kind == ChannelKind::Mic {
                            "Input channel"
                        } else {
                            "Drop apps here"
                        };
                        ui.label(RichText::new(hint).size(10.5).color(theme::TEXT_MUTED));
                    }
                    for app in apps {
                        app_pill(ui, channel, config, app, edits);
                        ui.add_space(3.0);
                    }
                });
        },
    );

    if let Some(dragged) = dropped {
        if accepts_drop {
            if is_master {
                edits.push(Edit::Unassign(dragged.app_key.clone()));
            } else {
                edits.push(Edit::Assign { app_key: dragged.app_key.clone(), channel_id: channel.id.clone() });
            }
        }
    }
}

fn app_pill(ui: &mut egui::Ui, channel: &ChannelState, config: &MixerConfig, app: &AppGroup, edits: &mut Vec<Edit>) {
    let is_master = channel.kind == ChannelKind::Master;
    let payload = DraggedApp { app_key: app.key.clone() };
    let response = ui
        .dnd_drag_source(egui::Id::new(("app_drag", &channel.id, &app.key)), payload, |ui| {
            egui::Frame::NONE
                .fill(theme::BG_PILL)
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let muted = config.app_muted.contains(&app.key);
                        let label = RichText::new(truncate(&app.name, 16)).size(11.0);
                        ui.label(if muted { label.color(theme::TEXT_MUTED).strikethrough() } else { label.color(theme::TEXT_PRIMARY) });
                        if app.pids.len() > 1 {
                            ui.label(RichText::new(format!("×{}", app.pids.len())).size(9.5).color(theme::TEXT_MUTED));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !is_master
                                && ui
                                    .small_button(RichText::new("×").size(10.5).color(theme::TEXT_MUTED))
                                    .on_hover_text("Unassign")
                                    .clicked()
                            {
                                edits.push(Edit::Unassign(app.key.clone()));
                            }
                        });
                    });
                });
        })
        .response
        .on_hover_text(format!("{}  ({})\nDrag to another channel, or right-click", app.name, app.key));

    response.context_menu(|ui| {
        ui.label(RichText::new(&app.name).strong().size(11.0));
        ui.separator();
        for target in config.channels.iter().filter(|c| c.kind.is_routable() && c.id != channel.id) {
            if ui.button(format!("Route to {}", target.name)).clicked() {
                edits.push(Edit::Assign { app_key: app.key.clone(), channel_id: target.id.clone() });
                ui.close_menu();
            }
        }
        if !is_master && ui.button("Unassign").clicked() {
            edits.push(Edit::Unassign(app.key.clone()));
            ui.close_menu();
        }
    });
}

pub fn h_divider(ui: &mut egui::Ui, width: f32) {
    let rect = ui.allocate_space(Vec2::new(width, 1.0)).1;
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.top()), Pos2::new(rect.right(), rect.top())],
        Stroke::new(1.0, theme::BG_WINDOW),
    );
}

/// Vertical fader with a live level meter beside the track. Double-click resets to 100%.
pub fn vertical_fader(ui: &mut egui::Ui, value: &mut f32, meter: f32, accent: Color32, height: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(44.0, height), Sense::click_and_drag());
    let mut changed = false;

    let thumb_h = 22.0;
    let thumb_w = 16.0;
    let track_top = rect.top() + thumb_h * 0.5;
    let track_bottom = rect.bottom() - thumb_h * 0.5;
    let track_span = (track_bottom - track_top).max(1.0);

    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let norm = 1.0 - ((pos.y - track_top) / track_span).clamp(0.0, 1.0);
            if (norm - *value).abs() > f32::EPSILON {
                *value = norm;
                changed = true;
            }
        }
    }
    if response.double_clicked() {
        *value = 1.0;
        changed = true;
    }
    let response = response.on_hover_text(format!("{}%", (*value * 100.0).round() as i32));

    let painter = ui.painter_at(rect.expand(2.0));
    let cx = rect.center().x - 4.0;

    // Track
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(cx - 2.0, track_top), Pos2::new(cx + 2.0, track_bottom)),
        2.0,
        theme::TRACK_BG,
    );

    // Meter (right of the track)
    let meter_x = cx + 13.0;
    let meter_bg = Rect::from_min_max(Pos2::new(meter_x - 2.0, track_top), Pos2::new(meter_x + 2.0, track_bottom));
    painter.rect_filled(meter_bg, 2.0, theme::TRACK_BG);
    let level = meter.clamp(0.0, 1.0);
    if level > 0.0 {
        let top = track_bottom - level * track_span;
        let color = if level > 0.95 { theme::MUTED_RED } else { accent };
        painter.rect_filled(Rect::from_min_max(Pos2::new(meter_x - 2.0, top), meter_bg.max), 2.0, color);
    }

    // Thumb
    let thumb_y = track_bottom - value.clamp(0.0, 1.0) * track_span;
    let thumb_rect = Rect::from_center_size(Pos2::new(cx, thumb_y), Vec2::new(thumb_w, thumb_h));
    let thumb_fill = if response.hovered() || response.dragged() { Color32::WHITE } else { theme::THUMB_BG };
    painter.rect_filled(thumb_rect, 3.0, thumb_fill);
    painter.line_segment(
        [Pos2::new(thumb_rect.left() + 4.0, thumb_y), Pos2::new(thumb_rect.right() - 4.0, thumb_y)],
        Stroke::new(1.5, Color32::from_rgb(130, 138, 158)),
    );

    changed
}

/// Slim horizontal meter used in the channel tab app list.
pub fn horizontal_meter(ui: &mut egui::Ui, level: f32, accent: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, theme::TRACK_BG);
    let level = level.clamp(0.0, 1.0);
    if level > 0.0 {
        let filled = Rect::from_min_max(rect.min, Pos2::new(rect.left() + rect.width() * level, rect.bottom()));
        painter.rect_filled(filled, 3.0, if level > 0.95 { theme::MUTED_RED } else { accent });
    }
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
