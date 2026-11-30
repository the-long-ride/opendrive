use opendrive_core::{Settings, UiLanguage};

#[test]
fn legacy_settings_default_to_english_and_all_choices_round_trip() {
    let mut legacy = serde_json::to_value(Settings::default()).unwrap();
    legacy.as_object_mut().unwrap().remove("ui_language");
    assert_eq!(
        serde_json::from_value::<Settings>(legacy)
            .unwrap()
            .ui_language,
        UiLanguage::English
    );
    for language in [
        UiLanguage::English,
        UiLanguage::Vietnamese,
        UiLanguage::Spanish,
        UiLanguage::Chinese,
        UiLanguage::Japanese,
        UiLanguage::Korean,
        UiLanguage::Russian,
    ] {
        let settings = Settings {
            ui_language: language,
            ..Default::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&json).unwrap().ui_language,
            language
        );
    }
}
