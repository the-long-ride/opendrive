#[path = "explorer_collaboration_edge/clipboard.rs"]
mod clipboard;
mod common_auth_helpers;
#[path = "explorer_collaboration_edge/invitations.rs"]
mod invitations;
#[path = "explorer_collaboration_edge/owners.rs"]
mod owners;
#[path = "explorer_collaboration_edge/requests.rs"]
mod requests;
mod support;

use axum::http::{header, StatusCode, Uri};
use axum::routing::get;
use axum::Router;
use common_auth_helpers::{has_copy_text, run_frame};
use eframe::egui;
use opendrive_app::desktop::explorer::{collaboration::CollaborationAction, ExplorerViewMode};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::explorer_collaboration::InviteRecipients;
use opendrive_core::Settings;
use opendrive_drive::{DriveClient, ShareRole};
use opendrive_fake_drive::{FakeDrive, FakeDriveServer};
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{
    add_acct, click_at, eid, has, has_sub, seed_drive, send_frame, text_pos, texts, wait_entry,
    wait_until,
};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use uuid::Uuid;

async fn open_notes(drive: Arc<FakeDrive>) -> (Bridge, ControlCenterApp, egui::Context, Uuid) {
    let (addr, _) = FakeDriveServer::start(drive).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let account = add_acct(&bridge, &engine, "Test", addr, 1, 1000);
    let mut app = ControlCenterApp::new(bridge.clone());
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_entry(&ctx, &mut app, account, "Notes");
    (bridge, app, ctx, account)
}

async fn use_collaboration_endpoint(bridge: &Bridge, account: Uuid, router: Router) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/drive/v3", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    bridge.engine().set_drive_client(
        account,
        DriveClient::with_base_urls("tok".into(), &base, &base),
    );
}

