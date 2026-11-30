#[path = "support/activity_token.rs"]
mod activity_token;
mod common_auth_helpers;
mod support;

use common_auth_helpers::{
    capturing_endpoints, mock_token_server, poll_until, sample_service_account_json,
    send_oauth_callback,
};
use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_auth::DEFAULT_TOKEN_URI;
use opendrive_core::Settings;
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeAbout, FakeDriveServer};
use serde_json::json;
use std::sync::{Arc, Mutex};
use support::inspector::has_inspector_name;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_previews_text_and_loads_file_and_folder_activity_after_consent() {
    let drive = support::seed_drive(
        &[
            (
                "notes-id",
                "notes.txt",
                "text/plain",
                "root",
                b"Text preview from fake Drive",
            ),
            (
                "folder-id",
                "Projects",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
        ],
        5,
        1024,
    );
    drive.set_activity(
        "notes-id",
        vec![json!({
            "primaryActionDetail": {"edit": {}},
            "timestamp": "2026-11-27T12:05:00Z",
            "targets": [{"driveItem": {"title": "notes.txt"}}]
        })],
    );
    drive.set_activity(
        "folder-id",
        vec![json!({
            "primaryActionDetail": {"move": {}},
            "timestamp": "2026-11-27T12:06:00Z",
            "targets": [{"driveItem": {"title": "Child folder"}}]
        })],
    );
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (token_url, token_server) = mock_token_server(r#"{"access_token":"test-at","refresh_token":"test-rt","scope":"https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/drive.activity.readonly"}"#).await;
    let mut endpoints = capturing_endpoints(
        token_url,
        format!("http://{addr}/drive/v3"),
        format!("http://{addr}/upload/drive/v3"),
        Arc::new(Mutex::new(Vec::new())),
    );
    endpoints.drive_activity_endpoint = Some(format!("http://{addr}/v2/activity:query"));
    let (bridge, _) = Bridge::new(Settings::default());
    let mut app = ControlCenterApp::with_auth_endpoints(bridge, endpoints);
    app.draft.client_id = "test-client".into();
    app.draft.client_secret = "test-secret".into();
    app.apply_action(UiAction::StartBrowserOAuth {
        open_browser: false,
        copy_link: false,
    });
    assert!(!complete_fake_consent(&mut app).contains("drive.activity.readonly"));
    let account = app.state.accounts[0].id;
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "notes.txt");

    let notes = support::eid(&app, account, "notes.txt");
    let folder = support::eid(&app, account, "Projects");
    app.apply_action(UiAction::ExplorerSelectEntry(Some(notes)));
    let details = wait_for_details(&ctx, &mut app, "Text preview from fake Drive");
    assert!(has_inspector_name(&details, "notes.txt"));
    assert!(support::has(&details, "Authorize Drive Activity"));
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    let details = wait_for_details(&ctx, &mut app, "Open Sign-in");
    assert!(support::has(&details, "Copy Sign-in Link"));
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    assert_eq!(
        app.notice.as_ref().unwrap().message,
        "Finish the current sign-in before enabling activity."
    );
    assert!(complete_fake_consent(&mut app).contains("drive.activity.readonly"));
    assert!(app
        .state
        .settings
        .explorer_activity_accounts
        .contains(&account));
    let details = wait_for_details(&ctx, &mut app, "Edited");
    assert!(support::has(&details, "2026-11-27T12:05:00Z"));

    drive.set_activity_delay("notes-id", std::time::Duration::from_secs(30));
    app.apply_action(UiAction::ExplorerRefresh);
    let details = wait_for_details(&ctx, &mut app, "Metadata");
    assert!(has_inspector_name(&details, "notes.txt"));
    assert!(!support::has(&details, "Edited"));
    app.apply_action(UiAction::ExplorerNavigateNode(folder));
    let details = wait_for_details(&ctx, &mut app, "Moved");
    assert!(support::has(&details, "Item: Child folder"));
    assert!(!support::has_sub(&details, "Text preview from fake Drive"));
    app.apply_action(UiAction::ToggleExplorerDetailsPanel);
    assert!(!support::has(
        &details_at_width(&ctx, &mut app),
        "Recent activity"
    ));
    server.abort();
    token_server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_enables_activity_with_the_existing_service_account_key() {
    let email = "activity-bot@example.test";
    let drive = support::seed_drive(
        &[("file-id", "notes.txt", "text/plain", "root", b"notes")],
        0,
        1024,
    );
    drive.set_about(FakeAbout {
        email: email.into(),
        ..Default::default()
    });
    let (addr, server) = FakeDriveServer::start(drive.clone()).await;
    let (token_url, token_server) = activity_token::mock_service_account_token_server().await;
    let opened = Arc::new(Mutex::new(Vec::new()));
    let api_base = format!("http://{addr}/drive/v3");
    let upload_base = format!("http://{addr}/upload/drive/v3");
    let mut endpoints = capturing_endpoints(
        token_url,
        api_base.clone(),
        upload_base.clone(),
        opened.clone(),
    );
    endpoints.drive_activity_endpoint = Some(format!("http://{addr}/v2/activity:query"));
    let (bridge, _) = Bridge::new(Settings::default());
    let account = bridge
        .add_account(
            "Activity bot".into(),
            email.into(),
            "Bot Drive".into(),
            true,
        )
        .unwrap()
        .accounts
        .remove(0);
    bridge.engine().set_drive_client(
        account.id,
        DriveClient::with_base_urls("existing-access".into(), api_base, upload_base),
    );
    let mut app = ControlCenterApp::with_auth_endpoints(bridge.clone(), endpoints);
    app.apply_action(UiAction::OpenExplorer(account.id.to_string()));
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    assert!(app.auth_session.is_none());
    assert!(app
        .notice
        .as_ref()
        .unwrap()
        .message
        .contains("Reconnect the service account"));

    bridge
        .secrets()
        .store_service_account_json(account.id, "malformed test key")
        .unwrap();
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    poll_until(&mut app, |app| app.auth_session.is_none());
    assert!(app
        .notice
        .as_ref()
        .unwrap()
        .message
        .contains("Drive Activity authorization failed"));
    assert!(!app
        .state
        .settings
        .explorer_activity_accounts
        .contains(&account.id));

    let raw_key = sample_service_account_json(DEFAULT_TOKEN_URI);
    bridge
        .secrets()
        .store_service_account_json(account.id, &raw_key)
        .unwrap();
    drive.set_about(FakeAbout {
        email: "different@example.test".into(),
        ..Default::default()
    });
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    poll_until(&mut app, |app| app.auth_session.is_none());
    assert!(app
        .notice
        .as_ref()
        .unwrap()
        .message
        .contains("same connected Google account"));
    assert!(!app
        .state
        .settings
        .explorer_activity_accounts
        .contains(&account.id));

    drive.set_about(FakeAbout {
        email: email.to_ascii_uppercase(),
        ..Default::default()
    });
    app.apply_action(UiAction::AuthorizeExplorerActivity);
    poll_until(&mut app, |app| app.auth_session.is_none());
    assert_eq!(
        app.notice.as_ref().unwrap().message,
        "Drive Activity enabled"
    );
    assert!(app
        .state
        .settings
        .explorer_activity_accounts
        .contains(&account.id));
    assert_eq!(app.state.accounts[0].email, email);
    assert!(app.state.accounts[0].read_only);
    assert!(opened.lock().unwrap().is_empty());
    assert_eq!(
        bridge
            .engine()
            .drive_client_for(account.id)
            .unwrap()
            .access_token(),
        "service-account-activity"
    );
    assert_eq!(
        bridge
            .secrets()
            .load_service_account_json(account.id)
            .unwrap()
            .as_deref(),
        Some(raw_key.as_str())
    );
    assert_eq!(
        bridge.secrets().load_refresh_token(account.id).unwrap(),
        None
    );
    let ctx = egui::Context::default();
    support::wait_entry(&ctx, &mut app, account.id, "notes.txt");
    let notes = support::eid(&app, account.id, "notes.txt");
    app.apply_action(UiAction::ExplorerSelectEntry(Some(notes)));
    let details = wait_for_details(&ctx, &mut app, "No recent activity.");
    assert!(has_inspector_name(&details, "notes.txt"));
    server.abort();
    token_server.abort();
}

fn complete_fake_consent(app: &mut ControlCenterApp) -> String {
    poll_until(app, |app| {
        app.auth_session
            .as_ref()
            .is_some_and(|session| session.auth_url.is_some())
    });
    let url = app.auth_session.as_ref().unwrap().auth_url.clone().unwrap();
    send_oauth_callback(&url);
    poll_until(app, |app| app.auth_session.is_none());
    url
}

fn details_at_width(ctx: &egui::Context, app: &mut ControlCenterApp) -> Vec<String> {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1420.0, 740.0))),
        ..Default::default()
    };
    let mut frame = ctx.run_ui(raw, |ui| app.render_root(ui));
    frame.textures_delta.clear();
    support::collect(&frame.shapes)
}

fn wait_for_details(ctx: &egui::Context, app: &mut ControlCenterApp, target: &str) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let labels = details_at_width(ctx, app);
        if support::has(&labels, target) {
            return labels;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "missing {target}. labels: {labels:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
