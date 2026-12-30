use crate::model::ChannelState;
use crate::ui::theme;
use egui::{Color32, RichText, Stroke};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActiveTab {
    Mixer,
    Channel(String),
}

pub struct HeaderAction {
    pub refresh_clicked: bool,
    pub settings_clicked: bool,
    pub add_aux_clicked: bool,
}

pub fn draw_header(
    ui: &mut egui::Ui,
    active_tab: &mut ActiveTab,
    channels: &[ChannelState],
) -> HeaderAction {
    let mut refresh_clicked = false;
    let mut settings_clicked = false;
    let mut add_aux_clicked = false;

    ui.vertical(|ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ping").size(18.0).strong().color(theme::TEXT_PRIMARY));
            ui.add_space(6.0);
            ui.label(RichText::new("audio router").size(11.0).color(theme::TEXT_MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new(RichText::new("Refresh").size(12.0).color(theme::TEXT_PRIMARY))
                    .fill(theme::BG_PILL)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    refresh_clicked = true;
                }
                let settings = egui::Button::new(RichText::new("Settings").size(12.0).color(theme::TEXT_PRIMARY))
                    .fill(theme::BG_PILL)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(egui::CornerRadius::same(6));
                if ui.add(settings).clicked() {
                    settings_clicked = true;
                }
            });
        });

        ui.add_space(6.0);
        let rect = ui.available_rect_before_wrap();
        ui.painter().line_segment(
            [egui::pos2(rect.left(), rect.top()), egui::pos2(rect.right(), rect.top())],
            Stroke::new(1.0, theme::DIVIDER),
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let is_mixer = *active_tab == ActiveTab::Mixer;
            let mixer_btn = egui::Button::new(
                RichText::new("Mixer")
                    .size(13.5)
                    .strong()
                    .color(if is_mixer { Color32::WHITE } else { theme::TEXT_PRIMARY }),
            )
            .fill(if is_mixer { theme::TAB_ACTIVE_BG } else { Color32::TRANSPARENT })
            .corner_radius(egui::CornerRadius::same(6))
            .min_size(egui::vec2(64.0, 30.0));
            if ui.add(mixer_btn).clicked() {
                *active_tab = ActiveTab::Mixer;
            }

            ui.add_space(6.0);
            ui.label(RichText::new("|").size(16.0).color(theme::DIVIDER));
            ui.add_space(6.0);

            for channel in channels {
                if channel.id == "master" {
                    continue;
                }
                let is_active = matches!(active_tab, ActiveTab::Channel(ref id) if id == &channel.id);
                let label = format_tab_name(&channel.name);
                let tab_btn = egui::Button::new(
                    RichText::new(label)
                        .size(13.5)
                        .strong()
                        .color(if is_active { Color32::WHITE } else { theme::TEXT_PRIMARY }),
                )
                .fill(if is_active { theme::TAB_ACTIVE_BG } else { Color32::TRANSPARENT })
                .corner_radius(egui::CornerRadius::same(6))
                .min_size(egui::vec2(56.0, 30.0));
                if ui.add(tab_btn).clicked() {
                    *active_tab = ActiveTab::Channel(channel.id.clone());
                }
                ui.add_space(4.0);
            }

            let add_btn = egui::Button::new(
                RichText::new("+").size(16.0).strong().color(theme::TEXT_MUTED),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(6))
            .min_size(egui::vec2(30.0, 30.0));
            if ui.add(add_btn).on_hover_text("Add aux channel").clicked() {
                add_aux_clicked = true;
            }
        });
        ui.add_space(6.0);
    });

    HeaderAction { refresh_clicked, settings_clicked, add_aux_clicked }
}

fn format_tab_name(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}
