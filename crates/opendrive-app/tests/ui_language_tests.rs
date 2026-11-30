use eframe::egui;
use opendrive_app::design::i18n::{set_language, tr, translate};
use opendrive_app::design::theme::{palette, ThemeMode};
use opendrive_app::desktop::bento::render_bento_overview;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::{Settings, UiLanguage};

#[test]
fn all_supported_languages_translate_dashboard_and_explorer_labels() {
    use UiLanguage::*;
    for (language, expected) in [
        (English, "Favorites"),
        (Vietnamese, "Yêu thích"),
        (Spanish, "Favoritos"),
        (Chinese, "收藏夹"),
        (Japanese, "お気に入り"),
        (Korean, "즐겨찾기"),
        (Russian, "Избранное"),
    ] {
        assert_eq!(translate(language, "Favorites"), expected);
        if language != English {
            assert_ne!(
                translate(language, "Connected Accounts"),
                "Connected Accounts"
            );
        }
        assert_eq!(
            translate(language, "Uncatalogued label"),
            "Uncatalogued label"
        );
    }
}

fn contains_text(shape: &egui::Shape, expected: &str) -> bool {
    match shape {
        egui::Shape::Text(text) => text.galley.text() == expected,
        egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_text(shape, expected)),
        _ => false,
    }
}

#[test]
fn the_workspace_renders_the_selected_language() {
    let ctx = egui::Context::default();
    let (bridge, _events) = Bridge::new(Settings::default());
    let state = bridge.state_snapshot();
    let palette = palette(ThemeMode::DarkStudio);
    for (language, heading) in [
        (UiLanguage::English, "Storage & Workspace"),
        (UiLanguage::Spanish, "Almacenamiento y espacio de trabajo"),
    ] {
        set_language(&ctx, language);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            render_bento_overview(ui, &palette, &state, Default::default(), &mut Vec::new());
        });
        output.textures_delta.clear();
        assert!(output
            .shapes
            .iter()
            .any(|shape| contains_text(&shape.shape, heading)));
    }
}

#[test]
fn the_ui_context_defaults_to_english_and_switches_languages_in_place() {
    let ctx = egui::Context::default();
    for (language, expected) in [
        (None, "Favorites"),
        (Some(UiLanguage::Japanese), "お気に入り"),
        (Some(UiLanguage::Russian), "Избранное"),
        (Some(UiLanguage::English), "Favorites"),
    ] {
        if let Some(language) = language {
            set_language(&ctx, language);
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(tr(ui, "Favorites"), expected);
        });
        out.textures_delta.clear();
    }
}
