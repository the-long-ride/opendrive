use std::fs;
use std::process::{Command, Output};

#[test]
fn antigravity_variants_share_one_global_registration() {
    let home = tempfile::tempdir().unwrap();
    let launcher_dir = home.path().join("bin");
    fs::create_dir(&launcher_dir).unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("APPDATA", home.path().join("AppData/Roaming"))
            .env_remove("PI_CODING_AGENT_DIR")
            .env_remove("DSH_HOME")
            .env("CODEX_HOME", home.path().join("codex"))
            .env("CLAUDE_CONFIG_DIR", home.path().join("claude"))
            .env("PATH", &launcher_dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let gemini = home.path().join(".gemini");
    fs::create_dir(&gemini).unwrap();
    let old_settings = gemini.join("settings.json");
    fs::write(&old_settings, r#"{"keep":true}"#).unwrap();
    let detected = |state: bool| {
        run(&["agents", "list"]).contains(&format!("Antigravity (antigravity)  detected={state}"))
    };
    assert!(detected(false));
    for variant in ["antigravity", "agy", "antigravity-cli", "antigravity-ide"] {
        let binary = launcher_dir.join(if cfg!(windows) {
            format!("{variant}.exe")
        } else {
            variant.into()
        });
        fs::write(&binary, "fixture marker").unwrap();
        assert!(detected(true));
        fs::remove_file(binary).unwrap();
    }
    let profile = gemini.join("antigravity-ide");
    fs::create_dir(&profile).unwrap();
    assert!(detected(true));

    let account = "0900bd87-bab2-4354-86d5-36b5a3032935";
    let shared = gemini.join("config");
    let mcp = shared.join("mcp_config.json");
    let skill = shared.join("skills/opendrive/SKILL.md");
    fs::create_dir(&shared).unwrap();
    fs::write(&mcp, r#"{"mcpServers":{"existing":{"command":"other"}}}"#).unwrap();
    run(&[
        "agents",
        "install-mcp",
        "antigravity-cli",
        "--account",
        account,
    ]);
    run(&["agents", "install-skill", "antigravity-ide"]);
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&mcp).unwrap()).unwrap();
    assert_eq!(
        config["mcpServers"]["opendrive"]["args"],
        serde_json::json!(["mcp", "--account", account])
    );
    assert!(fs::read_to_string(&skill)
        .unwrap()
        .contains("name: opendrive"));
    assert!(run(&["agents", "list"])
        .contains("Antigravity (antigravity)  detected=true  mcp=true  skill=true"));
    run(&["agents", "uninstall-mcp", "agy"]);
    assert!(skill.is_file());
    run(&["agents", "uninstall-skill", "antigravity"]);
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&mcp).unwrap()).unwrap();
    assert_eq!(
        config,
        serde_json::json!({"mcpServers":{"existing":{"command":"other"}}})
    );
    assert!(!skill.exists());
    assert_eq!(
        fs::read_to_string(&old_settings).unwrap(),
        r#"{"keep":true}"#
    );
}

#[cfg(windows)]
#[test]
fn bulk_agent_removal_surfaces_profile_errors_and_retries() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let home = tempfile::tempdir().unwrap();
    let codex = home.path().join("codex");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("APPDATA", home.path().join("AppData/Roaming"))
            .env_remove("PI_CODING_AGENT_DIR")
            .env_remove("DSH_HOME")
            .env("CODEX_HOME", &codex)
            .env("CLAUDE_CONFIG_DIR", home.path().join("claude"))
            .env_remove("PATH")
            .args(args)
            .output()
            .unwrap()
    };
    let remove = ["agents", "uninstall-skill", "all"];
    let skill = codex.join("skills/opendrive/SKILL.md");
    fs::create_dir_all(&skill).unwrap();
    assert!(String::from_utf8_lossy(&run(&["agents", "list"]).stderr).contains("SKILL.md"));
    let unreadable = run(&remove);
    assert!(!unreadable.status.success());
    assert!(String::from_utf8_lossy(&unreadable.stderr).contains("Read"));
    let account = "0900bd87-bab2-4354-86d5-36b5a3032935";
    assert!(
        run(&["agents", "install-mcp", "codex", "--account", account])
            .status
            .success()
    );
    assert!(run(&["agents", "uninstall-mcp", "all"]).status.success());
    fs::remove_dir(&skill).unwrap();
    assert!(run(&["agents", "install-skill", "codex"]).status.success());
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&skill)
        .unwrap();
    let locked = run(&remove);
    assert!(!locked.status.success());
    assert!(String::from_utf8_lossy(&locked.stderr).contains("Remove"));
    assert!(skill.is_file());
    drop(handle);
    assert!(run(&remove).status.success());
    assert!(!skill.exists());
}

