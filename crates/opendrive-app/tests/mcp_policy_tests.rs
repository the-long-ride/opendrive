use opendrive_app::runtime::ui::build_bridge_in_dirs;
use opendrive_app::runtime::{bridge::Bridge, mcp::SessionGrant};
use opendrive_core::{load_accounts, save_accounts, save_settings, AppController, Settings};
use uuid::Uuid;

#[test]
fn mcp_writes_require_both_a_session_grant_and_account_preference() {
    let (bridge, _) = Bridge::new(Settings::default());
    let account = bridge
        .add_account("A".into(), "a@example.test".into(), "A".into(), false)
        .unwrap()
        .accounts[0]
        .id;
    let read = SessionGrant::new(Some(account), false).unwrap();
    assert!(read.authorize(&bridge, account, false).is_ok());
    assert!(read.authorize(&bridge, account, true).is_err());
    assert!(read.authorize(&bridge, Uuid::new_v4(), false).is_err());
    assert!(SessionGrant::new(None, true).is_err());
    let write = SessionGrant::new(Some(account), true).unwrap();
    assert!(write.authorize(&bridge, account, true).is_err());
    bridge.set_mcp_writes(account, true).unwrap();
    assert!(write.authorize(&bridge, account, true).is_ok());
    assert!(read.authorize(&bridge, account, true).is_err());
    bridge
        .account_action("toggle_readonly", Some(&account.to_string()))
        .unwrap();
    assert!(write.authorize(&bridge, account, true).is_err());
    assert!(write.authorize(&bridge, account, false).is_ok());
    bridge.set_mcp_writes(account, false).unwrap();
    assert!(bridge.set_mcp_writes(account, true).is_err());
    assert!(bridge
        .state_snapshot()
        .settings
        .mcp_write_accounts
        .is_empty());
    bridge
        .account_action("toggle_readonly", Some(&account.to_string()))
        .unwrap();
    bridge
        .account_action("pause", Some(&account.to_string()))
        .unwrap();
    assert_eq!(
        bridge.set_mcp_writes(account, true).unwrap_err(),
        "account is paused"
    );
    bridge.set_mcp_writes(account, false).unwrap();
}

#[test]
fn persisted_mcp_sessions_fail_closed_when_account_or_permissions_are_unavailable() {
    let config = std::env::temp_dir().join(format!("od-mcp-policy-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&config).unwrap();
    let bridge = build_bridge_in_dirs(
        AppController::new(Settings::default()),
        Some(config.clone()),
        None,
    )
    .unwrap();
    let entry = bridge
        .add_account(
            "Example".into(),
            "acct@example.test".into(),
            "Example".into(),
            false,
        )
        .unwrap()
        .accounts
        .remove(0);
    let account = entry.id;
    bridge.set_mcp_writes(account, true).unwrap();
    let grant = SessionGrant::new(Some(account), true).unwrap();
    assert!(grant.authorize(&bridge, account, true).is_ok());

    std::fs::write(config.join("settings.json"), b"not valid JSON").unwrap();
    assert!(grant.authorize(&bridge, account, false).is_ok());
    assert_eq!(
        grant.authorize(&bridge, account, true),
        Err("MCP preferences unavailable")
    );

    save_accounts(&config, &[]).unwrap();
    assert_eq!(
        grant.authorize(&bridge, account, false),
        Err("Account unavailable")
    );
    save_accounts(&config, &[entry]).unwrap();
    bridge
        .account_action("pause", Some(&account.to_string()))
        .unwrap();
    assert_eq!(
        grant.authorize(&bridge, account, false),
        Err("Account changed or disabled; restart this MCP session")
    );

    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn writable_preferences_are_independent_even_when_both_accounts_are_enabled() {
    let (bridge, _) = Bridge::new(Settings::default());
    let first = bridge
        .add_account(
            "First".into(),
            "first@example.test".into(),
            "First".into(),
            false,
        )
        .unwrap()
        .accounts[0]
        .id;
    let second = bridge
        .add_account(
            "Second".into(),
            "second@example.test".into(),
            "Second".into(),
            false,
        )
        .unwrap()
        .accounts
        .into_iter()
        .find(|account| account.id != first)
        .unwrap()
        .id;
    bridge.set_mcp_writes(first, true).unwrap();
    bridge.set_mcp_writes(second, true).unwrap();
    let first_grant = SessionGrant::new(Some(first), true).unwrap();
    let second_grant = SessionGrant::new(Some(second), true).unwrap();
    assert!(first_grant.authorize(&bridge, first, true).is_ok());
    assert_eq!(
        first_grant.authorize(&bridge, second, true),
        Err("Account outside this MCP session")
    );
    assert_eq!(
        second_grant.authorize(&bridge, first, false),
        Err("Account outside this MCP session")
    );
    bridge.set_mcp_writes(first, false).unwrap();
    assert!(first_grant.authorize(&bridge, first, true).is_err());
    assert!(second_grant.authorize(&bridge, second, true).is_ok());
}

#[test]
fn persisted_account_must_match_the_running_account_and_allow_writes() {
    let config = std::env::temp_dir().join(format!("od-mcp-identity-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&config).unwrap();
    let bridge = build_bridge_in_dirs(
        AppController::new(Settings::default()),
        Some(config.clone()),
        None,
    )
    .unwrap();
    let account = bridge
        .add_account(
            "Fixed".into(),
            "original@example.test".into(),
            "Fixed".into(),
            false,
        )
        .unwrap()
        .accounts[0]
        .id;
    bridge.set_mcp_writes(account, true).unwrap();
    let grant = SessionGrant::new(Some(account), true).unwrap();
    let original = load_accounts(&config).unwrap();
    assert!(grant.authorize(&bridge, account, true).is_ok());

    let mut renamed = original.clone();
    renamed[0].email = "replacement@example.test".into();
    let mut rotated = original.clone();
    rotated[0].credential_set_id = Uuid::new_v4();
    let mut disabled = original.clone();
    disabled[0].enabled = false;
    for accounts in [renamed, rotated, disabled] {
        save_accounts(&config, &accounts).unwrap();
        assert_eq!(
            grant.authorize(&bridge, account, false),
            Err("Account changed or disabled; restart this MCP session")
        );
        assert!(grant.authorize(&bridge, account, true).is_err());
    }
    let mut read_only = original.clone();
    read_only[0].read_only = true;
    save_accounts(&config, &read_only).unwrap();
    assert!(grant.authorize(&bridge, account, false).is_ok());
    assert_eq!(
        grant.authorize(&bridge, account, true),
        Err("MCP writes are disabled for this account")
    );

    save_accounts(&config, &original).unwrap();
    save_settings(&config, &Settings::default()).unwrap();
    assert!(grant.authorize(&bridge, account, false).is_ok());
    assert_eq!(
        grant.authorize(&bridge, account, true),
        Err("MCP writes are disabled for this account")
    );
    drop(bridge);
    std::fs::remove_dir_all(config).unwrap();
}
