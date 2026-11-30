use std::process::Command;

#[test]
fn http_cli_requires_its_token_before_opening_any_local_data() {
    let command = env!("CARGO_BIN_EXE_opendrive");
    let tests = [
        (None, "Set OPENDRIVE_MCP_TOKEN for HTTP"),
        (Some("short"), "32 visible ASCII characters"),
        (
            Some("abcdefghijklmnopqrstuvwxyz012345 unsafe"),
            "32 visible ASCII characters",
        ),
    ];
    for (token, expected) in tests {
        let mut process = Command::new(command);
        process.args(["mcp", "--http", "0"]);
        if let Some(token) = token {
            process.env("OPENDRIVE_MCP_TOKEN", token);
        } else {
            process.env_remove("OPENDRIVE_MCP_TOKEN");
        }
        let result = process.output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!stderr.contains("listening"));
        if let Some(token) = token {
            assert!(!stderr.contains(token));
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn valid_http_startup_rejects_missing_accounts_and_releases_failed_store_locks() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_opendrive"))
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env("XDG_DATA_HOME", &data)
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("OPENDRIVE_MCP_TOKEN", "abcdefghijklmnopqrstuvwxyz012345")
            .args(["mcp", "--http", &port])
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        String::from_utf8(result.stderr).unwrap()
    };

    std::fs::write(&data, b"blocker").unwrap();
    assert!(!run(&[]).contains("listening"));
    assert_eq!(std::fs::read(&data).unwrap(), b"blocker");
    std::fs::remove_file(&data).unwrap();
    let missing = "12345678-1234-1234-1234-123456789abc";
    let stderr = run(&["--account", missing]);
    assert!(stderr.contains("Account unavailable"), "{stderr}");
    let stderr = run(&[]);
    assert!(stderr.contains("Address already in use"), "{stderr}");
    // A failed start must release the exclusive profile lock.
    let stderr = run(&[]);
    assert!(stderr.contains("Address already in use"), "{stderr}");
}
