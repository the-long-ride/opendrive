use std::{fs, path::PathBuf, process::Command};

const ACCOUNT: &str = "0900bd87-bab2-4354-86d5-36b5a3032935";

struct Profile(tempfile::TempDir);

impl Profile {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn command(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", self.0.path())
            .env("USERPROFILE", self.0.path())
            .env("APPDATA", self.path("AppData/Roaming"))
            .env("PI_CODING_AGENT_DIR", self.path("pi"))
            .env("DSH_HOME", self.path("harness"))
            .env_remove("PATH")
            .args(["agents"])
            .args(args)
            .output()
            .unwrap()
    }

    fn run(&self, args: &[&str]) -> String {
        let out = self.command(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

#[test]
fn devin_uses_its_current_profile_and_cleans_legacy_managed_files() {
    let profile = Profile::new();
    let legacy = profile.path(".codeium/windsurf");
    let current = profile.path(if cfg!(windows) {
        "AppData/Roaming/Devin"
    } else {
        ".config/devin"
    });
    fs::create_dir_all(&legacy).unwrap();
    profile.run(&["install-mcp", "windsurf", "--account", ACCOUNT]);
    profile.run(&["install-skill", "windsurf"]);
    let legacy_config = legacy.join("mcp_config.json");
    let current_config = current.join("mcp_config.json");
    let current_skill = current.join("skills/opendrive/SKILL.md");
    assert!(!legacy_config.exists());
    assert!(fs::read_to_string(&current_config)
        .unwrap()
        .contains(ACCOUNT));
    fs::copy(&current_config, &legacy_config).unwrap();
    let legacy_skill = legacy.join("skills/opendrive/SKILL.md");
    fs::create_dir_all(legacy_skill.parent().unwrap()).unwrap();
    fs::copy(&current_skill, &legacy_skill).unwrap();
    assert!(profile
        .run(&["list"])
        .contains("Devin (devin)  detected=true  mcp=true  skill=true"));
    profile.run(&["uninstall-mcp", "devin"]);
    profile.run(&["uninstall-skill", "devin"]);
    for (root, config) in [(legacy, legacy_config), (current, current_config)] {
        assert!(!fs::read_to_string(config).unwrap().contains(ACCOUNT));
        assert!(!root.join("skills/opendrive/SKILL.md").exists());
    }
}

#[test]
fn opencode_preserves_jsonc_comments_and_existing_server_layout() {
    let profile = Profile::new();
    let config = profile.path(".config/opencode/opencode.jsonc");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    for (original, pointer) in [
        (
            r#"{"mcp": {"other": {"type":"local","command":["keep"]}}}"#,
            "/mcp/opendrive",
        ),
        (
            r#"{"mcp": {"servers": {"other": {"type":"local","command":["keep"]}}}}"#,
            "/mcp/servers/opendrive",
        ),
        (
            r#"{"mcp": {"timeout": {"startup": 45000}}, "other": true}"#,
            "/mcp/servers/opendrive",
        ),
    ] {
        fs::write(&config, format!("// keep this comment\n{original}")).unwrap();
        profile.run(&["install-mcp", "opencode", "--account", ACCOUNT]);
        let updated = fs::read_to_string(&config).unwrap();
        assert!(updated.starts_with("// keep this comment\n"));
        let updated: serde_json::Value =
            jsonc_parser::parse_to_serde_value(&updated, &Default::default()).unwrap();
        let installed = updated.pointer(pointer).unwrap();
        assert_eq!(installed["type"], "local");
        assert_eq!(installed["command"][3], ACCOUNT);
        assert!(profile
            .run(&["list"])
            .contains("OpenCode (opencode)  detected=true  mcp=true"));
        profile.run(&["uninstall-mcp", "opencode"]);
        let cleaned = fs::read_to_string(&config).unwrap();
        assert!(cleaned.contains("keep this comment") && cleaned.contains("other"));
        assert!(!cleaned.contains(ACCOUNT));
    }
}

#[test]
fn opencode_replaces_only_its_registration_and_preserves_the_bom() {
    let profile = Profile::new();
    let config = profile.path(".config/opencode/opencode.jsonc");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let untouched = "\u{feff}// keep\n{\"mcp\": {\"other\": {\"enabled\": false}}}";
    fs::write(&config, untouched).unwrap();
    profile.run(&["uninstall-mcp", "opencode"]);
    assert_eq!(fs::read_to_string(&config).unwrap(), untouched);

    profile.run(&["install-mcp", "opencode", "--account", ACCOUNT]);
    let replacement = "11111111-2222-3333-4444-555555555555";
    profile.run(&["install-mcp", "opencode", "--account", replacement]);
    let updated = fs::read_to_string(&config).unwrap();
    assert!(updated.starts_with("\u{feff}// keep"));
    let decoded: serde_json::Value = jsonc_parser::parse_to_serde_value(
        updated.trim_start_matches('\u{feff}'),
        &Default::default(),
    )
    .unwrap();
    assert_eq!(decoded["mcp"]["other"]["enabled"], false);
    assert_eq!(decoded["mcp"]["opendrive"]["command"][3], replacement);

    let custom = r#"{"mcp":{"opendrive":{"type":"local","command":["custom.exe"]}}}"#;
    fs::write(&config, custom).unwrap();
    assert!(!profile
        .command(&["uninstall-mcp", "opencode"])
        .status
        .success());
    assert_eq!(fs::read_to_string(&config).unwrap(), custom);
    for invalid in ["[]", r#"{"mcp":false}"#, r#"{"mcp":{"servers":[]}}"#] {
        fs::write(&config, invalid).unwrap();
        let result = profile.command(&["install-mcp", "opencode", "--account", ACCOUNT]);
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(&config).unwrap(), invalid);
    }
}

#[test]
fn pi_and_deepseek_harness_use_their_configured_profile_roots() {
    let profile = Profile::new();
    fs::create_dir_all(profile.path("pi")).unwrap();
    fs::create_dir_all(profile.path("harness")).unwrap();
    profile.run(&["install-mcp", "all", "--account", ACCOUNT]);
    profile.run(&["install-skill", "all"]);
    let list = profile.run(&["list"]);
    assert!(list.contains("Pi (pi)  detected=true  mcp=true  skill=true"));
    assert!(
        list.contains("DeepSeek Harness (deepseek-harness)  detected=true  mcp=false  skill=true")
    );
    assert!(fs::read_to_string(profile.path("pi/mcp.json"))
        .unwrap()
        .contains(ACCOUNT));
    assert!(!profile
        .command(&["install-mcp", "dsh", "--account", ACCOUNT])
        .status
        .success());
    profile.run(&["uninstall-skill", "dsh"]);
    assert!(!profile.path("harness/skills/opendrive/SKILL.md").exists());
    assert!(profile.path("pi/skills/opendrive/SKILL.md").is_file());
}
