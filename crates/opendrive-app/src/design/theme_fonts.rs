//! Dynamic UI font loading with Unicode Latin & CJK fallback preservation.

use eframe::egui;
use opendrive_core::UiLanguage;
use std::sync::{Arc, OnceLock};

fn unicode_fallback_fonts() -> &'static Vec<(&'static str, Arc<egui::FontData>)> {
    static FONTS: OnceLock<Vec<(&'static str, Arc<egui::FontData>)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut out = Vec::new();
        let groups = [
            (
                "od_lat",
                "C:\\Windows\\Fonts\\segoeui.ttf|/System/Library/Fonts/Supplemental/Arial Unicode.ttf|/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ),
            (
                "od_cjk",
                "C:\\Windows\\Fonts\\msyh.ttc|C:\\Windows\\Fonts\\simsun.ttc|/System/Library/Fonts/PingFang.ttc|/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc|/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            ),
            (
                "od_japanese",
                "C:\\Windows\\Fonts\\YuGothR.ttc|C:\\Windows\\Fonts\\meiryo.ttc|/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            ),
            (
                "od_korean",
                "C:\\Windows\\Fonts\\malgun.ttf|/System/Library/Fonts/AppleSDGothicNeo.ttc",
            ),
        ];
        for (k, ps) in groups {
            if let Some(b) = ps.split('|').find_map(|p| std::fs::read(p).ok()) {
                out.push((k, Arc::new(egui::FontData::from_owned(b))));
            }
        }
        let cjk = include_bytes!("../../assets/fonts/OpenDriveSansCJK-Regular.ttf");
        out.push((
            "od_cjk_fallback",
            Arc::new(egui::FontData::from_owned(cjk.to_vec())),
        ));
        out
    })
}

pub fn apply_ui_font(
    ctx: &egui::Context,
    active_family: Option<&str>,
    custom_bytes: Option<Vec<u8>>,
    language: UiLanguage,
) {
    let applied_key = format!(
        "{language:?}:{}",
        active_family
            .filter(|_| custom_bytes.is_some())
            .unwrap_or("__default__")
    );
    let state_id = egui::Id::unique("od_applied_font_key");
    let already_applied = ctx.data_mut(|d| {
        let prev = d.get_temp::<String>(state_id);
        if prev.as_deref() == Some(applied_key.as_str()) {
            true
        } else {
            d.insert_temp(state_id, applied_key.clone());
            false
        }
    });
    if already_applied {
        return;
    }

    let mut defs = egui::FontDefinitions::default();
    if let Some(bytes) = custom_bytes {
        let name = "od_user_font".to_string();
        defs.font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
        defs.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    for key in language_font_order(language) {
        let Some((_, data)) = unicode_fallback_fonts().iter().find(|(id, _)| *id == key) else {
            continue;
        };
        defs.font_data.insert(key.to_string(), Arc::clone(data));
        defs.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push(key.to_string());
        defs.families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push(key.to_string());
    }
    ctx.set_fonts(defs);
}

pub(super) fn language_font_order(language: UiLanguage) -> [&'static str; 5] {
    let preferred = match language {
        UiLanguage::Japanese => ["od_japanese", "od_korean", "od_cjk", "od_lat"],
        UiLanguage::Korean => ["od_korean", "od_japanese", "od_cjk", "od_lat"],
        UiLanguage::Chinese => ["od_cjk", "od_japanese", "od_korean", "od_lat"],
        _ => ["od_lat", "od_cjk", "od_japanese", "od_korean"],
    };
    [
        preferred[0],
        preferred[1],
        preferred[2],
        preferred[3],
        "od_cjk_fallback",
    ]
}
