use super::*;

#[test]
fn config_edits_refuse_ambiguous_shapes_and_keep_an_empty_config_unchanged_on_remove() {
    let account = Uuid::new_v4();
    let exe = "opendrive";
    let install = Some(account);
    for raw in [
        "broken",
        "mcp_servers = 42",
        "[mcp_servers]\nopendrive = true",
    ] {
        assert!(edit_toml(raw, exe, install).is_err(), "{raw}");
    }
    for raw in [
        "[]",
        r#"{"mcpServers":false}"#,
        r#"{"mcpServers":{"opendrive":0}}"#,
    ] {
        assert!(edit_json(raw, exe, install).is_err(), "{raw}");
    }
    assert_eq!(edit_toml("model = 'example'", exe, None).unwrap(), None);
    assert_eq!(edit_json("{}", exe, None).unwrap(), None);
    assert_eq!(edit_toml("[mcp_servers.other]", exe, None).unwrap(), None);
    assert_eq!(
        edit_json(r#"{"mcpServers":{"other":{}}}"#, exe, None).unwrap(),
        None
    );
    let registry = edit_toml("model = 'example'\n", exe, install)
        .unwrap()
        .unwrap();
    assert!(registry.contains("[mcp_servers.opendrive]"));
    assert_eq!(
        edit_toml(&registry, exe, None).unwrap().unwrap(),
        "model = 'example'\n"
    );
}

#[test]
fn registration_recognizes_the_stdio_shape_without_accepting_different_commands() {
    let account = Uuid::new_v4().to_string();
    let mut entry =
        json!({"type":"stdio","command":"opendrive.exe","args":["mcp","--account",account]});
    assert!(json_owned(&entry, "opendrive.exe"));
    entry["type"] = json!("http");
    assert!(!json_owned(&entry, "opendrive.exe"));
    entry["type"] = json!("stdio");
    entry["command"] = json!("other");
    assert!(!json_owned(&entry, "opendrive.exe"));
    entry["command"] = json!("portable/opendrive.exe");
    assert!(!json_owned(&entry, "opendrive.exe"));
    entry["command"] = json!("opendrive.exe");
    entry["args"][2] = json!(false);
    assert!(!json_owned(&entry, "opendrive.exe"));
    entry["args"] = json!(false);
    assert!(!json_owned(&entry, "opendrive.exe"));
    entry.as_object_mut().unwrap().remove("command");
    assert!(!json_owned(&entry, "opendrive.exe"));
}

#[test]
fn atomic_write_refuses_to_overwrite_a_file_created_or_changed_since_reading() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("config.toml");
    write(&file, "original", None).unwrap();
    assert!(write(&file, "new file", None).is_err());
    assert!(write(&file, "stale update", Some("older")).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "original");
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}
