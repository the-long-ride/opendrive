//! Desktop copy, keyed by English text. Account names, filenames, and other user data stay literal.

use eframe::egui::{Context, Id, Ui};
use opendrive_core::UiLanguage;
use std::collections::HashMap;
use std::sync::LazyLock;

const CATALOGS: &[&str] = &[
    include_str!("i18n/settings.tsv"),
    include_str!("i18n/desktop.tsv"),
    include_str!("i18n/explorer.tsv"),
    include_str!("i18n/tooltips.tsv"),
    include_str!("i18n/guide.tsv"),
];

static TRANSLATIONS: LazyLock<HashMap<&'static str, [&'static str; 6]>> = LazyLock::new(|| {
    let mut translations = HashMap::new();
    for line in CATALOGS.iter().flat_map(|catalog| catalog.lines()) {
        if line.trim().is_empty() {
            continue;
        }
        let mut fields = line.split('\t');
        let key = fields
            .next()
            .filter(|key| !key.is_empty())
            .expect("translation key");
        let row = std::array::from_fn(|_| {
            fields
                .next()
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| panic!("missing translation for {key}"))
        });
        assert!(fields.next().is_none(), "too many translations for {key}");
        if let Some(previous) = translations.insert(key, row) {
            assert_eq!(previous, row, "conflicting translations for {key}");
        }
    }
    translations
});

pub fn set_language(ctx: &Context, language: UiLanguage) {
    ctx.data_mut(|data| data.insert_temp(Id::unique("ui_language"), language));
}

pub fn language(ctx: &Context) -> UiLanguage {
    ctx.data(|data| data.get_temp(Id::unique("ui_language")))
        .unwrap_or_default()
}

pub fn translate(language: UiLanguage, english: &str) -> &str {
    use UiLanguage as L;
    let index = match language {
        L::English => return english,
        L::Vietnamese => 0,
        L::Spanish => 1,
        L::Chinese => 2,
        L::Japanese => 3,
        L::Korean => 4,
        L::Russian => 5,
    };
    TRANSLATIONS.get(english).map_or(english, |row| row[index])
}

pub fn tr<'a>(ui: &Ui, english: &'a str) -> &'a str {
    translate(language(ui.ctx()), english)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontData, FontFamily, FontId};

    #[test]
    fn bundled_cjk_fallback_covers_all_translated_catalog_glyphs() {
        let ctx = Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        fonts.font_data.insert(
            "opendrive_cjk_test".into(),
            std::sync::Arc::new(FontData::from_owned(
                include_bytes!("../../assets/fonts/OpenDriveSansCJK-Regular.ttf").to_vec(),
            )),
        );
        fonts
            .families
            .insert(FontFamily::Proportional, vec!["opendrive_cjk_test".into()]);
        fonts.families.insert(
            FontFamily::Name("opendrive_cjk_test".into()),
            vec!["opendrive_cjk_test".into()],
        );
        ctx.set_fonts(fonts);
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        let font = FontId::new(14.0, FontFamily::Name("opendrive_cjk_test".into()));
        let glyphs: Vec<_> = CATALOGS
            .iter()
            .flat_map(|catalog| catalog.lines())
            .flat_map(|line| line.split('\t').skip(1).flat_map(str::chars))
            .filter(|character| is_cjk(*character))
            .collect();
        let missing = ctx.fonts_mut(|fonts| {
            glyphs
                .into_iter()
                .filter(|character| !fonts.has_glyph(&font, *character))
                .collect::<Vec<_>>()
        });
        assert!(missing.is_empty(), "missing locale glyphs: {missing:?}");
    }

    #[test]
    fn language_font_selection_prefers_region_fonts_before_the_cjk_fallback() {
        assert_eq!(
            crate::design::theme_fonts::language_font_order(UiLanguage::Japanese),
            [
                "od_japanese",
                "od_korean",
                "od_cjk",
                "od_lat",
                "od_cjk_fallback"
            ]
        );
        assert_eq!(
            crate::design::theme_fonts::language_font_order(UiLanguage::Korean),
            [
                "od_korean",
                "od_japanese",
                "od_cjk",
                "od_lat",
                "od_cjk_fallback"
            ]
        );
        assert_eq!(
            crate::design::theme_fonts::language_font_order(UiLanguage::Chinese),
            [
                "od_cjk",
                "od_japanese",
                "od_korean",
                "od_lat",
                "od_cjk_fallback"
            ]
        );
    }

    fn is_cjk(character: char) -> bool {
        matches!(
            character as u32,
            0x2E80..=0x2FFF
                | 0x3000..=0x30FF
                | 0x31F0..=0x31FF
                | 0x3400..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xF900..=0xFAFF
                | 0xFF00..=0xFFEF
                | 0xAC00..=0xD7AF
                | 0x1100..=0x11FF
                | 0x3130..=0x318F
        )
    }
}
