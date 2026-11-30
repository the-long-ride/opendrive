use super::render_mcp_permissions;
use crate::design::theme::{apply_studio_theme, palette, ThemeMode};
use crate::design::widgets_controls::TACTILE_SWITCH_SIZE;
use crate::desktop::modals::mcp_cards::label_position;
use crate::desktop::{ControlCenterApp, UiAction};
use crate::runtime::bridge::AppStateResponse;
use crate::runtime::ui::build_bridge_in_dirs;
use eframe::egui::{self, epaint::Shape, Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use opendrive_core::{load_settings, AppController, Settings};
use uuid::Uuid;

fn frame(
    ctx: &egui::Context,
    state: &AppStateResponse,
    actions: &mut Vec<UiAction>,
    events: Vec<Event>,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 400.0))),
            events,
            ..Default::default()
        },
        |ui| render_mcp_permissions(ui, &palette(ThemeMode::DarkStudio), state, actions),
    );
    output.textures_delta.clear();
    output
}

fn click(ctx: &egui::Context, state: &AppStateResponse, label: &str) -> Vec<UiAction> {
    let mut actions = Vec::new();
    frame(ctx, state, &mut actions, Vec::new());
    let output = frame(ctx, state, &mut actions, Vec::new());
    let label_pos = output
        .shapes
        .iter()
        .find_map(|shape| label_position(&shape.shape, label))
        .unwrap_or_else(|| panic!("{label} was not rendered"));
    let pos = if label == "MCP Account Access" {
        label_pos
    } else {
        let account_index = state
            .accounts
            .iter()
            .position(|account| account.nickname == label)
            .unwrap();
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(shape) if shape.rect.size() == TACTILE_SWITCH_SIZE => {
                    Some(shape.rect.center())
                }
                _ => None,
            })
            .nth(account_index)
            .unwrap()
    };
    for pressed in [true, false] {
        let _ = frame(
            ctx,
            state,
            &mut actions,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    actions
}

fn assert_disclosure_chevron(output: &egui::FullOutput, expanded: bool) {
    let accent = palette(ThemeMode::DarkStudio).accent_blue;
    let strokes: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::LineSegment { points, stroke }
                if stroke.color == accent && stroke.width == 2.0 =>
            {
                Some(*points)
            }
            _ => None,
        })
        .collect();
    assert_eq!(strokes.len(), 2);
    let [[start, tip], [join, end]] = [strokes[0], strokes[1]];
    assert_eq!(tip, join);
    if expanded {
        assert!(tip.y > start.y && tip.y > end.y);
    } else {
        assert!(tip.x > start.x && tip.x > end.x);
    }
    for point in [start, tip, end] {
        assert!(output.shapes.iter().any(|clipped| matches!(
            &clipped.shape,
            Shape::Circle(circle) if circle.center == point && circle.fill == accent
        )));
    }
}

#[test]
fn account_switch_keeps_mcp_opt_in_explicit_and_revocable() {
    let config = std::env::temp_dir().join(format!("od-mcp-settings-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&config).unwrap();
    let bridge = build_bridge_in_dirs(
        AppController::new(Settings::default()),
        Some(config.clone()),
        None,
    )
    .unwrap();
    let ctx = egui::Context::default();
    apply_studio_theme(&ctx, ThemeMode::DarkStudio);
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    let empty = bridge.state_snapshot();
    let collapsed = frame(&ctx, &empty, &mut Vec::new(), Vec::new());
    assert_disclosure_chevron(&collapsed, false);
    assert!(click(&ctx, &empty, "MCP Account Access").is_empty());
    let expanded = frame(&ctx, &empty, &mut Vec::new(), Vec::new());
    assert_disclosure_chevron(&expanded, true);
    assert!(expanded.shapes.iter().any(|shape| label_position(
        &shape.shape,
        "Connect an account to configure MCP access."
    )
    .is_some()));
    for (name, read_only) in [("Writer", false), ("Reader", true)] {
        bridge
            .add_account(
                name.into(),
                format!("{name}@example.test"),
                name.into(),
                read_only,
            )
            .unwrap();
    }
    let mut app = ControlCenterApp::new(bridge.clone());
    let shown = frame(&ctx, &app.state, &mut Vec::new(), Vec::new());
    for label in ["Writer@example.test", "Reader@example.test", "Allow writes"] {
        assert!(shown
            .shapes
            .iter()
            .any(|shape| label_position(&shape.shape, label).is_some()));
    }
    assert!(click(&ctx, &app.state, "Reader").is_empty());
    let writer = app
        .state
        .accounts
        .iter()
        .find(|account| account.nickname == "Writer")
        .unwrap()
        .id;
    let mut actions = click(&ctx, &app.state, "Writer");
    assert!(
        matches!(actions.as_slice(), [UiAction::SetMcpWrites { account, enabled: true }] if *account == writer)
    );
    app.apply_action(actions.pop().unwrap());
    assert_eq!(
        load_settings(&config).unwrap().mcp_write_accounts,
        [writer].into()
    );

    let mut paused = app.state.clone();
    paused
        .accounts
        .iter_mut()
        .find(|account| account.id == writer)
        .unwrap()
        .enabled = false;
    assert_eq!(
        click(&ctx, &paused, "Writer"),
        [UiAction::SetMcpWrites {
            account: writer,
            enabled: false
        }]
    );
    paused.settings.mcp_write_accounts.clear();
    assert!(click(&ctx, &paused, "Writer").is_empty());

    app.state = bridge
        .account_action("toggle_readonly", Some(&writer.to_string()))
        .unwrap();
    let mut actions = click(&ctx, &app.state, "Writer");
    assert!(
        matches!(actions.as_slice(), [UiAction::SetMcpWrites { account, enabled: false }] if *account == writer)
    );
    app.apply_action(actions.pop().unwrap());
    assert!(load_settings(&config)
        .unwrap()
        .mcp_write_accounts
        .is_empty());
    drop((app, bridge));
    std::fs::remove_dir_all(config).unwrap();
}
