//! Per-account write permissions for MCP sessions.

use super::mcp_cards::{integration_card, note, row_frame};
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets_controls::tactile_switch_tip;
use crate::desktop::UiAction;
use crate::runtime::bridge::AppStateResponse;
use eframe::egui::{self, Align, Layout, RichText};
use opendrive_core::Account;

pub(super) fn render_mcp_permissions(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    actions: &mut Vec<UiAction>,
) {
    let lang = language(ui.ctx());
    let t = |key| translate(lang, key);
    integration_card(ui, pal, t("MCP Account Access"), |ui| {
        note(ui, pal, t("MCP sessions start read-only. Allow writes for an account so a session started with --write can modify its Drive."));
        if state.accounts.is_empty() {
            note(ui, pal, t("Connect an account to configure MCP access."));
        }
        for account in &state.accounts {
            let granted = state.settings.mcp_write_accounts.contains(&account.id);
            ui.push_id(account.id, |ui| {
                permission_row(ui, pal, account, granted, actions)
            });
        }
    });
}

fn permission_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    account: &Account,
    granted: bool,
    actions: &mut Vec<UiAction>,
) {
    let lang = language(ui.ctx());
    let t = |key| translate(lang, key);
    let available = account.enabled && !account.read_only;
    let status = if !account.enabled {
        t("Account paused")
    } else if account.read_only {
        t("Read-only account")
    } else if granted {
        t("Writes allowed")
    } else {
        t("Read-only")
    };
    let tip = if granted {
        t("Revoke MCP write permission")
    } else if available {
        t("Allow explicit MCP write sessions")
    } else {
        t("Writes require an enabled, writable Drive account")
    };
    row_frame(pal).show(ui, |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(ui.available_width());
            ui.allocate_ui_with_layout(
                egui::vec2(76.0, 0.0),
                Layout::top_down(Align::Center),
                |ui| {
                    if tactile_switch_tip(
                        ui,
                        pal,
                        granted,
                        available || granted,
                        &format!("{}: {tip}", account.nickname),
                    ) {
                        actions.push(UiAction::SetMcpWrites {
                            account: account.id,
                            enabled: !granted,
                        });
                    }
                    ui.label(
                        RichText::new(t("Allow writes"))
                            .size(11.0)
                            .color(pal.text_muted),
                    );
                },
            );
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                for (line, size, color) in [
                    (&account.nickname, 13.5, pal.text_primary),
                    (&account.email, 12.0, pal.text_muted),
                ] {
                    ui.add(
                        egui::Label::new(RichText::new(line).size(size).color(color)).truncate(),
                    )
                    .on_hover_text(line);
                }
                ui.label(
                    RichText::new(status)
                        .size(12.0)
                        .color(if available && granted {
                            pal.ok_fg
                        } else {
                            pal.text_muted
                        }),
                );
            });
        });
    });
}

#[cfg(test)]
#[path = "mcp_permissions_tests.rs"]
mod tests;
