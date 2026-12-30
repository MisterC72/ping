use crate::model::ChannelKind;
use egui::Color32;

pub const BG_WINDOW: Color32 = Color32::from_rgb(27, 30, 39);
pub const BG_STRIP_HEADER: Color32 = Color32::from_rgb(20, 22, 29);
pub const BG_STRIP: Color32 = Color32::from_rgb(37, 40, 49);
pub const BG_APPS_BOX: Color32 = Color32::from_rgb(31, 34, 43);
pub const BG_AUX_PANEL: Color32 = Color32::from_rgb(20, 22, 29);
pub const BG_PILL: Color32 = Color32::from_rgb(45, 49, 60);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 52, 65);
pub const DIVIDER: Color32 = Color32::from_rgb(42, 46, 58);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 238, 245);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(130, 137, 156);

pub const TAB_ACTIVE_BG: Color32 = Color32::from_rgb(79, 83, 168);
pub const TRACK_BG: Color32 = Color32::from_rgb(21, 23, 30);
pub const THUMB_BG: Color32 = Color32::from_rgb(242, 244, 248);
pub const MUTED_RED: Color32 = Color32::from_rgb(224, 92, 108);
pub const WARNING: Color32 = Color32::from_rgb(245, 186, 70);
pub const SUCCESS: Color32 = Color32::from_rgb(41, 201, 142);

pub fn channel_accent(kind: ChannelKind) -> Color32 {
    match kind {
        ChannelKind::Master => Color32::from_rgb(106, 123, 255),
        ChannelKind::Game => Color32::from_rgb(41, 201, 142),
        ChannelKind::Chat => Color32::from_rgb(56, 182, 246),
        ChannelKind::Media => Color32::from_rgb(241, 76, 139),
        ChannelKind::Mic => Color32::from_rgb(245, 166, 35),
        ChannelKind::Aux(_) => Color32::from_rgb(167, 123, 255),
    }
}

pub fn channel_icon(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Master => "≡",
        ChannelKind::Game => "🎮",
        ChannelKind::Chat => "💬",
        ChannelKind::Media => "▶",
        ChannelKind::Mic => "🎤",
        ChannelKind::Aux(_) => "◈",
    }
}
