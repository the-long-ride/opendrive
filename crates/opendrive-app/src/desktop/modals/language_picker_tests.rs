use super::*;
use crate::desktop::modals::mcp_cards::label_position;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

#[test]
fn displays_seven_native_names_and_dispatches_a_language_change() {
    let ctx = egui::Context::default();
    crate::design::theme::apply_studio_theme(&ctx, crate::design::theme::ThemeMode::DarkStudio);
    let mut actions = Vec::new();
    let frame = |events, actions: &mut Vec<UiAction>| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380.0, 420.0))),
                events,
                ..Default::default()
            },
            |ui| language_picker(ui, UiLanguage::English, actions),
        );
        output.textures_delta.clear();
        output.shapes
    };
    let click = |position, actions: &mut Vec<UiAction>| {
        for pressed in [true, false] {
            frame(
                vec![
                    Event::PointerMoved(position),
                    Event::PointerButton {
                        pos: position,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                actions,
            );
        }
    };
    frame(vec![], &mut actions);
    let position = frame(vec![], &mut actions)
        .iter()
        .find_map(|shape| label_position(&shape.shape, "English"))
        .unwrap();
    click(position, &mut actions);
    let shapes = frame(vec![], &mut actions);
    for (_, _, name) in LANGUAGES {
        assert!(
            shapes
                .iter()
                .any(|shape| label_position(&shape.shape, name).is_some()),
            "missing {name}"
        );
    }
    let spanish = shapes
        .iter()
        .find_map(|shape| label_position(&shape.shape, "Español"))
        .unwrap();
    click(spanish, &mut actions);
    assert_eq!(actions, [UiAction::SetUiLanguage(UiLanguage::Spanish)]);
}
