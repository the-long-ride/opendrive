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
