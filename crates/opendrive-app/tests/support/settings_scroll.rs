use eframe::egui::{self, Pos2, RawInput, Rect, Shape, Vec2};
use opendrive_app::desktop::ControlCenterApp;

pub fn assert_bandwidth_and_cache_are_scrollable(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    size: Vec2,
) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events: vec![
            egui::Event::PointerMoved(Pos2::new(size.x * 0.5, size.y * 0.55)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -600.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::default(),
            },
        ],
        ..Default::default()
    };
    ctx.run_ui(raw, |ui| app.render_root(ui))
        .textures_delta
        .clear();
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        },
        |ui| app.render_root(ui),
    );
    output.textures_delta.clear();
    let texts = collect_texts(&output.shapes);
    for expected in ["Bandwidth", "Cache Limit"] {
        assert!(
            texts.iter().any(|text| text == expected),
            "missing {expected}"
        );
    }
}

pub fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut output = Vec::new();
    shapes
        .iter()
        .for_each(|clipped| collect_shape_texts(&clipped.shape, &mut output));
    output
}

fn collect_shape_texts(shape: &Shape, output: &mut Vec<String>) {
    match shape {
        Shape::Text(text) => output.push(text.galley.text().to_owned()),
        Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|shape| collect_shape_texts(shape, output)),
        _ => {}
    }
}
