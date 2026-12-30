use crate::audio::Device;
use crate::model::{endpoint_ids_match, AppGroup, ChannelKind, ChannelState, Edit, MixerConfig};
use crate::ui::icons;
use crate::ui::theme::Palette;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

#[derive(Clone)]
pub struct DraggedApp {
    pub app_key: String,
}

pub struct StripProps<'a> {
    pub palette: Palette,
    pub channel: &'a ChannelState,
    pub config: &'a MixerConfig,
    pub devices: &'a [Device],
    pub apps: &'a [AppGroup],
    pub effective_device: Option<&'a str>,
    pub meter: f32,
    pub width: f32,
    pub fader_height: f32,
    pub apps_height: f32,
}

pub fn draw_channel_strip(ui: &mut egui::Ui, props: StripProps<'_>, edits: &mut Vec<Edit>) {
    let StripProps { palette, channel, config, devices, apps, effective_device, meter, width, fader_height, apps_height } = props;
    let accent = palette.channel_accent(channel.kind);
    let is_master = channel.kind == ChannelKind::Master;

    egui::Frame::NONE
        .fill(palette.bg_strip)
        .stroke(Stroke::new(1.0, palette.border_subtle))
        .corner_radius(egui::CornerRadius::same(8))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                // 1. Channel header
                egui::Frame::NONE
                    .fill(palette.bg_strip_header)
                    .corner_radius(egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                ui.horizontal(|ui| {
                                    icons::channel_icon(ui, channel.kind, accent, 16.0);
                                    ui.add_space(6.0);
                                    ui.label(RichText::new(&channel.name).size(13.5).strong().color(accent));
                                });
                            });
                            if matches!(channel.kind, ChannelKind::Aux(_)) {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .small_button(RichText::new("×").size(13.0).color(palette.text_muted))
                                        .on_hover_text("Remove aux channel")
                                        .clicked()
                                    {
                                        edits.push(Edit::RemoveAux(channel.id.clone()));
                                    }
                                });
                            }
                        });
                    });

                // 2. Device row (fixed height taller than ComboBox so every column aligns to the pixel)
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    let row_h = 26.0;
                    ui.set_width((width - 20.0).max(60.0));
                    ui.set_min_height(row_h);
                    ui.allocate_ui_with_layout(
                        Vec2::new(width - 20.0, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if is_master {
                                let default_name = devices
                                    .iter()
                                    .find(|d| !d.is_capture && d.is_default)
                                    .map(|d| d.name.as_str())
                                    .unwrap_or("Windows default");
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("Default: {}", truncate(default_name, 22)))
                                            .size(10.5)
                                            .color(palette.text_muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(format!("Unrouted apps play on: {default_name}"));
                            } else {
                                device_row(ui, palette, channel, config, devices, effective_device, width - 20.0, edits);
                            }
                        },
                    );
                });
                h_divider(ui, palette, width);

                // 3. Fader + live meter + volume readout + mute
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    let mut volume = channel.volume;
                    if vertical_fader(ui, palette, &mut volume, meter, accent, fader_height) {
                        edits.push(Edit::ChannelVolume(channel.id.clone(), volume));
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("{}%", (channel.volume * 100.0).round() as i32))
                            .size(11.0)
                            .color(if channel.muted { palette.muted_red } else { palette.text_muted }),
                    );
                    ui.add_space(8.0);
                    let mute_clicked = icons::speaker_button(
                        ui,
                        Vec2::new(34.0, 26.0),
                        if channel.muted { palette.muted_red } else { palette.bg_pill },
                        Stroke::new(1.0, palette.border_subtle),
                        if channel.muted { Color32::WHITE } else { palette.text_primary },
                        channel.muted,
                        if channel.muted { "Unmute" } else { "Mute" },
                    );
                    if mute_clicked {
                        edits.push(Edit::ChannelMute(channel.id.clone(), !channel.muted));
                    }
                });
                ui.add_space(12.0);

                // 4. Apps box (drop target)
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width((width - 20.0).max(60.0));
                    ui.label(
                        RichText::new(if is_master { "Apps to be routed" } else { "Apps" })
                            .size(11.0)
                            .color(palette.text_muted),
                    );
                    ui.add_space(5.0);
                    apps_box(ui, palette, channel, config, apps, width - 20.0, apps_height, edits);
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn device_row(
    ui: &mut egui::Ui,
    palette: Palette,
    channel: &ChannelState,
    config: &MixerConfig,
    devices: &[Device],
    effective_device: Option<&str>,
    inner_width: f32,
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
        // Match the device select box background to the page background.
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = palette.bg_window;
        visuals.widgets.inactive.bg_fill = palette.bg_window;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border_subtle);
        visuals.widgets.hovered.weak_bg_fill = palette.bg_pill;
        visuals.widgets.hovered.bg_fill = palette.bg_pill;
        visuals.widgets.open.weak_bg_fill = palette.bg_window;
        visuals.widgets.open.bg_fill = palette.bg_window;

        let combo_w = (inner_width - if on_fallback { 22.0 } else { 0.0 }).max(80.0);
        egui::ComboBox::from_id_salt(("dev_pick", &channel.id))
            .width(combo_w)
            .selected_text(RichText::new(truncate(&selected_name, 22)).size(11.0).color(palette.text_primary))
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
            ui.label(RichText::new("!").size(12.0).strong().color(palette.warning))
                .on_hover_text(format!("{primary} is unavailable — using fallback"));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn apps_box(
    ui: &mut egui::Ui,
    palette: Palette,
    channel: &ChannelState,
    config: &MixerConfig,
    apps: &[AppGroup],
    inner_width: f32,
    box_height: f32,
    edits: &mut Vec<Edit>,
) {
    let is_master = channel.kind == ChannelKind::Master;
    let accepts_drop = channel.kind.is_routable() || is_master;
    let is_dragging = accepts_drop && egui::DragAndDrop::has_payload_of_type::<DraggedApp>(ui.ctx());
    let border_color = if is_dragging {
        palette.channel_accent(channel.kind).linear_multiply(0.85)
    } else {
        palette.border_subtle
    };

    // egui's dnd_drop_zone paints using visuals.widgets.{inactive,active}.bg_fill/bg_stroke
    // rather than frame.fill/frame.stroke, so override them in a local scope.
    let dropped = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.bg_fill = palette.bg_apps_box;
            visuals.widgets.inactive.weak_bg_fill = palette.bg_apps_box;
            visuals.widgets.inactive.bg_stroke = Stroke::new(if is_dragging { 1.5 } else { 1.0 }, border_color);
            visuals.widgets.active.bg_fill = palette.bg_pill;
            visuals.widgets.active.bg_stroke = Stroke::new(1.5, palette.channel_accent(channel.kind));

            let (_, dropped) = ui.dnd_drop_zone::<DraggedApp, ()>(
                egui::Frame::NONE
                    .fill(palette.bg_apps_box)
                    .stroke(Stroke::new(if is_dragging { 1.5 } else { 1.0 }, border_color))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(6)),
                |ui| {
                    ui.set_min_size(egui::vec2((inner_width - 14.0).max(60.0), box_height));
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
                                ui.label(RichText::new(hint).size(10.5).color(palette.text_muted));
                            }
                            for app in apps {
                                app_pill(ui, palette, channel, config, app, edits);
                                ui.add_space(4.0);
                            }
                        });
                },
            );
            dropped
        })
        .inner;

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

