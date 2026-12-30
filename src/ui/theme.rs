use crate::model::ChannelKind;
use egui::Color32;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_light: bool,
    pub bg_window: Color32,
    pub bg_strip_header: Color32,
    pub bg_strip: Color32,
    pub bg_apps_box: Color32,
    pub bg_pill: Color32,
    pub border_subtle: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub tab_active_bg: Color32,
    pub track_bg: Color32,
    pub thumb_bg: Color32,
    pub thumb_grip: Color32,
    pub muted_red: Color32,
    pub warning: Color32,
    pub success: Color32,
}

impl Palette {
    pub fn for_mode(light: bool) -> Self {
        if light {
            Self::light()
        } else {
            Self::dark()
        }
    }

    pub fn dark() -> Self {
        let bg_window = Color32::from_rgb(24, 26, 34);
        Self {
            is_light: false,
            bg_window,
            bg_strip_header: Color32::from_rgb(18, 20, 27),
            bg_strip: Color32::from_rgb(35, 38, 47),
            // Same color as page background.
            bg_apps_box: bg_window,
            bg_pill: Color32::from_rgb(44, 48, 59),
            border_subtle: Color32::from_rgb(48, 52, 65),
            divider: Color32::from_rgb(42, 46, 58),
            text_primary: Color32::from_rgb(235, 238, 245),
            text_muted: Color32::from_rgb(130, 137, 156),
            tab_active_bg: Color32::from_rgb(79, 83, 168),
            track_bg: Color32::from_rgb(19, 21, 28),
            thumb_bg: Color32::from_rgb(242, 244, 248),
            thumb_grip: Color32::from_rgb(130, 138, 158),
            muted_red: Color32::from_rgb(224, 92, 108),
            warning: Color32::from_rgb(245, 186, 70),
            success: Color32::from_rgb(41, 201, 142),
        }
    }

    pub fn light() -> Self {
        let bg_window = Color32::from_rgb(236, 239, 245);
        Self {
            is_light: true,
            bg_window,
            bg_strip_header: Color32::from_rgb(228, 232, 240),
            bg_strip: Color32::from_rgb(249, 250, 253),
            // Same color as page background.
            bg_apps_box: bg_window,
            bg_pill: Color32::from_rgb(232, 236, 243),
            border_subtle: Color32::from_rgb(206, 212, 224),
            divider: Color32::from_rgb(214, 220, 230),
            text_primary: Color32::from_rgb(28, 32, 44),
            text_muted: Color32::from_rgb(100, 108, 126),
            tab_active_bg: Color32::from_rgb(79, 83, 168),
            track_bg: Color32::from_rgb(214, 220, 231),
            thumb_bg: Color32::from_rgb(46, 52, 68),
            thumb_grip: Color32::from_rgb(215, 220, 230),
            muted_red: Color32::from_rgb(212, 66, 84),
            warning: Color32::from_rgb(196, 130, 18),
            success: Color32::from_rgb(24, 158, 108),
        }
    }

    pub fn channel_accent(self, kind: ChannelKind) -> Color32 {
        if self.is_light {
            match kind {
                ChannelKind::Master => Color32::from_rgb(76, 92, 218),
                ChannelKind::Game => Color32::from_rgb(22, 154, 106),
                ChannelKind::Chat => Color32::from_rgb(22, 136, 204),
                ChannelKind::Media => Color32::from_rgb(204, 48, 108),
                ChannelKind::Mic => Color32::from_rgb(206, 128, 14),
                ChannelKind::Aux(_) => Color32::from_rgb(126, 82, 214),
            }
        } else {
            match kind {
                ChannelKind::Master => Color32::from_rgb(106, 123, 255),
                ChannelKind::Game => Color32::from_rgb(41, 201, 142),
                ChannelKind::Chat => Color32::from_rgb(56, 182, 246),
                ChannelKind::Media => Color32::from_rgb(241, 76, 139),
                ChannelKind::Mic => Color32::from_rgb(245, 166, 35),
                ChannelKind::Aux(_) => Color32::from_rgb(167, 123, 255),
            }
        }
    }

    /// Subtle tinted fill and crisp border for an app pill inside a channel.
    pub fn app_pill_colors(self, kind: ChannelKind) -> (Color32, Color32) {
        let accent = self.channel_accent(kind);
        let alpha = if self.is_light { 0.16 } else { 0.22 };
        let fill = blend(self.bg_apps_box, accent, alpha);
        let border = blend(self.bg_apps_box, accent, if self.is_light { 0.45 } else { 0.55 });
        (fill, border)
    }
}

fn blend(base: Color32, tint: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    Color32::from_rgb(
        (base.r() as f32 * inv + tint.r() as f32 * t).round() as u8,
        (base.g() as f32 * inv + tint.g() as f32 * t).round() as u8,
        (base.b() as f32 * inv + tint.b() as f32 * t).round() as u8,
    )
}
