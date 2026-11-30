//! Vector flow diagrams for the Google Cloud Console setup guide modal.

use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

struct FlowNode {
    step: &'static str,
    title: &'static str,
    detail: &'static str,
}

const OAUTH_FLOW: &[FlowNode] = &[
    FlowNode {
        step: "1",
        title: "GCP Project",
        detail: "Enable Drive API",
    },
    FlowNode {
        step: "2",
        title: "Auth Screen",
        detail: "Personal / External",
    },
    FlowNode {
        step: "3",
        title: "Desktop Client",
        detail: "Copy ID & Secret",
    },
    FlowNode {
        step: "4",
        title: "Browser PKCE",
        detail: "Sign in -> Sync",
    },
];

const SA_FLOW: &[FlowNode] = &[
    FlowNode {
        step: "1",
        title: "Drive API",
        detail: "Enable in project",
    },
    FlowNode {
        step: "2",
        title: "Service Acct",
        detail: "Create JSON key",
    },
    FlowNode {
        step: "3",
        title: "Drive Access",
        detail: "Add client_email",
    },
    FlowNode {
        step: "4",
        title: "Drop JSON",
        detail: "Zero browser login",
    },
];

fn paint_flow_diagram(ui: &mut egui::Ui, pal: &ThemePalette, nodes: &[FlowNode], accent: Color32) {
    let w = ui.available_width().max(1.0);
    let horizontal = w >= 480.0;
    let p = ui.painter().clone();
    let count = nodes.len() as f32;
    let gap = 14.0;
    let card_w = if horizontal {
        (w - gap * (count - 1.0)) / count
    } else {
        w
    };
    let locale = language(ui.ctx());
    let text: Vec<_> = nodes
        .iter()
        .map(|node| {
            (
                p.layout(
                    translate(locale, node.title).to_owned(),
                    FontId::proportional(11.5),
                    pal.text_primary,
                    (card_w - 34.0).max(1.0),
                ),
                p.layout(
                    translate(locale, node.detail).to_owned(),
                    FontId::proportional(10.5),
                    pal.text_muted,
                    (card_w - 18.0).max(1.0),
                ),
            )
        })
        .collect();
    let title_h = text
        .iter()
        .map(|(title, _)| title.size().y)
        .fold(20.0_f32, f32::max);
    let detail_h = text
        .iter()
        .map(|(_, detail)| detail.size().y)
        .fold(0.0_f32, f32::max);
    let card_h = (title_h + detail_h + 29.0).max(62.0);
    let h = if horizontal {
        card_h
    } else {
        count * card_h + (count - 1.0) * gap
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h + 3.0), Sense::hover());

    for (idx, (node, (title, detail))) in nodes.iter().zip(text).enumerate() {
        let step_offset = if horizontal {
            Vec2::new(card_w + gap, 0.0)
        } else {
            Vec2::new(0.0, card_h + gap)
        };
        let card = Rect::from_min_size(
            rect.min + step_offset * idx as f32,
            Vec2::new(card_w, card_h),
        );
        let rad = CornerRadius::same(8);
        p.rect_filled(card.translate(Vec2::splat(2.0)), rad, pal.tactile_ink);
        p.rect(
            card,
            rad,
            pal.card_bg,
            Stroke::new(1.5, accent),
            StrokeKind::Inside,
        );
        let badge_c = Pos2::new(card.left() + 14.0, card.top() + 17.0);
        p.circle_filled(badge_c, 8.5, accent);
        p.text(
            badge_c,
            Align2::CENTER_CENTER,
            node.step,
            FontId::proportional(10.5),
            Color32::WHITE,
        );
        p.galley(card.min + Vec2::new(27.0, 9.0), title, pal.text_primary);
        p.galley(
            card.min + Vec2::new(9.0, title_h + 19.0),
            detail,
            pal.text_muted,
        );
        if idx + 1 < nodes.len() {
            let (edge, direction, side) = if horizontal {
                (card.right_center(), Vec2::X, Vec2::Y)
            } else {
                (card.center_bottom(), Vec2::Y, Vec2::X)
            };
            let stroke = Stroke::new(1.8, accent);
            let tip = edge + direction * (gap - 2.0);
            let neck = tip - direction * 4.0;
            p.line_segment([edge + direction * 2.0, tip], stroke);
            p.line_segment([neck - side * 3.5, tip], stroke);
            p.line_segment([neck + side * 3.5, tip], stroke);
        }
    }
}

pub fn render_oauth_flow_diagram(ui: &mut egui::Ui, pal: &ThemePalette) {
    paint_flow_diagram(ui, pal, OAUTH_FLOW, pal.accent_blue);
}

pub fn render_service_account_flow_diagram(ui: &mut egui::Ui, pal: &ThemePalette) {
    paint_flow_diagram(ui, pal, SA_FLOW, pal.pop_pink);
}
