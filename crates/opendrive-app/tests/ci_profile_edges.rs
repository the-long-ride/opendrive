//! A failed profile startup must not open a native window or touch a real profile.

#![cfg(target_os = "linux")]

use opendrive_app::runtime::cli::dispatch;
use std::fs;

#[test]
fn persistent_cli_commands_and_desktop_mcp_reject_blocked_storage() {
    // This integration test has its own process; no other test shares the environment.
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let config = root.path().join("config");
    let cache = root.path().join("cache");
    std::env::set_var("HOME", root.path());
    std::env::set_var("XDG_CONFIG_HOME", &config);
    std::env::set_var("XDG_DATA_HOME", &data);
    std::env::set_var("XDG_CACHE_HOME", &cache);
    std::env::set_var("OPENDRIVE_MCP_TOKEN", "abcdefghijklmnopqrstuvwxyz012345");
    fs::write(&data, b"blocker").unwrap();

    let commands = [
        "explore",
        "sync-down",
        "sync-up",
        "sync-clear",
        "open-item",
        "stream",
    ];
    for cmd in commands {
        let result = dispatch(cmd, std::iter::empty());
        assert!(result.is_err(), "{cmd}");
    }
    let plain = ["--http", "0"];
    let desktop = ["--http", "0", "--desktop"];
    for args in [plain.as_slice(), desktop.as_slice()] {
        let result = dispatch("mcp", args.iter().map(|s| (*s).to_owned()));
        assert!(result.is_err(), "{args:?}");
    }
    assert_eq!(fs::read(&data).unwrap(), b"blocker");
    std::env::set_var("TMPDIR", &data);
    let result = dispatch("--self-check", std::iter::empty());
    assert!(result.is_err());
}