fn app_pill(
    ui: &mut egui::Ui,
    palette: Palette,
    channel: &ChannelState,
    config: &MixerConfig,
    app: &AppGroup,
    edits: &mut Vec<Edit>,
) {
    let is_master = channel.kind == ChannelKind::Master;
    let (pill_fill, pill_border) = palette.app_pill_colors(channel.kind);
    let payload = DraggedApp { app_key: app.key.clone() };
    let response = ui
        .dnd_drag_source(egui::Id::new(("app_drag", &channel.id, &app.key)), payload, |ui| {
            egui::Frame::NONE
                .fill(pill_fill)
                .stroke(Stroke::new(1.0, pill_border))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let muted = config.app_muted.contains(&app.key);
                        let label = RichText::new(truncate(&app.name, 18)).size(11.0);
                        ui.label(if muted {
                            label.color(palette.text_muted).strikethrough()
                        } else {
                            label.color(palette.text_primary)
                        });
                        if app.pids.len() > 1 {
                            ui.label(RichText::new(format!("×{}", app.pids.len())).size(9.5).color(palette.text_muted));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !is_master
                                && ui
                                    .small_button(RichText::new("×").size(10.5).color(palette.text_muted))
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

pub fn h_divider(ui: &mut egui::Ui, palette: Palette, width: f32) {
    let rect = ui.allocate_space(Vec2::new(width, 1.0)).1;
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.top()), Pos2::new(rect.right(), rect.top())],
        Stroke::new(1.0, palette.bg_window),
    );
}

/// Vertical fader with a live level meter beside the track. Double-click resets to 100%.
pub fn vertical_fader(ui: &mut egui::Ui, palette: Palette, value: &mut f32, meter: f32, accent: Color32, height: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(76.0, height), Sense::click_and_drag());
    let mut changed = false;

    let thumb_h = 26.0;
    let thumb_w = 22.0;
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
    let cx = rect.center().x - 16.0;

    painter.rect_filled(
        Rect::from_min_max(Pos2::new(cx - 3.0, track_top), Pos2::new(cx + 3.0, track_bottom)),
        3.0,
        palette.track_bg,
    );

    let meter_x = rect.center().x + 16.0;
    let meter_half_w = 5.0;
    let meter_bg = Rect::from_min_max(
        Pos2::new(meter_x - meter_half_w, track_top),
        Pos2::new(meter_x + meter_half_w, track_bottom),
    );
    painter.rect_filled(meter_bg, 4.0, palette.track_bg);
    let level = meter.clamp(0.0, 1.0);
    if level > 0.0 {
        let top = track_bottom - level * track_span;
        let color = if level > 0.95 { palette.muted_red } else { accent };
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(meter_x - meter_half_w, top), meter_bg.max),
            4.0,
            color,
        );
    }

    let thumb_y = track_bottom - value.clamp(0.0, 1.0) * track_span;
    let thumb_rect = Rect::from_center_size(Pos2::new(cx, thumb_y), Vec2::new(thumb_w, thumb_h));
    let thumb_fill = if response.hovered() || response.dragged() {
        if palette.is_light { Color32::from_rgb(28, 32, 44) } else { Color32::WHITE }
    } else {
        palette.thumb_bg
    };
    painter.rect_filled(thumb_rect, 4.0, thumb_fill);
    painter.line_segment(
        [Pos2::new(thumb_rect.left() + 5.0, thumb_y), Pos2::new(thumb_rect.right() - 5.0, thumb_y)],
        Stroke::new(1.5, palette.thumb_grip),
    );

    changed
}

/// Slim horizontal meter used in the channel tab app list.
pub fn horizontal_meter(ui: &mut egui::Ui, palette: Palette, level: f32, accent: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, palette.track_bg);
    let level = level.clamp(0.0, 1.0);
    if level > 0.0 {
        let filled = Rect::from_min_max(rect.min, Pos2::new(rect.left() + rect.width() * level, rect.bottom()));
        painter.rect_filled(filled, 3.0, if level > 0.95 { palette.muted_red } else { accent });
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
