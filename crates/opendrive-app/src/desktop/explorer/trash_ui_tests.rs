use super::*;
use crate::design::theme::{palette, ThemeMode};
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};

#[test]
fn trash_header_selects_and_clears_items_and_renders_available_metadata() {
    let mut view = TrashView::default();
    view.items.extend(
        [
            ("first", "2026-11-29T12:34:56Z"),
            ("second", "2026-11-29T12"),
            ("third", "unknown"),
        ]
        .map(|(id, time)| {
            serde_json::from_value::<DriveFileDetails>(serde_json::json!({
                "id": id,
                "name": id,
                "mimeType": "text/plain",
                "size": "1024",
                "modifiedTime": time
            }))
            .unwrap()
        }),
    );
    let ctx = egui::Context::default();
    let pal = palette(ThemeMode::DarkStudio);
    let render = |view: &TrashView, events: Vec<Event>| {
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(850.0, 520.0))),
                events,
                ..Default::default()
            },
            |ui| render_trash(ui, &pal, view, true, Default::default(), &mut actions),
        );
        output.textures_delta.clear();
        (output.shapes, actions)
    };
    let (shapes, _) = render(&view, vec![]);
    assert!(shapes.iter().any(|shape| {
        matches!(&shape.shape, Shape::Text(text) if text.galley.text() == "2026-11-29 12:34")
    }));
    let header = shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Rect(rect) if rect.rect.width() > 700.0 && rect.rect.height() == 29.0 => {
                Some(rect.rect)
            }
            _ => None,
        })
        .unwrap();
    let checkbox = Pos2::new(header.left() + 20.0, header.center().y);
    let click = |view: &TrashView| {
        let mut actions = Vec::new();
        for pressed in [true, false] {
            let (_, frame) = render(
                view,
                vec![
                    Event::PointerMoved(checkbox),
                    Event::PointerButton {
                        pos: checkbox,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            actions.extend(frame);
        }
        actions
    };
    assert_eq!(click(&view), [UiAction::Trash(Action::SelectAll)]);
    view.selection.ids = view.items.iter().map(|item| item.id.clone()).collect();
    assert_eq!(click(&view), [UiAction::Trash(Action::Select(None))]);
}
