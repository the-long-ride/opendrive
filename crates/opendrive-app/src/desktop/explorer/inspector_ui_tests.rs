use super::*;
use crate::design::theme::{palette, ThemeMode};
use crate::runtime::explorer_inspector::InspectorData;
use egui::{Event, Modifiers, PointerButton, RawInput, Shape, Vec2};

fn frame(
    ctx: &egui::Context,
    state: &mut InspectorState,
    width: f32,
    events: Vec<Event>,
) -> (Vec<UiAction>, Vec<(String, Pos2)>) {
    let mut actions = Vec::new();
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 900.0))),
            events,
            ..Default::default()
        },
        |ui| {
            render_inspected_browser(
                ui,
                &palette(ThemeMode::DarkStudio),
                state,
                &mut actions,
                |ui, _| {
                    ui.label("Drive Browser");
                },
            );
        },
    );
    out.textures_delta.clear();
    let mut labels = Vec::new();
    for clipped in out.shapes {
        collect_labels(&clipped.shape, &mut labels);
    }
    (actions, labels)
}

fn collect_labels(shape: &Shape, labels: &mut Vec<(String, Pos2)>) {
    match shape {
        Shape::Text(text) => {
            labels.push((
                text.galley.text().to_owned(),
                shape.visual_bounding_rect().center(),
            ));
        }
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_labels(shape, labels);
            }
        }
        Shape::Rect(grip) if grip.rect.size() == Vec2::new(3.0, 34.0) => {
            labels.push(("width grip".into(), grip.rect.center()));
        }
        Shape::Rect(grip) if grip.rect.size() == Vec2::new(34.0, 3.0) => {
            labels.push(("height grip".into(), grip.rect.center()));
        }
        Shape::Rect(image) if image.brush.is_some() => {
            labels.push(("preview image".into(), image.rect.max));
            labels.push(("preview image start".into(), image.rect.min));
        }
        _ => {}
    }
}

fn click(
    ctx: &egui::Context,
    state: &mut InspectorState,
    width: f32,
    position: Pos2,
) -> Vec<UiAction> {
    frame(
        ctx,
        state,
        width,
        vec![
            Event::PointerMoved(position),
            Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
    )
    .0
}

#[test]
fn inspector_handles_resize_panel_and_preview_metadata_and_activity_sections() {
    let ctx = egui::Context::default();
    let mut state = InspectorState::default();
    state.content = Some(Ok(InspectorData {
        file: serde_json::from_value(serde_json::json!({
            "id": "file", "name": "Notes", "mimeType": "text/plain"
        }))
        .unwrap(),
        preview: Preview::Text("A line of preview text.".into()),
        activity: RecentActivity::Events(Vec::new()),
    }));
    let width = 1100.0;
    let drag = |state: &mut InspectorState, start, change| {
        let end = start + change;
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            &ctx,
            state,
            width,
            vec![Event::PointerMoved(start), press(start, true)],
        );
        frame(&ctx, state, width, vec![Event::PointerMoved(end)]);
        frame(&ctx, state, width, vec![press(end, false)]).1
    };
    let (_, before) = frame(&ctx, &mut state, width, vec![]);
    position(&before, "A line of preview text.");
    let wide = drag(
        &mut state,
        position(&before, "width grip"),
        Vec2::new(-85.0, 0.0),
    );
    assert!(position(&wide, "Details").x < position(&before, "Details").x - 40.0);
    let taller = drag(
        &mut state,
        position(&wide, "height grip"),
        Vec2::new(0.0, 65.0),
    );
    assert!(position(&taller, "Metadata").y > position(&wide, "Metadata").y + 30.0);
    let activity_grip = taller
        .iter()
        .filter(|(label, _)| label == "height grip")
        .nth(1)
        .unwrap()
        .1;
    let activity = drag(&mut state, activity_grip, Vec2::new(0.0, -55.0));
    assert!(
        position(&activity, "Recent activity").y < position(&taller, "Recent activity").y - 25.0
    );
    assert_eq!(
        position(&activity, "Drive Browser"),
        position(&before, "Drive Browser")
    );
    state.texture = Some(ctx.load_texture(
        "preview-test",
        egui::ColorImage::filled([640, 320], egui::Color32::WHITE),
        egui::TextureOptions::LINEAR,
    ));
    let (_, image) = frame(&ctx, &mut state, width, vec![]);
    let bottom = position(&image, "preview image");
    let size = bottom - position(&image, "preview image start");
    assert!(size.x > 240.0 && (size.x / size.y - 2.0).abs() < 0.01);
    assert!(bottom.y < position(&image, "Metadata").y);
    state.texture = Some(ctx.load_texture(
        "preview-small",
        egui::ColorImage::filled([108, 90], egui::Color32::WHITE),
        egui::TextureOptions::LINEAR,
    ));
    let (_, image) = frame(&ctx, &mut state, width, vec![]);
    assert_eq!(
        position(&image, "preview image") - position(&image, "preview image start"),
        Vec2::new(108.0, 90.0),
    );
}

