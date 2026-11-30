//! Validate incomplete CLI invocations without opening a user's local profile.

use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::cli::{dispatch, dispatch_bridge};
use opendrive_core::Settings;

#[test]
fn every_required_position_is_checked_before_command_execution() {
    let (bridge, _) = Bridge::new(Settings::default());
    for (cmd, count) in [
        ("explore", 1),
        ("sync-down", 2),
        ("sync-up", 2),
        ("sync-clear", 2),
        ("open-item", 2),
        ("stream", 2),
        ("rename", 3),
        ("rm", 2),
        ("delete", 2),
        ("cp", 2),
        ("copy", 2),
        ("mv", 3),
        ("move", 3),
    ] {
        for supplied in 0..count {
            let args = ["account", "file", "destination"];
            let args = args[..supplied].iter().map(|s| (*s).to_string());
            let error = dispatch_bridge(cmd, args, &bridge).unwrap_err();
            assert!(error.to_string().contains("usage:"), "{cmd}: {error}");
        }
    }
    for (cmd, flag) in [("open-item", "--dry-run"), ("stream", "--probe")] {
        let args = [flag, "account"].into_iter().map(str::to_owned);
        let error = dispatch_bridge(cmd, args, &bridge).unwrap_err();
        assert!(error.to_string().contains("usage:"), "{cmd}: {error}");
    }
}

#[test]
fn top_level_agent_and_mcp_dispatch_reject_invalid_requests() {
    let cases: &[(&str, &[&str])] = &[
        ("agents", &[]),
        ("agents", &["install-mcp", "x", "--account", "bad"]),
        ("agents", &["install-skill", "unknown-agent"]),
        ("mcp", &["--account"]),
        ("mcp", &["--desktop"]),
        ("mcp", &["--http", "invalid"]),
    ];
    for (cmd, args) in cases {
        let result = dispatch(cmd, args.iter().map(|s| (*s).to_owned()));
        assert!(result.is_err(), "{cmd}: {args:?}");
    }
}
