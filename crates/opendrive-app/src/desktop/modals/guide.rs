//! Step-by-step collapsible Google Cloud Console setup guide modal with visual flow diagrams.

use super::guide_content::{
    GuideBullet, StepItem, OAUTH_STEPS, SERVICE_ACCOUNT_STEPS, TROUBLESHOOTING_TIPS,
};
use super::guide_visuals::{render_oauth_flow_diagram, render_service_account_flow_diagram};
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    bento_card, paint_icon, pill_button, BentoLayerAccent, ButtonVariant, IconKind,
};
use crate::desktop::UiAction;
use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Vec2,
};
use opendrive_core::UiLanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideUiState {
    pub option_a_open: bool,
    pub option_b_open: bool,
    pub tips_open: bool,
}

impl Default for GuideUiState {
    fn default() -> Self {
        Self {
            option_a_open: true,
            option_b_open: false,
            tips_open: false,
        }
    }
}

fn build_rich_line(
    pal: &ThemePalette,
    locale: UiLanguage,
    (template, labels): GuideBullet,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = TextFormat {
        font_id: FontId::proportional(12.0),
        color: pal.text_muted,
        ..Default::default()
    };
    let hi = TextFormat {
        font_id: FontId::monospace(11.5),
        color: pal.text_primary,
        background: pal.accent_blue_tint,
        ..Default::default()
    };
    job.append("   • ", 0.0, normal.clone());
    for segment in translate(locale, template).split_inclusive('}') {
        let highlight = segment
            .strip_suffix('}')
            .and_then(|text| text.rsplit_once('{'))
            .and_then(|(before, index)| Some((before, *labels.get(index.parse::<usize>().ok()?)?)));
        if let Some((before, label)) = highlight {
            let label = match label {
                "Sign in with Google"
                | "Copy Link"
                | "Service Account JSON (No Login)"
                | "Connect Service Account" => translate(locale, label),
                _ => label,
            };
            job.append(before, 0.0, normal.clone());
            job.append(label, 0.0, hi.clone());
        } else {
            job.append(segment, 0.0, normal.clone());
        }
    }
    job
}

fn render_collapsible_guide_section(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    (id_salt, title, badge): (&str, &str, &str),
    expanded: &mut bool,
    steps: &[StepItem],
    render_diagram: Option<fn(&mut egui::Ui, &ThemePalette)>,
) {
    let locale = language(ui.ctx());
    Frame::new()
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.5, pal.card_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let hdr = ui.horizontal_wrapped(|ui| {
                let (chev_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                let icon = if *expanded {
                    IconKind::ChevronDown
                } else {
                    IconKind::ChevronRight
                };
                paint_icon(ui.painter(), chev_r, icon, pal.accent_blue);
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(pal.text_primary),
                );
                if !badge.is_empty() {
                    ui.label(
                        RichText::new(format!("· {badge}"))
                            .size(12.0)
                            .color(pal.accent_blue),
                    );
                }
            });
            let click_resp = ui
                .interact(
                    hdr.response.rect,
                    Id::unique(("guide_sec", id_salt)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if click_resp.clicked() {
                *expanded = !*expanded;
            }
            if !*expanded {
                return;
            }
            ui.add_space(8.0);
            if let Some(diagram) = render_diagram {
                diagram(ui, pal);
                ui.add_space(10.0);
            }
            for (idx, (heading, bullets)) in steps.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}.", idx + 1))
                            .size(12.5)
                            .strong()
                            .color(pal.accent_blue),
                    );
                    ui.label(
                        RichText::new(translate(locale, heading))
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                });
                for &bullet in *bullets {
                    ui.add(egui::Label::new(build_rich_line(pal, locale, bullet)).wrap());
                }
                ui.add_space(6.0);
            }
        });
}

