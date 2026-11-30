use eframe::egui::{self, Pos2, RawInput, Rect, Shape, Vec2};
use opendrive_app::design::theme::{palette, ThemeMode};
use opendrive_app::desktop::bento::render_bento_overview;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_drive::TransferRates;

#[test]
fn dashboard_cards_share_a_height_only_when_side_by_side() {
    let (bridge, _) = Bridge::new(Settings::default());
    let state = bridge.state_snapshot();
    let pal = palette(ThemeMode::ColorPop);
    for width in [720.0, 1100.0, 620.0] {
        let ctx = egui::Context::default();
        let mut frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 960.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    render_bento_overview(ui, &pal, &state, TransferRates::default(), &mut vec![]);
                });
            },
        );
        frame.textures_delta.clear();
        fn cards(shape: &Shape, color: egui::Color32, out: &mut Vec<Rect>) {
            match shape {
                Shape::Rect(shape) if shape.fill == color && shape.rect.width() > 250.0 => {
                    out.push(shape.rect);
                }
                Shape::Vec(items) => items.iter().for_each(|shape| cards(shape, color, out)),
                _ => {}
            }
        }
        let mut bounds = Vec::new();
        for shape in frame.shapes {
            cards(&shape.shape, pal.card_bg, &mut bounds);
        }
        let [storage, pulse] = bounds.as_slice() else {
            panic!("expected two card backgrounds, got {bounds:?}");
        };
        if width >= 700.0 {
            assert_eq!(storage.top(), pulse.top());
            assert_eq!(storage.bottom(), pulse.bottom());
        } else {
            assert!(storage.bottom() < pulse.top());
        }
    }
}
