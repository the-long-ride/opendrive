//! Bento card layout and layered backgrounds.

use crate::design::formatters::StatusTone;
use crate::design::theme::ThemePalette;
use crate::design::widgets_badges::status_pill;
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Shape, Stroke, StrokeKind,
    Vec2,
};
use eframe::epaint::RectShape;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BentoLayerAccent {
    None,
    Pink,
    Cyan,
    Dual,
}

fn rt(text: &str, size: f32, col: Color32) -> RichText {
    RichText::new(text).size(size).color(col)
}

pub fn studio_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    title: &str,
    subtitle: Option<&str>,
    right_pill: Option<(&str, StatusTone)>,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let acc = BentoLayerAccent::None;
    bento_card(ui, pal, acc, title, subtitle, right_pill, add_body);
}

pub fn bento_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    accent: BentoLayerAccent,
    title: &str,
    subtitle: Option<&str>,
    right_pill: Option<(&str, StatusTone)>,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let header_right = |ui: &mut egui::Ui| {
        if let Some((pill_text, tone)) = right_pill {
            status_pill(ui, pal, pill_text, tone);
        }
    };
    bento_card_with_header(ui, pal, accent, title, subtitle, header_right, add_body);
}

pub fn bento_card_with_header(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    accent: BentoLayerAccent,
    title: &str,
    subtitle: Option<&str>,
    add_header_right: impl FnOnce(&mut egui::Ui),
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let card = prepare_bento_card(ui, pal, accent, title, subtitle, add_header_right, add_body);
    card.finish(ui, pal, 0.0);
}

pub(crate) struct PreparedBento {
    frame: egui::containers::frame::Prepared,
    accent: BentoLayerAccent,
    back_slot: ShapeIdx,
}

impl PreparedBento {
    pub(crate) fn content_height(&self) -> f32 {
        self.frame.content_ui.min_size().y
    }

    pub(crate) fn finish(mut self, ui: &mut egui::Ui, pal: &ThemePalette, min_height: f32) {
        let content = &mut self.frame.content_ui;
        content.expand_to_include_y(content.min_rect().top() + min_height);
        let pad = self.frame.frame.outer_margin.topf();
        let rounding = self.frame.frame.corner_radius;
        let rect = self.frame.end(ui).rect.shrink(pad);
        let layer = |offset, fill| {
            Shape::Rect(RectShape::new(
                rect.translate(Vec2::splat(offset)),
                rounding,
                fill,
                Stroke::NONE,
                StrokeKind::Inside,
            ))
        };
        let shapes = match self.accent {
            BentoLayerAccent::Pink => vec![layer(3.5, pal.pop_pink)],
            BentoLayerAccent::Cyan => vec![layer(3.5, pal.pop_cyan)],
            BentoLayerAccent::Dual => vec![layer(-2.5, pal.pop_pink), layer(2.5, pal.pop_cyan)],
            BentoLayerAccent::None => return,
        };
        ui.painter().set(self.back_slot, Shape::Vec(shapes));
    }
}

pub(crate) fn prepare_bento_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    accent: BentoLayerAccent,
    title: &str,
    subtitle: Option<&str>,
    add_header_right: impl FnOnce(&mut egui::Ui),
    add_body: impl FnOnce(&mut egui::Ui),
) -> PreparedBento {
    let pad = i8::from(accent != BentoLayerAccent::None) * 4;
    let back_slot = ui.painter().add(Shape::Noop);
    let mut frame = Frame::new()
        .outer_margin(Margin::same(pad))
        .fill(pal.card_bg)
        .stroke(Stroke::new(1.5, pal.tactile_ink))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .begin(ui);
    let content = &mut frame.content_ui;
    content.set_min_width(content.available_width());
    content.horizontal(|ui| {
        ui.label(rt(title, 18.0, pal.text_primary).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), add_header_right);
    });
    if let Some(sub) = subtitle {
        content.add_space(3.0);
        content.label(rt(sub, 12.5, pal.text_muted));
    }
    content.add_space(10.0);
    add_body(content);
    PreparedBento {
        frame,
        accent,
        back_slot,
    }
}
