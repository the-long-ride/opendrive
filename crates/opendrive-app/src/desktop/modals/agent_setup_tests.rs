use super::*;
use crate::design::theme::{apply_studio_theme, palette, ThemeMode};
use crate::desktop::modals::mcp_cards::label_position;
use crate::runtime::agents::AGENTS;
use crate::runtime::bridge::Bridge;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use opendrive_core::Settings;

#[test]
fn settings_agent_controls_route_independent_install_and_remove_actions() {
    for (mode, width) in [(ThemeMode::DarkStudio, 700.0), (ThemeMode::ColorPop, 320.0)] {
        check_setup(mode, width);
    }
}

fn check_setup(mode: ThemeMode, width: f32) {
    let ctx = egui::Context::default();
    apply_studio_theme(&ctx, mode);
    let pal = palette(mode);
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    let (bridge, _) = Bridge::new(Settings::default());
    let state = bridge
        .add_account(
            "Work Drive".into(),
            "test@example.test".into(),
            "Drive".into(),
            false,
        )
        .unwrap();
    let account = state.accounts[0].id;
    let agent = AGENTS[0];
    let id = Id::unique("agent_integrations");
    let cache = |installed| {
        ctx.data_mut(|data| {
            let rows: AgentRows = vec![
                (
                    agent,
                    Ok(AgentStatus {
                        detected: installed,
                        mcp: Ok(installed),
                        skill: Ok(installed),
                    }),
                ),
                (AGENTS[1], Err("Unreadable settings".into())),
                (
                    AGENTS[2],
                    Ok(AgentStatus {
                        detected: true,
                        mcp: Err("Broken MCP config".into()),
                        skill: Ok(false),
                    }),
                ),
            ];
            data.insert_temp(id, rows);
        });
    };
    let frame = |events, actions: &mut Vec<UiAction>| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 650.0))),
                events,
                ..Default::default()
            },
            |ui| render_agents(ui, &pal, &state, actions),
        );
        output.textures_delta.clear();
        output.shapes
    };
    let click = |label| {
        let mut actions = Vec::new();
        frame(vec![], &mut actions);
        let shapes = frame(vec![], &mut actions);
        let pos = shapes
            .iter()
            .find_map(|shape| label_position(&shape.shape, label))
            .unwrap_or_else(|| panic!("missing {label}"));
        for pressed in [true, false] {
            frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                &mut actions,
            );
        }
        actions
    };

    cache(false);
    assert!(click("AI Agent Setup").is_empty());
    assert!(frame(vec![], &mut Vec::new())
        .iter()
        .any(|shape| label_position(&shape.shape, "Unreadable settings").is_some()));
    assert!(frame(vec![], &mut Vec::new())
        .iter()
        .any(|shape| label_position(&shape.shape, "MCP: Broken MCP config").is_some()));
    assert!(click("Install MCP").is_empty());
    let shapes = frame(vec![], &mut Vec::new());
    let position = |label| {
        shapes
            .iter()
            .find_map(|shape| label_position(&shape.shape, label))
            .unwrap()
    };
    let (mcp, skill) = (position("Install MCP"), position("Install Skill"));
    let codex = position("Codex");
    assert!(shapes.iter().any(|shape| {
        let egui::Shape::Rect(icon) = &shape.shape else {
            return false;
        };
        icon.brush.is_some()
            && icon.rect.size() == Vec2::splat(16.0)
            && icon.rect.right() < codex.x
            && (icon.rect.center().y - codex.y).abs() < 4.0
            && icon.fill == pal.text_primary
    }));
    for (label, color) in [("Detected", pal.ok_fg), ("Not detected", pal.text_muted)] {
        assert!(shapes.iter().any(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return false;
            };
            text.galley.text() == label
                && (text.override_text_color == Some(color)
                    || text
                        .galley
                        .job
                        .sections
                        .iter()
                        .any(|section| section.format.color == color))
        }));
    }
    assert!(
        mcp.x < skill.x && skill.x < width,
        "controls exceed {width}px: {mcp:?}, {skill:?}"
    );
    assert!(
        (mcp.y - skill.y).abs() < 2.0,
        "agent actions must share a row"
    );
    assert!(frame(vec![], &mut Vec::new())
        .iter()
        .any(|shape| label_position(
            &shape.shape,
            "Choose an enabled Drive account to install MCP."
        )
        .is_some()));
    click("Select Drive account");
    click("Work Drive\ntest@example.test");
    assert_eq!(
        click("Install MCP"),
        [UiAction::ManageAgent(agent, Change::InstallMcp(account))]
    );
    cache(false);
    assert_eq!(
        click("Install Skill"),
        [UiAction::ManageAgent(agent, Change::InstallSkill)]
    );
    cache(true);
    assert_eq!(
        click("Uninstall MCP"),
        [UiAction::ManageAgent(agent, Change::UninstallMcp)]
    );
    cache(true);
    assert_eq!(
        click("Uninstall Skill"),
        [UiAction::ManageAgent(agent, Change::UninstallSkill)]
    );
    cache(true);
    assert!(click("Refresh agents").is_empty());
    assert!(ctx
        .data_mut(|data| data.get_temp::<AgentRows>(id))
        .is_none());
}

#[test]
fn account_picker_clears_a_selection_when_its_drive_is_paused() {
    let ctx = egui::Context::default();
    let pal = palette(ThemeMode::DarkStudio);
    let (bridge, _) = Bridge::new(Settings::default());
    let mut state = bridge
        .add_account(
            "Drive".into(),
            "drive@example.test".into(),
            "Drive".into(),
            false,
        )
        .unwrap();
    let id = Id::unique("test-mcp-account");
    let account = state.accounts[0].id;
    ctx.data_mut(|data| data.insert_temp(id, account));
    let render = |state: &AppStateResponse, expected| {
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            assert_eq!(account_picker(ui, &pal, state, id), expected)
        });
        output.textures_delta.clear();
        output
    };
    let _ = render(&state, Some(account));
    state.accounts[0].enabled = false;
    let output = render(&state, None);
    assert!(output.shapes.iter().any(|shape| label_position(
        &shape.shape,
        "Connect or enable a Drive account to install MCP."
    )
    .is_some()));
    assert!(ctx.data(|data| data.get_temp::<Uuid>(id)).is_none());
}
