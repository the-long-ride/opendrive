//! Read-only Dashboard indicators for enabled settings and installed MCP registrations.

use crate::design::agent_icons::agent_icon;
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::tooltip::show_smart_tooltip;
use crate::design::widgets::{paint_icon, IconKind};
use crate::desktop::agent_jobs::{integrations_id, scan_agents, AgentRows};
use crate::runtime::agents::Agent;
use eframe::egui::{self, Pos2, Sense, Vec2};
use opendrive_core::{DocsMode, Settings};

const BADGE: f32 = 22.0;
const GAP: f32 = 4.0;

fn width(count: usize) -> f32 {
    (BADGE + GAP) * count as f32 - if count > 0 { GAP } else { 0.0 }
}

fn enabled_switches(settings: &Settings) -> impl Iterator<Item = (IconKind, &'static str)> {
    [
        (settings.autostart, IconKind::Play, "Autostart on Login"),
        (
            settings.virtual_drive_enabled && opendrive_platform::is_virtual_drive_supported(),
            IconKind::Monitor,
            "Show OpenDrive in This PC",
        ),
        (
            settings.docs_mode == DocsMode::ExportOffice,
            IconKind::DocSheet,
            "Export Google Docs as Office Files",
        ),
        (
            settings.explorer_folder_cache,
            IconKind::FolderIndexed,
            "Cache Explorer Folder Paths",
        ),
        (
            settings.check_updates,
            IconKind::Refresh,
            "Check for GitHub Releases",
        ),
        (
            settings.explorer_details_panel,
            IconKind::List,
            "Show Explorer Details Panel",
        ),
    ]
    .into_iter()
    .filter_map(|(on, icon, label)| on.then_some((icon, label)))
}

fn installed_agents(rows: &AgentRows) -> impl Iterator<Item = Agent> + '_ {
    rows.iter().filter_map(|(agent, result)| {
        result
            .as_ref()
            .is_ok_and(|status| status.mcp == Ok(true))
            .then_some(*agent)
    })
}

pub(super) fn render_workspace_status(ui: &mut egui::Ui, pal: &ThemePalette, settings: &Settings) {
    let rows = ui
        .ctx()
        .data(|d| d.get_temp::<AgentRows>(integrations_id()));
    if rows.is_none() {
        scan_agents(ui.ctx());
    }
    let agents = rows
        .as_ref()
        .map_or_else(Vec::new, |rows| installed_agents(rows).collect());
    let switches: Vec<_> = enabled_switches(settings).collect();
    if switches.is_empty() && agents.is_empty() {
        return;
    }

    let locale = language(ui.ctx());
    let t = |key| translate(locale, key);
    let draw_switches = |ui: &mut egui::Ui| {
        for &(icon, label) in &switches {
            let tip = format!("{}: {}", t(label), t("Enabled"));
            let rect = status_badge(ui, pal, &tip);
            paint_icon(ui.painter(), rect, icon, pal.pop_pink);
        }
    };
    let draw_agents = |ui: &mut egui::Ui| {
        for agent in &agents {
            let tip = format!("{}: {}", agent.name, t("MCP installed"));
            let rect = status_badge(ui, pal, &tip);
            if let Some(icon) = agent_icon(ui.ctx(), agent.id) {
                ui.painter().image(
                    icon.id(),
                    rect,
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    pal.pop_pink,
                );
            } else {
                paint_icon(ui.painter(), rect, IconKind::Terminal, pal.pop_pink);
            }
        }
    };

    ui.add_space(8.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let available = ui.available_width();
        let agents_width = width(agents.len());
        if width(switches.len()) + agents_width <= available {
            ui.horizontal(|ui| {
                draw_switches(ui);
                if !agents.is_empty() {
                    ui.add_space((ui.available_width() - agents_width).max(0.0));
                    draw_agents(ui);
                }
            });
        } else {
            if !switches.is_empty() {
                ui.horizontal_wrapped(draw_switches);
            }
            if !agents.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if agents_width < available {
                        ui.add_space(available - agents_width);
                    }
                    draw_agents(ui);
                });
            }
        }
    });
}

fn status_badge(ui: &mut egui::Ui, pal: &ThemePalette, tip: &str) -> egui::Rect {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(BADGE), Sense::focusable_noninteractive());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tip));
    ui.painter().rect_filled(rect, 5.0, pal.pop_pink_tint);
    if response.hovered() || response.has_focus() {
        show_smart_tooltip(ui.ctx(), pal, rect, tip);
    }
    rect.shrink(4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::theme::{palette, ThemeMode};
    use crate::runtime::agents::{AgentStatus, AGENTS};
    use eframe::egui::{Event, RawInput, Rect, Shape};

    #[test]
    fn dashboard_status_filters_and_aligns_badges_and_shows_agent_tooltip() {
        let ctx = egui::Context::default();
        let pal = palette(ThemeMode::ColorPop);
        let settings = Settings {
            autostart: true,
            virtual_drive_enabled: false,
            docs_mode: DocsMode::Link,
            explorer_folder_cache: false,
            check_updates: false,
            explorer_details_panel: false,
            ..Settings::default()
        };
        let rows = AGENTS
            .iter()
            .take(3)
            .enumerate()
            .map(|(index, &agent)| {
                let mcp = match index {
                    0 => Ok(true),
                    1 => Ok(false),
                    _ => Err("fixture error".into()),
                };
                (
                    agent,
                    Ok(AgentStatus {
                        detected: true,
                        mcp,
                        skill: Ok(true),
                    }),
                )
            })
            .collect::<AgentRows>();
        let agent_name = rows[0].0.name;
        ctx.data_mut(|data| data.insert_temp(integrations_id(), rows));
        let render = |width, events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 240.0))),
                    events,
                    ..Default::default()
                },
                |ui| render_workspace_status(ui, &pal, &settings),
            );
            frame.textures_delta.clear();
            frame.shapes
        };

        let frame = render(400.0, Vec::new());
        let [switch, agent]: [Rect; 2] = frame
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(shape) if shape.fill == pal.pop_pink_tint => Some(shape.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(switch.top(), agent.top());
        assert!(switch.left() < 25.0 && agent.right() > 375.0);

        let expected = format!("{agent_name}: MCP installed");
        let events = vec![Event::PointerMoved(agent.center())];
        let _ = render(400.0, events.clone());
        let frame = render(400.0, events);
        assert!(frame
            .iter()
            .any(|shape| matches!(&shape.shape, Shape::Text(text)
            if text.galley.text() == expected)));

        let narrow = render(42.0, Vec::new());
        let badges: Vec<_> = narrow
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(shape) if shape.fill == pal.pop_pink_tint => Some(shape.rect),
                _ => None,
            })
            .collect();
        assert_eq!(badges.len(), 2);
        assert!(badges[0].bottom() < badges[1].top());
        assert!(badges[1].right() <= 42.0);

        ctx.data_mut(|data| data.insert_temp(integrations_id(), AgentRows::new()));
        let disabled = Settings {
            autostart: false,
            ..settings
        };
        let output = ctx.run_ui(RawInput::default(), |ui| {
            render_workspace_status(ui, &pal, &disabled);
        });
        assert!(!output.shapes.iter().any(|shape| {
            matches!(&shape.shape, Shape::Rect(shape) if shape.fill == pal.pop_pink_tint)
        }));
    }
}
