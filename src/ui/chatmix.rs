use crate::model::ChannelKind;
use crate::ui::theme;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

pub fn draw_chatmix(ui: &mut egui::Ui, chatmix: &mut f32, width: f32) -> bool {
    let mut changed = false;

    egui::Frame::NONE
        .fill(theme::BG_STRIP)
        .stroke(Stroke::new(1.0, theme::BG_WINDOW))
        .corner_radius(egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 6,
        })
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("CHATMIX")
                        .size(10.5)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(theme::channel_icon(ChannelKind::Game))
                            .size(16.0)
                            .color(theme::channel_accent(ChannelKind::Game)),
                    );
                    ui.add_space(8.0);
                    let slider_w = (width - 108.0).max(100.0);
                    if draw_horizontal_chatmix_slider(ui, chatmix, slider_w) {
                        changed = true;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(theme::channel_icon(ChannelKind::Chat))
                            .size(16.0)
                            .color(theme::channel_accent(ChannelKind::Chat)),
                    );
                });
            });
        });

    changed
}

fn draw_horizontal_chatmix_slider(ui: &mut egui::Ui, value: &mut f32, width: f32) -> bool {
    let desired = Vec2::new(width, 24.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let mut changed = false;

    let thumb_w = 22.0;
    let thumb_h = 16.0;
    let track_left = rect.left() + thumb_w * 0.5;
    let track_right = rect.right() - thumb_w * 0.5;
    let track_span = (track_right - track_left).max(1.0);

    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let norm = ((pos.x - track_left) / track_span).clamp(0.0, 1.0);
            let new_val = norm * 2.0 - 1.0;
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
    let track_rect = Rect::from_min_max(
        Pos2::new(track_left, cy - 2.0),
        Pos2::new(track_right, cy + 2.0),
    );
    painter.rect_filled(track_rect, 2.0, theme::TRACK_BG);

    // Thumb
    let norm = ((*value).clamp(-1.0, 1.0) + 1.0) * 0.5;
    let thumb_x = track_left + norm * track_span;
    let thumb_rect = Rect::from_center_size(Pos2::new(thumb_x, cy), Vec2::new(thumb_w, thumb_h));
    painter.rect_filled(thumb_rect, 3.0, theme::THUMB_BG);

    // Vertical grip line on thumb
    painter.line_segment(
        [
            Pos2::new(thumb_x, thumb_rect.top() + 4.0),
            Pos2::new(thumb_x, thumb_rect.bottom() - 4.0),
        ],
        Stroke::new(1.5, Color32::from_rgb(130, 138, 158)),
    );

    changed
}
