//! Image-2 inspired Bento Grid hero row and studio dot backdrop painter.

#[path = "bento_status.rs"]
mod status;

use crate::design::formatters::{
    format_bytes, format_platform_label, summarize_sync_health, summarize_total_storage, StatusTone,
};
use crate::design::i18n::{language, translate};
use crate::design::theme::{tone_badge_style, ThemePalette};
use crate::design::widgets::{
    icon_status_pill, pill_button, quota_progress_bar, status_pill, BentoLayerAccent,
    ButtonVariant, IconKind,
};
use crate::design::widgets_bento::{prepare_bento_card, PreparedBento};
use crate::desktop::UiAction;
use crate::runtime::bridge::AppStateResponse;
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Stroke};
use opendrive_core::DocsMode;
use opendrive_drive::TransferRates;
use std::time::Duration;

pub fn paint_bento_dots(painter: &egui::Painter, rect: Rect, pal: &ThemePalette) {
    let step = 24.0;
    let mut y = rect.top() + 12.0;
    while y < rect.bottom() {
        let mut x = rect.left() + 12.0;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.5, pal.backdrop_dot);
            x += step;
        }
        y += step;
    }
}

fn pulse_tile(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    label: &str,
    value: String,
    value_color: Color32,
) {
    Frame::new()
        .fill(pal.card_alt)
        .stroke(Stroke::new(1.5, pal.tactile_ink))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(label).size(11.5).color(pal.text_muted));
            ui.add_space(3.0);
            ui.label(
                RichText::new(value)
                    .size(19.0)
                    .monospace()
                    .strong()
                    .color(value_color),
            );
        });
}

fn render_storage_tile(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    actions: &mut Vec<UiAction>,
) -> PreparedBento {
    let locale = language(ui.ctx());
    let t = |key| translate(locale, key);
    let total = summarize_total_storage(&state.accounts);
    let drive_chip = if state.settings.virtual_drive_enabled
        && opendrive_platform::is_virtual_drive_supported()
    {
        "This PC Active".to_string()
    } else {
        format_platform_label(&state.platform).to_string()
    };
    let detail = if locale == opendrive_core::UiLanguage::English {
        total.detail_text
    } else if total.account_count == 0 {
        t("No accounts connected").to_owned()
    } else if total.has_exact_total {
        format!("{}: {}", t("Storage used"), total.badge_text)
    } else {
        format!("{}: {}", t("Storage used"), format_bytes(total.used))
    };
    prepare_bento_card(
        ui,
        pal,
        BentoLayerAccent::Dual,
        t("Storage & Workspace"),
        Some(&state.mount_root),
        |ui| {
            status_pill(ui, pal, &drive_chip, StatusTone::Connected);
        },
        |ui| {
            ui.label(
                RichText::new(detail)
                    .size(14.0)
                    .strong()
                    .color(pal.text_primary),
            );
            if total.has_exact_total {
                ui.add_space(6.0);
                quota_progress_bar(
                    ui,
                    pal,
                    total.ratio,
                    crate::design::widgets::usage_bar_color(pal, total.ratio),
                );
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if pill_button(
                    ui,
                    pal,
                    Some(IconKind::Folder),
                    t("Open Folder"),
                    ButtonVariant::TactilePill,
                    true,
                    true,
                ) {
                    actions.push(UiAction::OpenMountRoot);
                }
                if pill_button(
                    ui,
                    pal,
                    Some(IconKind::Settings),
                    t("Open Settings"),
                    ButtonVariant::Default,
                    true,
                    true,
                ) {
                    actions.push(UiAction::ToggleSettings(Some(true)));
                }
                if pill_button(
                    ui,
                    pal,
                    Some(IconKind::Explore),
                    t("Explore"),
                    ButtonVariant::Primary,
                    true,
                    true,
                ) {
                    actions.push(UiAction::OpenExplorer(String::new()));
                }
            });
            status::render_workspace_status(ui, pal, &state.settings);
        },
    )
}

