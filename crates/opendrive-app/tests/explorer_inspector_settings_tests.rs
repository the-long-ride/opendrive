use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::ui::build_bridge_in_dirs;
use opendrive_core::{load_settings, save_settings, AppController, Settings};

#[test]
fn explorer_details_are_on_for_existing_settings_and_toggle_persists() {
    let config =
        std::env::temp_dir().join(format!("od-inspector-settings-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&config).unwrap();
    let original = Settings::default();
    assert!(original.explorer_details_panel);
    save_settings(&config, &original).unwrap();
    let settings_path = config.join("settings.json");
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).unwrap()).unwrap();
    saved
        .as_object_mut()
        .unwrap()
        .remove("explorer_details_panel");
    std::fs::write(&settings_path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let migrated = load_settings(&config).unwrap();
    assert!(migrated.explorer_details_panel);

    let bridge =
        build_bridge_in_dirs(AppController::new(migrated), Some(config.clone()), None).unwrap();
    let mut app = ControlCenterApp::new(bridge);
    app.apply_action(UiAction::ToggleExplorerDetailsPanel);
    assert!(!app.state.settings.explorer_details_panel);
    assert!(!load_settings(&config).unwrap().explorer_details_panel);
    app.apply_action(UiAction::ToggleExplorerDetailsPanel);
    assert!(load_settings(&config).unwrap().explorer_details_panel);
    std::fs::remove_dir_all(config).unwrap();
}
