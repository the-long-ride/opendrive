//! MCP and skill registration in OpenDrive Settings.

use super::mcp_cards::{integration_card, note, row_frame};
use crate::design::agent_icons::agent_icon;
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    menu_pill_button, pill_button, pill_button_width, ButtonVariant, IconKind,
};
use crate::desktop::agent_jobs::{integrations_id, scan_agents, AgentRows};
use crate::desktop::UiAction;
use crate::runtime::agents::{Agent, AgentStatus, Change};
use crate::runtime::bridge::AppStateResponse;
use eframe::egui::{self, Align, Id, Layout, RichText};
use uuid::Uuid;

pub(super) fn render_agents(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    actions: &mut Vec<UiAction>,
) {
    let lang = language(ui.ctx());
    let t = |key| translate(lang, key);
    integration_card(ui, pal, t("AI Agent Setup"), |ui| {
        let id = integrations_id();
        let account = account_picker(ui, pal, state, id.with("account"));
        note(ui, pal, t("MCP installs read-only. Restart your agent after changing setup, and close OpenDrive before starting standalone MCP."));
        ui.add_space(3.0);

        let (updating, rows) = ui.ctx().data(|data| {
            (
                data.get_temp::<bool>(id.with("updating")).unwrap_or(false),
                data.get_temp::<AgentRows>(id),
            )
        });
        if updating {
            note(ui, pal, t("Updating agent setup…"));
            return;
        }
        let Some(rows) = rows else {
            scan_agents(ui.ctx());
            note(ui, pal, t("Checking installed agents…"));
            return;
        };
        for (agent, status) in rows {
            ui.push_id(agent.id, |ui| {
                agent_row(ui, pal, agent, status, account, actions)
            });
        }
        if pill_button(
            ui,
            pal,
            Some(IconKind::Refresh),
            t("Refresh agents"),
            ButtonVariant::Default,
            true,
            true,
        ) {
            ui.ctx().data_mut(|data| data.remove::<AgentRows>(id));
            ui.ctx().request_repaint();
        }
    });
}

fn agent_title(ui: &mut egui::Ui, pal: &ThemePalette, agent: Agent) {
    ui.horizontal(|ui| {
        if let Some(icon) = agent_icon(ui.ctx(), agent.id) {
            ui.add(egui::Image::new((icon.id(), egui::Vec2::splat(16.0))).tint(pal.text_primary));
        }
        ui.label(
            RichText::new(agent.name)
                .size(13.5)
                .strong()
                .color(pal.text_primary),
        );
    });
}

fn agent_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    agent: Agent,
    status: Result<AgentStatus, String>,
    account: Option<Uuid>,
    actions: &mut Vec<UiAction>,
) {
    let lang = language(ui.ctx());
    let t = |key| translate(lang, key);
    row_frame(pal).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let status = match status {
            Ok(status) => status,
            Err(error) => {
                agent_title(ui, pal, agent);
                ui.add(
                    egui::Label::new(RichText::new(error).size(12.5).color(pal.accent_coral))
                        .wrap(),
                );
                return;
            }
        };
        let mcp_width = pill_button_width(
            ui,
            pal,
            Some(IconKind::Close),
            t("Uninstall MCP"),
            true,
            false,
        );
        let skill_width = pill_button_width(
            ui,
            pal,
            Some(IconKind::Close),
            t("Uninstall Skill"),
            true,
            false,
        );
        let actions_width = mcp_width + skill_width + ui.spacing().item_spacing.x;
        let layout = if ui.available_width() >= actions_width + 155.0 {
            Layout::left_to_right(Align::Center)
        } else {
            Layout::top_down(Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                agent_title(ui, pal, agent);
                let (label, color) = if status.detected {
                    (t("Detected"), pal.ok_fg)
                } else {
                    (t("Not detected"), pal.text_muted)
                };
                ui.add(egui::Label::new(RichText::new(label).size(12.5).color(color)).wrap());
            });
            if ui.layout().is_horizontal() {
                ui.add_space(
                    (ui.available_width() - actions_width - ui.spacing().item_spacing.x).max(0.0),
                );
            }
            ui.horizontal_wrapped(|ui| {
                let (label, icon, change, variant) = if status.mcp == Ok(true) {
                    (
                        t("Uninstall MCP"),
                        IconKind::Close,
                        Some(Change::UninstallMcp),
                        ButtonVariant::Default,
                    )
                } else {
                    (
                        t("Install MCP"),
                        IconKind::Terminal,
                        account.map(Change::InstallMcp),
                        ButtonVariant::Primary,
                    )
                };
                if agent.supports_mcp()
                    && menu_pill_button(
                        ui,
                        pal,
                        Some(icon),
                        label,
                        variant,
                        mcp_width,
                        change.is_some() && status.mcp.is_ok(),
                    )
                {
                    actions.extend(change.map(|change| UiAction::ManageAgent(agent, change)));
                }
                let (label, icon, change) = if status.skill == Ok(true) {
                    (
                        t("Uninstall Skill"),
                        IconKind::Close,
                        Change::UninstallSkill,
                    )
                } else {
                    (t("Install Skill"), IconKind::HelpBook, Change::InstallSkill)
                };
                if menu_pill_button(
                    ui,
                    pal,
                    Some(icon),
                    label,
                    ButtonVariant::Default,
                    skill_width,
                    status.skill.is_ok(),
                ) {
                    actions.push(UiAction::ManageAgent(agent, change));
                }
            });
        });
        for (label, status) in [("MCP", status.mcp), ("Skill", status.skill)] {
            if let Err(error) = status {
                note(ui, pal, &format!("{label}: {error}"));
            }
        }
    });
}

fn account_picker(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    state: &AppStateResponse,
    id: Id,
) -> Option<Uuid> {
    let lang = language(ui.ctx());
    let t = |key| translate(lang, key);
    let choices = || state.accounts.iter().filter(|account| account.enabled);
    if choices().next().is_none() {
        ui.ctx().data_mut(|data| data.remove::<Uuid>(id));
        note(
            ui,
            pal,
            t("Connect or enable a Drive account to install MCP."),
        );
        return None;
    }
    let saved = ui.ctx().data(|data| data.get_temp::<Uuid>(id));
    let account = saved.and_then(|id| choices().find(|account| account.id == id));
    let mut selected = account.map(|account| account.id);
    ui.label(
        RichText::new(t("Drive account"))
            .size(13.5)
            .strong()
            .color(pal.text_primary),
    );
    let picker = egui::ComboBox::from_id_salt(id)
        .width(ui.available_width().min(320.0))
        .truncate()
        .selected_text(
            account
                .map(|account| account.nickname.as_str())
                .unwrap_or(t("Select Drive account")),
        )
        .show_ui(ui, |ui| {
            for account in choices() {
                ui.selectable_value(
                    &mut selected,
                    Some(account.id),
                    format!("{}\n{}", account.nickname, account.email),
                );
            }
        });
    if let Some(account) = account {
        picker.response.on_hover_text(&account.email);
    }
    ui.ctx().data_mut(|data| {
        if let Some(selected) = selected {
            data.insert_temp(id, selected);
        } else {
            data.remove::<Uuid>(id);
        }
    });
    if selected.is_none() {
        note(
            ui,
            pal,
            t("Choose an enabled Drive account to install MCP."),
        );
    }
    selected
}

#[cfg(test)]
#[path = "agent_setup_tests.rs"]
mod tests;