fn render_pulse_tile(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    rates: TransferRates,
) -> PreparedBento {
    let locale = language(ui.ctx());
    let t = |key| translate(locale, key);
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    let stats = &state.stats;
    let summary = summarize_sync_health(&state.accounts);
    let idle_badge = idle_sync_badge(summary.tone, rates, stats.queue_depth);
    let docs_lbl = match state.settings.docs_mode {
        DocsMode::Link => "Links (.gdoc)",
        DocsMode::ExportOffice => "Office Export",
    };
    let cache_lbl = format!(
        "{}: {} / {}",
        t("Cache"),
        format_bytes(stats.cache_bytes),
        format_bytes(state.settings.cache_max_size),
    );
    prepare_bento_card(
        ui,
        pal,
        BentoLayerAccent::Cyan,
        t("Sync Pulse"),
        Some(&cache_lbl),
        |ui| {
            status_pill(ui, pal, docs_lbl, StatusTone::Standby);
            ui.add_space(4.0);
            if let Some((icon, tooltip)) = idle_badge {
                icon_status_pill(ui, pal, icon, tooltip, tone_badge_style(pal, summary.tone));
            } else {
                status_pill(ui, pal, summary.label, summary.tone);
            }
        },
        |ui| {
            ui.columns(2, |cols| {
                pulse_tile(
                    &mut cols[0],
                    pal,
                    t("Download"),
                    format!("{}/s", format_bytes(rates.download_bytes_per_sec)),
                    pal.text_primary,
                );
                pulse_tile(
                    &mut cols[1],
                    pal,
                    t("Upload"),
                    format!("{}/s", format_bytes(rates.upload_bytes_per_sec)),
                    pal.text_primary,
                );
            });
            ui.add_space(6.0);
            ui.columns(3, |cols| {
                pulse_tile(
                    &mut cols[0],
                    pal,
                    t("Transfers"),
                    stats.transfers.to_string(),
                    pal.text_primary,
                );
                pulse_tile(
                    &mut cols[1],
                    pal,
                    t("Queue"),
                    stats.queue_depth.to_string(),
                    pal.text_primary,
                );
                let err_fg = if stats.errors > 0 {
                    pal.accent_coral
                } else {
                    pal.text_primary
                };
                pulse_tile(
                    &mut cols[2],
                    pal,
                    t("Errors"),
                    stats.errors.to_string(),
                    err_fg,
                );
            });
        },
    )
}

fn idle_sync_badge(
    tone: StatusTone,
    rates: TransferRates,
    queued: usize,
) -> Option<(IconKind, &'static str)> {
    match (tone, rates == TransferRates::default(), queued) {
        (StatusTone::Connected, true, 0) => Some((
            IconKind::Check,
            "Sync Ready — No active Google Drive transfers",
        )),
        (StatusTone::Connected, true, _) => Some((
            IconKind::CloudUpload,
            "Sync Queued — Files are waiting to sync",
        )),
        _ => None,
    }
}

#[cfg(test)]
#[path = "bento_tests.rs"]
mod tests;

pub fn render_bento_overview(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    rates: TransferRates,
    actions: &mut Vec<UiAction>,
) {
    let wide = ui.available_width() >= 700.0;
    if wide {
        ui.columns(2, |cols| {
            let storage = render_storage_tile(&mut cols[0], pal, state, actions);
            let pulse = render_pulse_tile(&mut cols[1], pal, state, rates);
            let height = storage.content_height().max(pulse.content_height());
            storage.finish(&mut cols[0], pal, height);
            pulse.finish(&mut cols[1], pal, height);
        });
    } else {
        render_storage_tile(ui, pal, state, actions).finish(ui, pal, 0.0);
        ui.add_space(12.0);
        render_pulse_tile(ui, pal, state, rates).finish(ui, pal, 0.0);
    }
}
