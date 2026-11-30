use eframe::egui::{epaint::ClippedShape, Pos2, Shape};

pub fn has_inspector_name(labels: &[String], name: &str) -> bool {
    labels
        .windows(3)
        .any(|labels| labels == ["Metadata", "Name", name])
}

pub fn leftmost_text(shapes: &[ClippedShape], label: &str) -> Option<Pos2> {
    fn find(shape: &Shape, label: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(text) if text.galley.text() == label => {
                Some(text.galley.rect.translate(text.pos.to_vec2()).center())
            }
            Shape::Vec(shapes) => shapes
                .iter()
                .filter_map(|shape| find(shape, label))
                .min_by(|left, right| left.x.total_cmp(&right.x)),
            _ => None,
        }
    }
    shapes
        .iter()
        .filter_map(|clipped| find(&clipped.shape, label))
        .min_by(|left, right| left.x.total_cmp(&right.x))
}
