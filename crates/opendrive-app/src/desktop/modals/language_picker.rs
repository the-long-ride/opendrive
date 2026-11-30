//! Language selector in the Settings header.

use crate::design::i18n::translate;
use crate::design::icons::svg_icon_texture;
use crate::desktop::UiAction;
use eframe::egui;
use opendrive_core::UiLanguage;

#[cfg(test)]
#[path = "language_picker_tests.rs"]
mod language_picker_tests;

const LANGUAGES: [(UiLanguage, &str, &str); 7] = [
    (UiLanguage::English, "EN", "English"),
    (UiLanguage::Vietnamese, "VI", "Tiếng Việt"),
    (UiLanguage::Spanish, "ES", "Español"),
    (UiLanguage::Chinese, "ZH", "简体中文"),
    (UiLanguage::Japanese, "JA", "日本語"),
    (UiLanguage::Korean, "KO", "한국어"),
    (UiLanguage::Russian, "RU", "Русский"),
];

pub(super) fn language_picker(ui: &mut egui::Ui, current: UiLanguage, actions: &mut Vec<UiAction>) {
    let compact = ui.available_width() < 120.0;
    let (_, code, name) = LANGUAGES
        .iter()
        .find(|(language, _, _)| *language == current)
        .unwrap();
    let globe = svg_icon_texture(
        ui.ctx(),
        "settings_language_globe",
        include_bytes!("../../../assets/globe.svg"),
    );
    let icon = egui::Atom::paint(egui::Vec2::splat(15.0), move |ui, args| {
        ui.painter().image(
            globe.id(),
            args.rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            args.fallback_text_color,
        );
    });
    let dropdown = egui::ComboBox::from_id_salt("settings_language")
        .width(if compact { 66.0 } else { 104.0 })
        .height(280.0)
        .selected_text((icon, if compact { *code } else { *name }))
        .show_ui(ui, |ui| {
            ui.set_min_width(120.0);
            for (language, _, name) in LANGUAGES {
                if ui.selectable_label(current == language, name).clicked() && current != language {
                    actions.push(UiAction::SetUiLanguage(language));
                }
            }
        });
    dropdown
        .response
        .on_hover_text(translate(current, "App language"));
}
