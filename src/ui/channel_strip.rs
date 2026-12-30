use crate::audio::{Device, Session};
use crate::model::{endpoint_ids_match, ChannelKind, ChannelState};
use crate::ui::theme;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

pub struct StripOutput {
    pub volume_changed: bool,
    pub mute_toggled: bool,
    pub device_changed: Option<String>,
    pub assign_app: Option<(String, u32)>,
    pub unassign_app: Option<(String, u32)>,
    pub remove_aux: bool,
}

#[derive(Clone)]
pub struct DraggedApp {
    pub app_key: String,
    pub process_id: u32,
    pub display_name: String,
}

pub fn draw_channel_strip(
    ui: &mut egui::Ui,
    channel: &mut ChannelState,
    devices: &[Device],
    routed_sessions: &[&Session],
    all_channels: &[ChannelState],
    width: f32,
) -> StripOutput {
    let mut out = StripOutput {
        volume_changed: false,
        mute_toggled: false,
        device_changed: None,
        assign_app: None,
        unassign_app: None,
        remove_aux: false,
    };

    let accent = theme::channel_accent(channel.kind);
    let icon = theme::channel_icon(channel.kind);
    let is_master = channel.kind == ChannelKind::Master;

    egui::Frame::NONE
        .fill(theme::BG_STRIP)
        .stroke(Stroke::new(1.0, theme::BG_WINDOW))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                // 1. Colored Channel Header
                egui::Frame::NONE
                    .fill(theme::BG_STRIP_HEADER)
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                ui.label(
                                    RichText::new(format!("{icon}  {}", channel.name))
                                        .size(13.5)
                                        .strong()
                                        .color(accent),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if matches!(channel.kind, ChannelKind::Aux(_)) {
                                    if ui
                                        .small_button(RichText::new("✕").size(11.0).color(theme::TEXT_MUTED))
                                        .on_hover_text("Remove aux channel")
                                        .clicked()
                                    {
                                        out.remove_aux = true;
                                    }
                                } else {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(RichText::new("⚙").size(12.0).color(theme::TEXT_MUTED))
                                            .fill(theme::BG_PILL)
                                            .corner_radius(egui::CornerRadius::same(10)),
                                    );
                                }
                            });
                        });
                    });

                // 2. PRESETS Row
                egui::Frame::NONE
                    .fill(theme::BG_STRIP)
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        if is_master {
                            ui.label(RichText::new("PRESETS").size(10.5).color(theme::TEXT_MUTED));
                        } else {
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{icon}  {}", channel.preset))
                                                .size(11.5)
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                    },
                                );
                            });
                        }
                    });
                draw_h_divider(ui, width);

                // 3. DEVICES Row
                egui::Frame::NONE
                    .fill(theme::BG_STRIP)
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        if is_master {
                            ui.label(RichText::new("DEVICES").size(10.5).color(theme::TEXT_MUTED));
                        } else {
                            let filtered: Vec<&Device> = devices
                                .iter()
                                .filter(|d| d.is_capture == channel.kind.is_input())
                                .collect();
                            let selected_name = channel
                                .device_id
                                .as_deref()
                                .and_then(|id| {
                                    filtered
                                        .iter()
                                        .find(|d| endpoint_ids_match(&d.id, id))
                                        .map(|d| d.name.as_str())
                                })
                                .unwrap_or("No device");

                            ui.horizontal(|ui| {
                                let combo_w = (width - 68.0).max(90.0);
                                egui::ComboBox::from_id_salt(("dev_pick", &channel.id))
                                    .width(combo_w)
                                    .selected_text(
                                        RichText::new(truncate_str(selected_name, 20))
                                            .size(11.0)
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .show_ui(ui, |ui| {
                                        for dev in &filtered {
                                            let is_sel = channel
                                                .device_id
                                                .as_deref()
                                                .is_some_and(|id| endpoint_ids_match(&dev.id, id));
                                            if ui.selectable_label(is_sel, &dev.name).clicked() {
                                                channel.device_id = Some(dev.id.clone());
                                                out.device_changed = Some(dev.id.clone());
                                            }
                                        }
                                    });

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{}%", (channel.volume * 100.0).round() as i32))
                                            .size(10.5)
                                            .color(theme::TEXT_MUTED),
                                    );
                                });
                            });
                        }
                    });
                draw_h_divider(ui, width);

                // 4. Vertical Fader + Mute Button
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    if draw_vertical_fader(ui, &channel.id, &mut channel.volume, 200.0) {
                        out.volume_changed = true;
                    }
                    ui.add_space(12.0);
                    let mute_icon = if channel.muted { "🔇" } else { "🔊" };
                    let mute_btn = egui::Button::new(
                        RichText::new(mute_icon).size(13.0).color(if channel.muted {
                            Color32::WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        }),
                    )
                    .fill(if channel.muted {
                        theme::MUTED_RED
                    } else {
                        theme::BG_PILL
                    })
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(5))
                    .min_size(egui::vec2(30.0, 26.0));

                    if ui.add(mute_btn).clicked() {
                        channel.muted = !channel.muted;
                        out.mute_toggled = true;
                    }
                });
                ui.add_space(12.0);

                // 5. Apps Box (Drop Target for routable channels, Pool for Master)
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if is_master { "Apps to be routed" } else { "Apps" })
                                    .size(11.0)
                                    .color(theme::TEXT_MUTED),
                            );
                        });
                        ui.add_space(5.0);

                        let can_drop = channel.kind.is_routable();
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
                                        if routed_sessions.is_empty() {
                                            ui.label(
                                                RichText::new(if is_master {
                                                    "No unrouted apps"
                                                } else if channel.kind == ChannelKind::Mic {
                                                    "Input channel"
                                                } else {
                                                    "Drop apps here"
                                                })
                                                .size(10.5)
                                                .color(theme::TEXT_MUTED),
                                            );
                                        } else {
                                            for session in routed_sessions {
                                                let app_key = session.name.to_lowercase();
                                                let payload = DraggedApp {
                                                    app_key: app_key.clone(),
                                                    process_id: session.process_id,
                                                    display_name: session.name.clone(),
                                                };
                                                let resp = ui
                                                    .dnd_drag_source(
                                                        egui::Id::new(("app_drag", &channel.id, session.process_id)),
                                                        payload,
                                                        |ui| {
                                                            egui::Frame::NONE
                                                                .fill(theme::BG_PILL)
                                                                .corner_radius(egui::CornerRadius::same(5))
                                                                .inner_margin(egui::Margin::symmetric(8, 4))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        ui.label(
                                                                            RichText::new(truncate_str(&session.name, 16))
                                                                                .size(11.0)
                                                                                .color(theme::TEXT_PRIMARY),
                                                                        );
                                                                        ui.with_layout(
                                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                                            |ui| {
                                                                                if !is_master
                                                                                    && ui
                                                                                        .small_button(
                                                                                            RichText::new("×")
                                                                                                .size(10.5)
                                                                                                .color(theme::TEXT_MUTED),
                                                                                        )
                                                                                        .clicked()
                                                                                {
                                                                                    out.unassign_app =
                                                                                        Some((app_key.clone(), session.process_id));
                                                                                }
                                                                            },
                                                                        );
                                                                    });
                                                                });
                                                        },
                                                    )
                                                    .response;

                                                // Context menu fallback for quick click assignment
                                                resp.context_menu(|ui| {
                                                    ui.label(RichText::new(&session.name).strong().size(11.0));
                                                    ui.separator();
                                                    for target in all_channels {
                                                        if target.kind.is_routable() && target.id != channel.id {
                                                            if ui.button(format!("Route to {}", target.name)).clicked() {
                                                                out.assign_app = Some((
                                                                    format!("{}:{}", target.id, app_key),
                                                                    session.process_id,
                                                                ));
                                                                ui.close_menu();
                                                            }
                                                        }
                                                    }
                                                    if !is_master && ui.button("Unassign").clicked() {
                                                        out.unassign_app = Some((app_key.clone(), session.process_id));
                                                        ui.close_menu();
                                                    }
                                                });
                                                ui.add_space(3.0);
                                            }
                                        }
                                    });
                            },
                        );

                        if can_drop {
                            if let Some(dragged) = dropped {
                                out.assign_app = Some((
                                    format!("{}:{}", channel.id, dragged.app_key),
                                    dragged.process_id,
                                ));
                            }
                        }
                    });
            });
        });

    out
}

