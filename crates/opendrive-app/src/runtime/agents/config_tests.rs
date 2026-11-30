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

#[test]
fn status_reports_invalid_registry_shapes_without_editing_them() {
    let root = tempfile::tempdir().unwrap();
    let toml = root.path().join("config.toml");
    let json = root.path().join("mcp.json");
    for (path, invalid, valid) in [
        (
            &toml,
            [
                "broken",
                "mcp_servers = 42",
                "[mcp_servers]\nopendrive = true",
            ],
            "model = 'example'",
        ),
        (
            &json,
            ["[", "[]", r#"{"mcpServers":false}"#],
            r#"{"other":true}"#,
        ),
    ] {
        assert!(!installed(path).unwrap());
        for raw in invalid {
            fs::write(path, raw).unwrap();
            let result = installed(path);
            if raw.contains("opendrive = true") {
                assert!(!result.unwrap());
            } else {
                assert!(result.is_err(), "{raw}");
            }
            assert_eq!(fs::read_to_string(path).unwrap(), raw);
        }
        fs::write(path, valid).unwrap();
        assert!(!installed(path).unwrap());
        edit(path, Some(Uuid::new_v4())).unwrap();
        assert!(installed(path).unwrap());
        edit(path, None).unwrap();
        assert!(!installed(path).unwrap());
    }
}

#[test]
fn config_ownership_requires_exact_read_only_arguments() {
    let account = Uuid::new_v4().to_string();
    for args in [
        json!(["other", "--account", account]),
        json!(["mcp", "--write", account]),
        json!(["mcp", "--account", "bad"]),
        json!(["mcp", "--account", account, "--write"]),
        json!(["mcp"]),
    ] {
        let entry = json!({"command":"opendrive", "args":args});
        assert!(!json_owned(&entry, "opendrive"));
    }
    let doc = "[mcp_servers.opendrive]\ncommand = 'opendrive'\nargs = [42]";
    let doc = doc.parse::<DocumentMut>().unwrap();
    assert!(!toml_owned(&doc[TOML_SERVERS][NAME], "opendrive"));
}

#[test]
fn opencode_status_rejects_invalid_configs_and_preserves_custom_servers() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("opencode.jsonc");
    assert!(!opencode::installed(&path).unwrap());
    for raw in ["[", "[]", r#"{"mcp":false}"#, r#"{"mcp":{"servers":[]}}"#] {
        fs::write(&path, raw).unwrap();
        assert!(opencode::installed(&path).is_err(), "{raw}");
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    for raw in [
        "{}",
        r#"{"mcp":{"timeout":3}}"#,
        r#"{"mcp":{"servers":{"opendrive":{"type":"remote","url":"https://example.test"}}}}"#,
        r#"{"mcp":{"servers":{"opendrive":{"type":"local","command":["other"]}}}}"#,
    ] {
        fs::write(&path, raw).unwrap();
        assert!(!opencode::installed(&path).unwrap());
    }
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(opencode::installed(&path).is_err());
    assert!(opencode::edit(&path, Some(Uuid::new_v4())).is_err());
}

#[test]
fn config_io_errors_do_not_overwrite_blocking_paths() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("blocker");
    fs::write(&file, "unchanged").unwrap();
    assert!(write(&file.join("config.json"), "new", None).is_err());
    assert!(write(&root.path().join("missing"), "new", Some("old")).is_err());
    let directory = root.path().join("config.json");
    fs::create_dir(&directory).unwrap();
    assert!(installed(&directory).is_err());
    assert!(edit(&directory, None).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "unchanged");
}
