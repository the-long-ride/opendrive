use super::*;
use uuid::Uuid;

#[test]
fn legacy_devin_registration_is_detected_and_removed_without_touching_custom_entries() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (current, skill) = paths(&home.join("current"));
    let (legacy, legacy_skill) = legacy_paths(home);
    assert!(!devin_installed(home, &current).unwrap());
    assert!(!devin_skill_installed(home, &skill).unwrap());
    config::edit(&legacy, Some(Uuid::new_v4())).unwrap();
    edit_skill(&legacy_skill, true).unwrap();
    assert!(devin_installed(home, &current).unwrap());
    assert!(devin_skill_installed(home, &skill).unwrap());
    remove_devin_mcp(home, &current).unwrap();
    remove_devin_skill(home, &skill).unwrap();
    assert!(!devin_installed(home, &current).unwrap());
    assert!(!devin_skill_installed(home, &skill).unwrap());

    let custom = r#"{"mcpServers":{"opendrive":{"command":"custom"}}}"#;
    fs::write(&legacy, custom).unwrap();
    fs::create_dir_all(legacy_skill.parent().unwrap()).unwrap();
    fs::write(&legacy_skill, "custom skill").unwrap();
    remove_devin_mcp(home, &current).unwrap();
    remove_devin_skill(home, &skill).unwrap();
    assert_eq!(fs::read_to_string(&legacy).unwrap(), custom);
    assert_eq!(fs::read_to_string(&legacy_skill).unwrap(), "custom skill");
}

#[test]
fn devin_profile_errors_are_reported_without_hiding_legacy_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (current, skill) = paths(&home.join("current"));
    let (legacy, legacy_skill) = legacy_paths(home);
    fs::create_dir_all(current.parent().unwrap()).unwrap();
    fs::write(&current, "broken json").unwrap();
    assert!(devin_installed(home, &current).is_err());
    config::edit(&legacy, Some(Uuid::new_v4())).unwrap();
    assert!(remove_devin_mcp(home, &current).is_err());
    assert!(!config::installed(&legacy).unwrap());
    assert_eq!(fs::read_to_string(&current).unwrap(), "broken json");

    fs::create_dir_all(&skill).unwrap();
    assert!(devin_skill_installed(home, &skill).is_err());
    edit_skill(&legacy_skill, true).unwrap();
    assert!(remove_devin_skill(home, &skill).is_err());
    assert!(!legacy_skill.exists());
    assert!(skill.is_dir());
}