#[test]
fn agents_commands_register_read_only_mcp_and_manage_the_skill_independently() {
    let home = std::env::temp_dir().join(format!("od-agents-{}", uuid::Uuid::new_v4()));
    let codex = home.join("custom-codex");
    fs::create_dir_all(&codex).unwrap();
    let config = codex.join("config.toml");
    let original = "# user comment\nmodel = \"gpt-5\"\n[mcp_servers.other]\ncommand = \"other\"\n";
    fs::write(&config, original).unwrap();
    let run = |args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("APPDATA", home.join("AppData/Roaming"))
            .env_remove("PI_CODING_AGENT_DIR")
            .env_remove("DSH_HOME")
            .env("CODEX_HOME", &codex)
            .args(args)
            .output()
            .unwrap()
    };
    let ok = |args: &[&str]| {
        let output = run(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let account = "0900bd87-bab2-4354-86d5-36b5a3032935";
    let invalid = run(&["agents", "install-mcp", "codex"]);
    assert!(!invalid.status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    ok(&["agents", "install-mcp", "codex", "--account", account]);
    let installed = fs::read_to_string(&config).unwrap();
    assert!(installed.contains("# user comment"));
    assert!(installed.contains("[mcp_servers.other]"));
    assert!(installed.contains("[mcp_servers.opendrive]"));
    assert!(installed.contains(account));
    assert!(!installed.contains("--write"));
    ok(&["agents", "install-skill", "codex"]);
    let skill = codex.join("skills/opendrive/SKILL.md");
    assert!(fs::read_to_string(&skill)
        .unwrap()
        .contains("name: opendrive"));
    assert!(ok(&["agents", "list"]).contains("codex"));
    ok(&["agents", "uninstall-mcp", "codex"]);
    assert!(skill.is_file());
    assert_eq!(fs::read_to_string(&config).unwrap().trim(), original.trim());
    ok(&["agents", "uninstall-skill", "codex"]);
    assert!(!skill.exists());
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn json_agent_config_preserves_other_entries_and_custom_integrations() {
    let home = tempfile::tempdir().unwrap();
    let cursor = home.path().join(".cursor");
    let claude = home.path().join("custom-claude");
    fs::create_dir(&cursor).unwrap();
    let config = cursor.join("mcp.json");
    fs::write(
        &config,
        r#"{"otherSetting":false,"mcpServers":{"other":{"command":"other"}}}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("APPDATA", home.path().join("AppData/Roaming"))
            .env_remove("PI_CODING_AGENT_DIR")
            .env_remove("DSH_HOME")
            .env("CLAUDE_CONFIG_DIR", &claude)
            .env("CODEX_HOME", home.path().join("isolated-codex"))
            .env_remove("PATH")
            .args(args)
            .output()
            .unwrap()
    };
    let account = "0900bd87-bab2-4354-86d5-36b5a3032935";
    let install = ["agents", "install-mcp", "all", "--account", account];
    assert!(!run(&["agents", "install-skill", "unknown"])
        .status
        .success());
    assert!(
        !run(&["agents", "install-mcp", "cursor", "--account", "bad"])
            .status
            .success()
    );
    assert!(run(&["agents", "uninstall-mcp", "claude"]).status.success());
    assert!(run(&install).status.success());
    let contents = fs::read_to_string(&config).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&contents).unwrap();
    assert_eq!(json["otherSetting"], false);
    assert_eq!(json["mcpServers"]["other"]["command"], "other");
    assert_eq!(
        json["mcpServers"]["opendrive"]["args"],
        serde_json::json!(["mcp", "--account", account])
    );
    assert!(run(&install).status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), contents);
    assert!(!claude.exists(), "undetected clients are skipped");
    assert!(run(&["agents", "install-skill", "all"]).status.success());
    let skill = cursor.join("skills/opendrive/SKILL.md");
    fs::write(&skill, "custom skill").unwrap();
    assert!(!run(&["agents", "uninstall-skill", "cursor"])
        .status
        .success());
    assert!(!run(&["agents", "install-skill", "cursor"]).status.success());
    assert_eq!(fs::read_to_string(&skill).unwrap(), "custom skill");
    assert!(run(&["agents", "install-skill", "claude"]).status.success());
    let claude_skill = claude.join("skills/opendrive/SKILL.md");
    assert!(claude_skill.is_file());
    assert!(run(&["agents", "uninstall-skill", "all"]).status.success());
    assert!(!claude_skill.exists());
    assert!(skill.is_file(), "bulk removal preserves modified skills");
    json["mcpServers"]["opendrive"]["env"] = serde_json::json!({"custom": "value"});
    let custom = json.to_string();
    fs::write(&config, &custom).unwrap();
    assert!(!run(&install).status.success());
    assert!(!run(&["agents", "uninstall-mcp", "cursor"]).status.success());
    assert!(
        !run(&["agents", "install-mcp", "cursor", "--account", account])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), custom);
    let mut other_copy: serde_json::Value = serde_json::from_str(&contents).unwrap();
    other_copy["mcpServers"]["opendrive"]["command"] = serde_json::json!("portable/opendrive.exe");
    let other_copy = other_copy.to_string();
    fs::write(&config, &other_copy).unwrap();
    assert!(run(&["agents", "uninstall-mcp", "all"]).status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), other_copy);
    fs::write(&config, contents).unwrap();
    assert!(run(&["agents", "uninstall-mcp", "all"]).status.success());
    let after: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    assert!(after["mcpServers"].get("opendrive").is_none());
    assert_eq!(after["mcpServers"]["other"]["command"], "other");
    fs::write(&config, "{broken json").unwrap();
    assert!(run(&["agents", "list"]).status.success());
    let broken = run(&["agents", "uninstall-mcp", "all"]);
    assert!(!broken.status.success());
    assert!(String::from_utf8_lossy(&broken.stderr).contains("Invalid JSON configuration"));
    assert!(run(&["agents", "uninstall-skill", "all"]).status.success());
    assert!(
        !run(&["agents", "install-mcp", "cursor", "--account", account])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), "{broken json");
}