fn json_response(
    status: StatusCode,
    value: Value,
) -> (StatusCode, [(header::HeaderName, &'static str); 1], String) {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
}

fn click(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    label: &str,
    button: egui::PointerButton,
) {
    let frame = send_frame(ctx, app, Vec::new());
    click_at(
        ctx,
        app,
        text_pos(&frame.shapes, label),
        button,
        egui::Modifiers::NONE,
    );
}

#[derive(Clone, Default)]
struct PendingResponse {
    started: Arc<Notify>,
    release: Arc<Notify>,
}

impl PendingResponse {
    async fn pause(&self) {
        self.started.notify_one();
        self.release.notified().await;
    }

    async fn wait_for_request(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.started.notified())
            .await
            .expect("collaboration request did not arrive");
    }

    fn complete(&self) {
        self.release.notify_one();
    }
}

async fn open_two_items() -> (Bridge, ControlCenterApp, egui::Context, Uuid) {
    open_notes(seed_drive(
        &[
            ("f1", "Notes", "text/plain", "root", b"notes"),
            ("f2", "Draft", "text/plain", "root", b"draft"),
        ],
        1,
        1000,
    ))
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_retains_existing_revisions_after_an_expired_page_and_can_restart() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (bridge, mut app, ctx, account) = open_notes(drive).await;
    let files = Router::new()
        .route("/drive/v3/files/f1", get(|| async {
            json_response(StatusCode::OK, json!({"id": "f1", "name": "Notes", "mimeType": "text/plain", "driveId": "shared-drive"}))
        }))
        .route("/drive/v3/files/f1/revisions", get({
            let calls = Arc::new(AtomicUsize::new(0));
            move |uri: Uri| {
                let calls = Arc::clone(&calls);
                async move {
                    let token = uri.query().unwrap_or_default().split('&').find_map(|pair| pair.strip_prefix("pageToken="));
                    match token {
                        Some("expired") => json_response(StatusCode::BAD_REQUEST, json!({"error": "Page token expired"})),
                        Some("fresh") => json_response(StatusCode::OK, json!({"revisions": [{"id": "older"}]})),
                        None if calls.fetch_add(1, Ordering::SeqCst) == 0 => json_response(StatusCode::OK, json!({"revisions": [{"id": "prior"}], "nextPageToken": "expired"})),
                        None => json_response(StatusCode::OK, json!({"revisions": [{"id": "current", "lastModifyingUser": {"displayName": "Reviewer"}}], "nextPageToken": "fresh"})),
                        Some(_) => json_response(StatusCode::NOT_FOUND, json!({})),
                    }
                }
            }
        }));
    use_collaboration_endpoint(&bridge, account, files).await;

    app.apply_action(UiAction::ExplorerSetViewMode(ExplorerViewMode::Grid));
    click(&ctx, &mut app, "Notes", egui::PointerButton::Secondary);
    click(
        &ctx,
        &mut app,
        "Collaboration",
        egui::PointerButton::Primary,
    );
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "Owned by a shared drive"));
    assert!(has(
        &rendered,
        "Google Drive does not allow sharing this item."
    ));

    for (button, expected) in [
        ("Load Version History", "Revision prior · Date unavailable"),
        ("Load More Versions", "Page token expired"),
        (
            "Restart Version History",
            "Revision current · Date unavailable",
        ),
        ("Load More Versions", "Revision older · Date unavailable"),
    ] {
        click(&ctx, &mut app, button, egui::PointerButton::Primary);
        wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
        let rendered = texts(&ctx, &mut app);
        assert!(has_sub(&rendered, expected), "{button}: {rendered:?}");
        if button == "Load More Versions" && expected == "Page token expired" {
            assert!(has_sub(&rendered, "Revision prior"));
        }
    }
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "Reviewer"));
    assert!(has_sub(&rendered, "Revision current"));
    assert!(!has_sub(&rendered, "Revision prior"));
    assert!(!has_sub(&rendered, "Page token expired"));
    assert!(!has(&rendered, "Load More Versions"));
    click(&ctx, &mut app, "Close", egui::PointerButton::Primary);
    assert!(!has(&texts(&ctx, &mut app), "Version history"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn link_can_be_copied_from_list_menu_without_opening_collaboration() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (_, mut app, ctx, account) = open_notes(drive).await;
    app.apply_action(UiAction::ExplorerSetViewMode(ExplorerViewMode::List));
    click(&ctx, &mut app, "Notes", egui::PointerButton::Secondary);
    let frame = send_frame(&ctx, &mut app, Vec::new());
    let position = text_pos(&frame.shapes, "Copy Drive Link");
    let mut outputs = Vec::new();
    for pressed in [true, false] {
        outputs.push(send_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ));
    }
    let link = "https://drive.google.com/open?id=f1";
    let deadline = Instant::now() + Duration::from_secs(5);
    while !outputs.iter().any(|frame| has_copy_text(frame, link)) {
        assert!(
            Instant::now() < deadline,
            "missing clipboard link: {:?}",
            app.notice
        );
        std::thread::sleep(Duration::from_millis(10));
        outputs = vec![run_frame(&ctx, &mut app, Vec::new())];
    }
    assert!(!app.explorer.is_busy(account));
    assert!(!has(&texts(&ctx, &mut app), "Version history"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_recipients_and_remote_sharing_denial_leave_permissions_untouched() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (bridge, mut app, ctx, account) = open_notes(Arc::clone(&drive)).await;
    let node = eid(&app, account, "Notes");
    app.apply_action(UiAction::ExplorerCollaboration(CollaborationAction::Open(
        node,
    )));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    click(
        &ctx,
        &mut app,
        "Email addresses separated by commas or new lines",
        egui::PointerButton::Primary,
    );
    send_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("bad-address".into())],
    );
    click(
        &ctx,
        &mut app,
        "Confirm and Send",
        egui::PointerButton::Primary,
    );
    assert!(has_sub(
        &texts(&ctx, &mut app),
        "Invalid email address: bad-address"
    ));
    assert!(!app.explorer.is_busy(account));
    assert!(drive.granted_permissions().is_empty());

    assert!(drive.trash("f1"));
    let recipients = InviteRecipients::parse("good@example.test").unwrap();
    assert_eq!(
        bridge
            .explorer_invite(account, node, &recipients, ShareRole::Viewer)
            .unwrap_err(),
        "Google Drive does not allow sharing this item"
    );
    assert!(drive.granted_permissions().is_empty());
}
