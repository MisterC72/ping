//! Small vector icons painted with `egui::Painter` so the UI never depends on
//! font glyphs or emoji coverage.

use crate::model::ChannelKind;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};

pub fn channel_icon(ui: &mut egui::Ui, kind: ChannelKind, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint_channel_icon(ui.painter(), rect, kind, color);
}

pub fn paint_channel_icon(painter: &egui::Painter, rect: Rect, kind: ChannelKind, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.1).max(1.2), color);

    match kind {
        ChannelKind::Master => {
            // Three mini vertical fader bars with knobs.
            for (dx, ky) in [(-0.28, 0.18), (0.0, -0.18), (0.28, 0.08)] {
                let x = c.x + dx * s;
                painter.line_segment([Pos2::new(x, c.y - s * 0.34), Pos2::new(x, c.y + s * 0.34)], stroke);
                painter.line_segment(
                    [Pos2::new(x - s * 0.11, c.y + ky * s), Pos2::new(x + s * 0.11, c.y + ky * s)],
                    Stroke::new((s * 0.13).max(1.5), color),
                );
            }
        }
        ChannelKind::Game => {
            // Minimal controller outline.
            let body = Rect::from_center_size(c, Vec2::new(s * 0.86, s * 0.52));
            painter.rect_stroke(body, s * 0.22, stroke, egui::StrokeKind::Middle);
            let lx = c.x - s * 0.2;
            painter.line_segment([Pos2::new(lx - s * 0.08, c.y), Pos2::new(lx + s * 0.08, c.y)], stroke);
            painter.line_segment([Pos2::new(lx, c.y - s * 0.08), Pos2::new(lx, c.y + s * 0.08)], stroke);
            painter.circle_filled(Pos2::new(c.x + s * 0.16, c.y - s * 0.05), s * 0.055, color);
            painter.circle_filled(Pos2::new(c.x + s * 0.26, c.y + s * 0.06), s * 0.055, color);
        }
        ChannelKind::Chat => {
            // Speech bubble with three audio bars.
            let bubble = Rect::from_center_size(Pos2::new(c.x, c.y - s * 0.06), Vec2::new(s * 0.82, s * 0.58));
            painter.rect_stroke(bubble, s * 0.14, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.14, bubble.bottom()), Pos2::new(c.x - s * 0.24, c.y + s * 0.36)],
                stroke,
            );
            for (dx, h) in [(-0.18, 0.12), (0.0, 0.2), (0.18, 0.12)] {
                let x = c.x + dx * s;
                painter.line_segment([Pos2::new(x, bubble.center().y - h * s), Pos2::new(x, bubble.center().y + h * s)], stroke);
            }
        }
        ChannelKind::Media => {
            // Rounded square with play triangle.
            let box_rect = Rect::from_center_size(c, Vec2::new(s * 0.82, s * 0.64));
            painter.rect_stroke(box_rect, s * 0.14, stroke, egui::StrokeKind::Middle);
            let pts = vec![
                Pos2::new(c.x - s * 0.12, c.y - s * 0.16),
                Pos2::new(c.x - s * 0.12, c.y + s * 0.16),
                Pos2::new(c.x + s * 0.18, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        ChannelKind::Mic => {
            // Capsule mic on stand.
            let cap = Rect::from_center_size(Pos2::new(c.x, c.y - s * 0.14), Vec2::new(s * 0.34, s * 0.5));
            painter.rect_stroke(cap, s * 0.17, stroke, egui::StrokeKind::Middle);
            let stand_y = c.y + s * 0.2;
            painter.line_segment([Pos2::new(c.x - s * 0.26, c.y - s * 0.04), Pos2::new(c.x - s * 0.26, stand_y)], stroke);
            painter.line_segment([Pos2::new(c.x + s * 0.26, c.y - s * 0.04), Pos2::new(c.x + s * 0.26, stand_y)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.26, stand_y), Pos2::new(c.x + s * 0.26, stand_y)], stroke);
            painter.line_segment([Pos2::new(c.x, stand_y), Pos2::new(c.x, c.y + s * 0.38)], stroke);
            painter.line_segment([Pos2::new(c.x - s * 0.2, c.y + s * 0.38), Pos2::new(c.x + s * 0.2, c.y + s * 0.38)], stroke);
        }
        ChannelKind::Aux(_) => {
            // Diamond wave badge.
            let pts = vec![
                Pos2::new(c.x, c.y - s * 0.36),
                Pos2::new(c.x + s * 0.36, c.y),
                Pos2::new(c.x, c.y + s * 0.36),
                Pos2::new(c.x - s * 0.36, c.y),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.circle_filled(c, s * 0.1, color);
        }
    }
}

pub fn paint_speaker(painter: &egui::Painter, rect: Rect, color: Color32, muted: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.1).max(1.2), color);

    // Speaker body.
    let body = vec![
        Pos2::new(c.x - s * 0.34, c.y - s * 0.14),
        Pos2::new(c.x - s * 0.16, c.y - s * 0.14),
        Pos2::new(c.x + s * 0.06, c.y - s * 0.32),
        Pos2::new(c.x + s * 0.06, c.y + s * 0.32),
        Pos2::new(c.x - s * 0.16, c.y + s * 0.14),
        Pos2::new(c.x - s * 0.34, c.y + s * 0.14),
    ];
    painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));

    if muted {
        let a = Pos2::new(c.x + s * 0.16, c.y - s * 0.14);
        let b = Pos2::new(c.x + s * 0.38, c.y + s * 0.14);
        painter.line_segment([a, b], stroke);
        painter.line_segment([Pos2::new(b.x, a.y), Pos2::new(a.x, b.y)], stroke);
    } else {
        painter.line_segment(
            [Pos2::new(c.x + s * 0.2, c.y - s * 0.14), Pos2::new(c.x + s * 0.2, c.y + s * 0.14)],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(c.x + s * 0.34, c.y - s * 0.24), Pos2::new(c.x + s * 0.34, c.y + s * 0.24)],
            stroke,
        );
    }
}

pub fn speaker_button(
    ui: &mut egui::Ui,
    size: Vec2,
    fill: Color32,
    stroke: Stroke,
    icon_color: Color32,
    muted: bool,
    hover: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let bg = if response.hovered() {
        fill.linear_multiply(1.18)
    } else {
        fill
    };
    ui.painter().rect(rect, egui::CornerRadius::same(5), bg, stroke, egui::StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size.y * 0.62));
    paint_speaker(ui.painter(), icon_rect, icon_color, muted);
    response.on_hover_text(hover).clicked()
}
