//! Real HTTP refresh boundary and idle Egui relogin prompt regressions.
mod common_auth_helpers;

use common_auth_helpers::{capturing_endpoints, run_frame};
use eframe::egui;
use opendrive_app::desktop::ControlCenterApp;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::mount_manager::MountManager;
use opendrive_core::{Account, AccountStatus, CredentialSet, Settings};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

async fn endpoint(
    responses: impl Fn() -> (u16, &'static str) + Send + 'static,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.read(&mut [0u8; 4096]).await;
            let (status, body) = responses();
            let _ = socket.write_all(format!(
                "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ).as_bytes()).await;
        }
    });
    (format!("http://{addr}"), task)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expired_credentials_wake_idle_ui_and_prompt_without_opening_browser() {
    let responses = Arc::new(Mutex::new(VecDeque::from([
        (200, r#"{"access_token":"test-access","expires_in":3600}"#),
        (
            400,
            r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
        ),
    ])));
    let (token, token_task) = endpoint({
        let values = Arc::clone(&responses);
        move || {
            values
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or((400, r#"{"error":"invalid_grant"}"#))
        }
    })
    .await;
    let drive_status = Arc::new(AtomicU16::new(200));
    let (drive, drive_task) = endpoint({
        let status = Arc::clone(&drive_status);
        move || {
            (
                status.load(Ordering::Relaxed),
                r#"{"files":[],"drives":[]}"#,
            )
        }
    })
    .await;
    let root = tempfile::tempdir().unwrap();
    let (bridge, _) = Bridge::new(Settings {
        virtual_drive_enabled: false,
        check_updates: false,
        ..Default::default()
    });
    let bridge = bridge
        .with_data_dir(root.path().to_path_buf())
        .with_mount_manager(Arc::new(
            MountManager::new_null()
                .with_mount_root(root.path().join("mounted"))
                .with_token_url(token.clone())
                .with_drive_urls(drive.clone(), drive.clone()),
        ));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let endpoints = capturing_endpoints(token, drive.clone(), drive, Arc::clone(&opened));
    // Create the desktop window before attaching the fixture account so the
    // initializer cannot start a concurrent mount job or incidental repaint.
    let mut app = ControlCenterApp::with_auth_endpoints(bridge.clone(), endpoints);
    let account = seed(&bridge);
    app.state = bridge.state_snapshot();
    let (tx, rx) = mpsc::channel();
    let ctx = egui::Context::default();
    // The OS scheduling callback can combine requests when a frame is
    // already scheduled. Observe the immediate request itself.
    ctx.set_repaint_observer(move |request| {
        if request.delay.is_zero() {
            let _ = tx.send(());
        }
    });
    run_frame(&ctx, &mut app, Vec::new());
    while rx.try_recv().is_ok() {}
    let status = bridge.explorer_list(account, None, true);
    assert!(status.is_ok(), "{status:?}");
    drive_status.store(403, Ordering::Relaxed);
    assert!(bridge.explorer_list(account, None, true).is_err());
    assert_eq!(
        bridge.state_snapshot().accounts[0].status,
        AccountStatus::Connected
    );
    drive_status.store(401, Ordering::Relaxed);
    assert!(bridge.explorer_list(account, None, true).is_err());
    assert_eq!(
        bridge.state_snapshot().accounts[0].status,
        AccountStatus::NeedsReauth
    );
    assert!(
        rx.try_recv().is_ok(),
        "the confirmed expiration must wake an idle desktop"
    );
    run_frame(&ctx, &mut app, Vec::new());
    assert!(app.drawer_open);
    assert_eq!(app.reauth_account_id, Some(account));
    assert!(app.auth_session.is_none());
    assert!(opened.lock().unwrap().is_empty());
    assert_eq!(
        bridge
            .secrets()
            .load_refresh_token(account)
            .unwrap()
            .as_deref(),
        Some("test-refresh")
    );
    token_task.abort();
    drive_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn transient_refresh_failure_does_not_mark_the_account_expired_or_prompt() {
    assert_mount_refresh_outcome(503, AccountStatus::Connected).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn token_endpoint_access_denial_does_not_mark_the_account_expired_or_prompt() {
    assert_mount_refresh_outcome(403, AccountStatus::Connected).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mounting_with_a_revoked_refresh_token_marks_the_account_expired_and_prompts() {
    assert_mount_refresh_outcome(400, AccountStatus::NeedsReauth).await;
}

async fn assert_mount_refresh_outcome(status: u16, expected: AccountStatus) {
    // The identical response body must only become a relogin when the actual
    // token response is eligible to report revocation, not for 403 or 5xx.
    let requests = Arc::new(AtomicUsize::new(0));
    let (token, token_task) = endpoint({
        let requests = Arc::clone(&requests);
        move || {
            requests.fetch_add(1, Ordering::Relaxed);
            (status, r#"{"error":"invalid_grant"}"#)
        }
    })
    .await;
    let root = tempfile::tempdir().unwrap();
    let (bridge, _) = Bridge::new(Settings {
        virtual_drive_enabled: false,
        check_updates: false,
        ..Default::default()
    });
    let bridge = bridge
        .with_data_dir(root.path().to_path_buf())
        .with_mount_manager(Arc::new(
            MountManager::new_null()
                .with_mount_root(root.path().join("mounted"))
                .with_token_url(token),
        ));
    let mut app = ControlCenterApp::new(bridge.clone());
    let account = seed(&bridge);
    app.state = bridge.state_snapshot();
    let bg = bridge.clone();
    let attempted_mount = tokio::task::spawn_blocking(move || {
        bg.mounts()
            .sync_now(&bg.controller_handle(), bg.engine(), bg.secrets())
    });
    let reason = attempted_mount.await.unwrap().unwrap_err();
    assert_eq!(requests.load(Ordering::Relaxed), 1, "{reason}");
    let expired = expected == AccountStatus::NeedsReauth;
    let expected_reason = if expired {
        "Google Drive sign-in expired"
    } else {
        "Could not refresh Google Drive access"
    };
    assert!(reason.contains(expected_reason), "{reason}");
    assert!(!bridge.mounts().is_account_mounted(account));
    assert_eq!(bridge.state_snapshot().accounts[0].status, expected);
    assert_eq!(
        bridge
            .secrets()
            .load_refresh_token(account)
            .unwrap()
            .as_deref(),
        Some("test-refresh")
    );
    run_frame(&egui::Context::default(), &mut app, Vec::new());
    assert_eq!(app.drawer_open, expired);
    assert_eq!(app.reauth_account_id, expired.then_some(account));
    assert!(app.auth_session.is_none());
    token_task.abort();
}

fn seed(bridge: &Bridge) -> Uuid {
    let (account, cred) = (Uuid::new_v4(), Uuid::new_v4());
    let handle = bridge.controller_handle();
    let mut ctrl = handle.lock().unwrap();
    ctrl.accounts.add_credential(CredentialSet {
        id: cred,
        label: "Test".into(),
        client_id: "test-client".into(),
    });
    ctrl.accounts.add_account(Account {
        id: account,
        nickname: "Test".into(),
        email: "test@example.com".into(),
        credential_set_id: cred,
        folder_name: "Test".into(),
        read_only: false,
        enabled: true,
        status: AccountStatus::Connected,
        storage_used: 0,
        storage_quota: 0,
        avatar_url: None,
    });
    bridge
        .secrets()
        .store_refresh_token(account, "test-refresh")
        .unwrap();
    bridge
        .secrets()
        .store_client_secret(cred, "test-secret")
        .unwrap();
    account
}