pub fn render_cloud_guide_modal(
    ctx: &egui::Context,
    pal: &ThemePalette,
    top_bar_bottom: f32,
    guide_state: &mut GuideUiState,
    actions: &mut Vec<UiAction>,
) {
    let t = |key| translate(language(ctx), key);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        actions.push(UiAction::ToggleGuide(Some(false)));
        return;
    }
    let screen = ctx.content_rect();
    let top_y = top_bar_bottom.clamp(screen.min.y, screen.max.y);
    let overlay = Rect::from_min_max(Pos2::new(screen.min.x, top_y), screen.max);
    egui::Area::new(Id::unique("cloud_guide_backdrop"))
        .fixed_pos(overlay.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(overlay.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(145));
            if resp.clicked() {
                actions.push(UiAction::ToggleGuide(Some(false)));
            }
        });

    let modal_w = (overlay.width() - 64.0).clamp(320.0, 680.0);
    let center_offset_y = (top_y - screen.min.y) * 0.5;
    let max_body_h = (overlay.height() - 64.0 - 156.0).clamp(120.0, 480.0);
    egui::Area::new(Id::unique("cloud_guide_card"))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, center_offset_y))
        .default_size(Vec2::new(modal_w, max_body_h + 156.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_max_width(modal_w);
            ui.set_min_width(modal_w);
            bento_card(
                ui,
                pal,
                BentoLayerAccent::Dual,
                t("Google Cloud Console Setup Guide"),
                Some(t("Click any section to expand or collapse. Highlighted badges mark Google Cloud Console UI labels.")),
                None,
                |ui| {
                    ScrollArea::vertical()
                        .max_height(max_body_h)
                        .min_scrolled_height(max_body_h.min(360.0))
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            render_collapsible_guide_section(
                                ui,
                                pal,
                                (
                                    "opt_a",
                                    t("Option A — Browser Sign-In (OAuth 2.0 Desktop App)"),
                                    t("Recommended for personal & Google Workspace Drive"),
                                ),
                                &mut guide_state.option_a_open,
                                OAUTH_STEPS,
                                Some(render_oauth_flow_diagram),
                            );
                            ui.add_space(10.0);
                            render_collapsible_guide_section(
                                ui,
                                pal,
                                (
                                    "opt_b",
                                    t("Option B — Service Account JSON (No-Login Mode)"),
                                    t("Shared Drives & headless automation"),
                                ),
                                &mut guide_state.option_b_open,
                                SERVICE_ACCOUNT_STEPS,
                                Some(render_service_account_flow_diagram),
                            );
                            ui.add_space(10.0);
                            render_collapsible_guide_section(
                                ui,
                                pal,
                                ("tips", t("Quick Troubleshooting"), ""),
                                &mut guide_state.tips_open,
                                TROUBLESHOOTING_TIPS,
                                None,
                            );
                        });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if pill_button(ui, pal, Some(IconKind::External), t("Open Google Cloud Console"), ButtonVariant::Primary, true, true) {
                            actions.push(UiAction::OpenCloudConsole);
                        }
                        if pill_button(ui, pal, Some(IconKind::Copy), t("Copy Console Link"), ButtonVariant::Default, true, true) {
                            actions.push(UiAction::CopyCloudConsoleLink);
                        }
                        if pill_button(ui, pal, Some(IconKind::Close), t("Close"), ButtonVariant::Default, true, true) {
                            actions.push(UiAction::ToggleGuide(Some(false)));
                        }
                    });
                },
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::theme::{palette, ThemeMode};
    #[test]
    fn localized_guide_keeps_program_literals_and_uses_local_app_labels() {
        use UiLanguage::{Chinese, Japanese, Korean, Russian, Spanish, Vietnamese};
        let pal = palette(ThemeMode::DarkStudio);
        for locale in [Vietnamese, Spanish, Chinese, Japanese, Korean, Russian] {
            for (heading, bullets) in [OAUTH_STEPS, SERVICE_ACCOUNT_STEPS, TROUBLESHOOTING_TIPS]
                .into_iter()
                .flatten()
            {
                if *heading != "redirect_uri_mismatch" {
                    assert_ne!(translate(locale, heading), *heading);
                }
                for &(template, labels) in *bullets {
                    assert_ne!(translate(locale, template), template);
                    let line = build_rich_line(&pal, locale, (template, labels));
                    assert!(!line.text.contains('{'), "{}", line.text);
                    let highlights: Vec<_> = line
                        .sections
                        .iter()
                        .filter(|part| part.format.background == pal.accent_blue_tint)
                        .map(|part| &line.text[part.byte_range.start.0..part.byte_range.end.0])
                        .collect();
                    assert_eq!(highlights.len(), labels.len());
                    for &label in labels {
                        assert!(
                            highlights.contains(&translate(locale, label))
                                || highlights.contains(&label)
                        );
                    }
                }
            }
        }
        let line = build_rich_line(&pal, Japanese, OAUTH_STEPS[5].1[1]);
        assert!(line
            .text
            .contains(translate(Japanese, "Sign in with Google")));
    }
}
