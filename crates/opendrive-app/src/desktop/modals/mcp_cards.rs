//! Shared card styling for MCP settings.

use crate::design::theme::ThemePalette;
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};

pub(super) fn integration_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let accent = pal.accent_blue;
    Frame::new()
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.5, pal.card_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(title)
                    .size(15.0)
                    .strong()
                    .color(pal.text_primary),
            )
            .icon(move |ui, openness, response| {
                paint_disclosure_chevron(ui.painter(), response.rect, openness, accent);
            })
            .show_unindented(ui, |ui| {
                ui.add_space(5.0);
                body(ui);
            });
        });
}

fn paint_disclosure_chevron(
    painter: &egui::Painter,
    rect: egui::Rect,
    openness: f32,
    accent: Color32,
) {
    let scale = rect.size().min_elem() / 20.0;
    let rotation = egui::emath::Rot2::from_angle(openness * std::f32::consts::FRAC_PI_2);
    let points = [(-2.5, -5.5), (3.0, 0.0), (-2.5, 5.5)]
        .map(|(x, y)| rect.center() + rotation * (egui::vec2(x, y) * scale));
    let stroke = Stroke::new(2.0, accent);
    painter.line_segment([points[0], points[1]], stroke);
    painter.line_segment([points[1], points[2]], stroke);
    for point in points {
        painter.circle_filled(point, stroke.width / 2.0, accent);
    }
}

pub(super) fn row_frame(pal: &ThemePalette) -> Frame {
    Frame::new()
        .fill(pal.card_bg)
        .stroke(Stroke::new(1.0, pal.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(9, 6))
}

pub(super) fn note(ui: &mut egui::Ui, pal: &ThemePalette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(pal.text_muted)).wrap());
}

#[cfg(test)]
pub(super) fn label_position(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(text) if text.galley.text() == label => {
            Some(text.galley.rect.translate(text.pos.to_vec2()).center())
        }
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| label_position(shape, label)),
        _ => None,
    }
}