fn draw_h_divider(ui: &mut egui::Ui, width: f32) {
    let rect = ui.allocate_space(Vec2::new(width, 1.0)).1;
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.top()), Pos2::new(rect.right(), rect.top())],
        Stroke::new(1.0, theme::BG_WINDOW),
    );
}

fn draw_vertical_fader(ui: &mut egui::Ui, id: &str, value: &mut f32, height: f32) -> bool {
    let desired = Vec2::new(36.0, height);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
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

    let painter = ui.painter_at(rect);
    let cx = rect.center().x;

    // Track
    let track_rect = Rect::from_min_max(
        Pos2::new(cx - 2.0, track_top),
        Pos2::new(cx + 2.0, track_bottom),
    );
    painter.rect_filled(track_rect, 2.0, theme::TRACK_BG);

    // Thumb
    let thumb_y = track_bottom - (*value).clamp(0.0, 1.0) * track_span;
    let thumb_rect = Rect::from_center_size(Pos2::new(cx, thumb_y), Vec2::new(thumb_w, thumb_h));
    painter.rect_filled(thumb_rect, 3.0, theme::THUMB_BG);

    // Center grip line on thumb
    painter.line_segment(
        [
            Pos2::new(thumb_rect.left() + 4.0, thumb_y),
            Pos2::new(thumb_rect.right() - 4.0, thumb_y),
        ],
        Stroke::new(1.5, Color32::from_rgb(130, 138, 158)),
    );

    let _ = id;
    changed
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