fn position(labels: &[(String, Pos2)], label: &str) -> Pos2 {
    labels
        .iter()
        .find(|(text, _)| text == label)
        .unwrap_or_else(|| panic!("missing inspector label {label:?}: {labels:?}"))
        .1
}

#[test]
fn compact_inspector_opens_without_hiding_the_browser_and_shows_metadata_errors() {
    let ctx = egui::Context::default();
    let mut state = InspectorState::default();
    let (_, labels) = frame(&ctx, &mut state, 600.0, vec![]);
    position(&labels, "Drive Browser");
    assert!(!labels.iter().any(|(label, _)| label == "Details"));
    click(&ctx, &mut state, 600.0, Pos2::new(579.0, 20.0));
    assert!(state.narrow_open);
    state.content = Some(Err("Drive metadata is unavailable".into()));
    frame(&ctx, &mut state, 600.0, vec![]);
    let (_, labels) = frame(&ctx, &mut state, 600.0, vec![]);
    position(&labels, "Explorer Details");
    position(&labels, "Drive metadata is unavailable");
    position(&labels, "Drive Browser");
}

#[test]
fn inspector_offers_sign_in_actions_while_activity_authorization_is_in_progress() {
    let ctx = egui::Context::default();
    let mut state = InspectorState::default();
    state.content = Some(Ok(InspectorData {
        file: serde_json::from_value(serde_json::json!({
            "id": "file",
            "name": "Notes",
            "mimeType": "text/plain",
            "size": "22",
            "modifiedTime": "2026-11-29T10:00:00Z",
            "createdTime": "2026-11-28T10:00:00Z",
            "description": "Meeting agenda"
        }))
        .unwrap(),
        preview: Preview::Loading,
        activity: RecentActivity::ConsentRequired,
    }));
    let (_, labels) = frame(&ctx, &mut state, 1100.0, vec![]);
    position(&labels, "Loading preview");
    assert!(position(&labels, "Modified").y < position(&labels, "2026-11-29T10:00:00Z").y);
    assert!(position(&labels, "Created").y < position(&labels, "2026-11-28T10:00:00Z").y);
    position(&labels, "Meeting agenda");
    let authorize = position(&labels, "Authorize Drive Activity");
    assert!(matches!(
        click(&ctx, &mut state, 1100.0, authorize).as_slice(),
        [UiAction::AuthorizeExplorerActivity]
    ));

    state.authorizing = true;
    let (_, labels) = frame(&ctx, &mut state, 1100.0, vec![]);
    position(&labels, "Authorizing Drive Activity");
    assert!(!labels.iter().any(|(label, _)| label == "Open Sign-in"));
    state.auth_link_ready = true;
    let (_, labels) = frame(&ctx, &mut state, 1100.0, vec![]);
    let authorize = position(&labels, "Authorize Drive Activity");
    assert!(click(&ctx, &mut state, 1100.0, authorize).is_empty());
    assert!(matches!(
        click(&ctx, &mut state, 1100.0, position(&labels, "Open Sign-in")).as_slice(),
        [UiAction::OpenAuthBrowser]
    ));
    assert!(matches!(
        click(
            &ctx,
            &mut state,
            1100.0,
            position(&labels, "Copy Sign-in Link")
        )
        .as_slice(),
        [UiAction::CopyAuthLink]
    ));
    assert!(matches!(
        click(&ctx, &mut state, 1100.0, position(&labels, "Cancel")).as_slice(),
        [UiAction::CancelAuth]
    ));

    state.authorizing = false;
    let data = state.content.as_mut().unwrap().as_mut().unwrap();
    data.activity = RecentActivity::ApiDisabled;
    let (_, labels) = frame(&ctx, &mut state, 1100.0, vec![]);
    position(
        &labels,
        "Enable the Drive Activity API in your Google Cloud project, then refresh.",
    );
    let data = state.content.as_mut().unwrap().as_mut().unwrap();
    data.activity = RecentActivity::Unavailable;
    let (_, labels) = frame(&ctx, &mut state, 1100.0, vec![]);
    position(&labels, "Drive Activity is unavailable for this item.");
}
