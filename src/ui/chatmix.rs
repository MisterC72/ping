use crate::model::{chatmix_gains, ChannelKind};
use crate::ui::{icons, theme};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

pub fn draw_chatmix(ui: &mut egui::Ui, chatmix: &mut f32, width: f32) -> bool {
    let mut changed = false;
    let (game_gain, chat_gain) = chatmix_gains(*chatmix);
    let game_pct = (game_gain * 100.0).round() as i32;
    let chat_pct = (chat_gain * 100.0).round() as i32;
    let game_color = theme::channel_accent(ChannelKind::Game);
    let chat_color = theme::channel_accent(ChannelKind::Chat);

    egui::Frame::NONE
        .fill(theme::BG_STRIP)
        .stroke(Stroke::new(1.0, theme::BG_WINDOW))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("CHATMIX").size(10.0).strong().color(theme::TEXT_MUTED));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    icons::channel_icon(ui, ChannelKind::Game, game_color, 18.0);
                    ui.add_sized(
                        [36.0, 18.0],
                        egui::Label::new(
                            RichText::new(format!("{game_pct}%"))
                                .size(11.0)
                                .color(if game_pct < 100 { theme::TEXT_MUTED } else { game_color }),
                        ),
                    );
                    ui.add_space(6.0);
                    let slider_w = (width - 188.0).max(100.0);
                    if draw_horizontal_chatmix_slider(ui, chatmix, slider_w) {
                        changed = true;
                    }
                    ui.add_space(6.0);
                    ui.add_sized(
                        [36.0, 18.0],
                        egui::Label::new(
                            RichText::new(format!("{chat_pct}%"))
                                .size(11.0)
                                .color(if chat_pct < 100 { theme::TEXT_MUTED } else { chat_color }),
                        ),
                    );
                    icons::channel_icon(ui, ChannelKind::Chat, chat_color, 18.0);
                });
            });
        });

    changed
}

fn draw_horizontal_chatmix_slider(ui: &mut egui::Ui, value: &mut f32, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click_and_drag());
    let mut changed = false;

    let thumb_w = 22.0;
    let thumb_h = 16.0;
    let track_left = rect.left() + thumb_w * 0.5;
    let track_right = rect.right() - thumb_w * 0.5;
    let track_span = (track_right - track_left).max(1.0);
    let center_x = track_left + track_span * 0.5;

    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let norm = ((pos.x - track_left) / track_span).clamp(0.0, 1.0);
            let mut new_val = norm * 2.0 - 1.0;
            // Subtle snap to exact center (0) when dragged close.
            if new_val.abs() < 0.04 {
                new_val = 0.0;
            }
            if (new_val - *value).abs() > f32::EPSILON {
                *value = new_val;
                changed = true;
            }
        }
    }
    if response.double_clicked() {
        *value = 0.0;
        changed = true;
    }

    let painter = ui.painter_at(rect);
    let cy = rect.center().y;

    // Track
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(track_left, cy - 2.0), Pos2::new(track_right, cy + 2.0)),
        2.0,
        theme::TRACK_BG,
    );

    // Center "0" tick mark (visible above and below the thumb even at center)
    painter.line_segment(
        [Pos2::new(center_x, rect.top() + 1.0), Pos2::new(center_x, rect.bottom() - 1.0)],
        Stroke::new(1.5, theme::TEXT_MUTED.linear_multiply(0.75)),
    );

    // Thumb
    let norm = ((*value).clamp(-1.0, 1.0) + 1.0) * 0.5;
    let thumb_x = track_left + norm * track_span;
    let thumb_rect = Rect::from_center_size(Pos2::new(thumb_x, cy), Vec2::new(thumb_w, thumb_h));
    painter.rect_filled(thumb_rect, 3.0, theme::THUMB_BG);
    painter.line_segment(
        [Pos2::new(thumb_x, thumb_rect.top() + 4.0), Pos2::new(thumb_x, thumb_rect.bottom() - 4.0)],
        Stroke::new(1.5, Color32::from_rgb(130, 138, 158)),
    );

    response.on_hover_text("Double-click to center (0)");

    changed
}
