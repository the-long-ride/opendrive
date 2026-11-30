mod common_auth_helpers;
mod support;
#[path = "support/trash_failures.rs"]
mod trash_failures;

use axum::extract::State;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{routing::get, Router};
use eframe::egui::{self, Modifiers, PointerButton};
use opendrive_app::desktop::explorer::{trash::TrashAction, ExplorerScope};
use opendrive_app::desktop::{ControlCenterApp, ExplorerModal, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use url::form_urlencoded;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_distinguishes_partial_restore_from_inherited_trash_and_honors_capabilities() {
    let drive = support::seed_drive(
        &[
            (
                "parent",
                "Trashed project",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("child", "Explicit draft", "text/plain", "parent", b"draft"),
            ("locked", "Locked document", "text/plain", "parent", b"doc"),
        ],
        8,
        1024,
    );
    assert!(drive.trash("child"));
    assert!(drive.trash("parent"));
    drive.set_trash_capabilities("locked", false, false);
    let (addr, task) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Trash", addr, 8, 1024);
    let reader = support::add_acct(&bridge, bridge.engine(), "Reader", addr, 8, 1024);
    bridge
        .controller_handle()
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(reader)
        .unwrap()
        .read_only = true;
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    let trash = UiAction::Trash;
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    trash_failures::double_click_folder(&ctx, &mut app, account, "Trashed project");
    support::wait_until(&ctx, &mut app, idle);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Locked document"
    ));

    app.apply_action(trash(TrashAction::RequestDelete("locked".into())));
    assert!(app.explorer.modal.is_none());
    app.apply_action(trash(TrashAction::Restore("locked".into())));
    assert!(idle(&app));
    app.apply_action(trash(TrashAction::Restore("child".into())));
    support::wait_until(&ctx, &mut app, idle);
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("Restore the parent folder to finish restoring this item")
    );
    assert!(!drive.get_file("child").unwrap().trashed);
    assert!(drive.get_file("parent").unwrap().trashed);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Explicit draft"
    ));
    app.apply_action(trash(TrashAction::Restore("child".into())));
    assert!(idle(&app));

    app.apply_action(trash(TrashAction::RequestDelete("child".into())));
    assert!(matches!(
        app.explorer.modal,
        Some(ExplorerModal::TrashDelete(_))
    ));
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "This action cannot be undone."
    ));
    click_label(&ctx, &mut app, "Cancel");
    app.apply_action(trash(TrashAction::ConfirmDelete));
    assert!(idle(&app));
    assert!(drive.get_file("child").is_some());
    click_label(&ctx, &mut app, "Root");
    support::wait_until(&ctx, &mut app, idle);
    assert!(!support::has(
        &support::texts(&ctx, &mut app),
        "Explicit draft"
    ));

    app.apply_action(UiAction::OpenExplorer(reader.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(reader));
    let displayed = support::texts(&ctx, &mut app);
    assert!(support::has(&displayed, "Trashed project"));
    assert!(!support::has(&displayed, "Restore"));
    assert!(!support::has(&displayed, "Delete Permanently"));
    app.apply_action(trash(TrashAction::Restore("parent".into())));
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("account is read-only")
    );
    assert!(drive.get_file("parent").unwrap().trashed);
    trash_failures::right_click_row(&ctx, &mut app, "Trashed project");
    click_label(&ctx, &mut app, "Open");
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(reader));
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Locked document"
    ));
    task.abort();
}

type PageRequests = Arc<Mutex<Vec<Option<String>>>>;

async fn scripted_trash(State(requests): State<PageRequests>, uri: Uri) -> Response {
    let query = form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes());
    if !query
        .clone()
        .any(|(key, value)| key == "q" && value == "trashed = true")
    {
        return drive_page(json!({"files": []}));
    }
    let cursor = query
        .filter(|(key, _)| key == "pageToken")
        .map(|(_, value)| value.into_owned())
        .next();
    let mut requests = requests.lock().unwrap();
    requests.push(cursor.clone());
    match cursor.as_deref() {
        None if requests.len() == 1 => drive_page(json!({"nextPageToken": "expired", "files": []})),
        Some("expired") => (StatusCode::BAD_REQUEST, "Invalid page token").into_response(),
        None => drive_page(json!({
            "nextPageToken": "active",
            "files": [trashed_item("first", "First result")],
        })),
        Some("active") => drive_page(json!({
            "files": [
                trashed_item("first", "First result"),
                trashed_item("second", "Second result"),
            ],
        })),
        Some(_) => StatusCode::BAD_REQUEST.into_response(),
    }
}

fn drive_page(body: Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn trashed_item(id: &str, name: &str) -> Value {
    json!({
        "id": id, "name": name, "mimeType": "text/plain",
        "trashed": true, "explicitlyTrashed": true,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_restarts_from_the_first_page_after_drive_rejects_a_cursor() {
    let requests = PageRequests::default();
    let router = Router::new()
        .route("/drive/v3/files", get(scripted_trash))
        .with_state(Arc::clone(&requests));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Pagination", addr, 0, 1024);
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::new(bridge);
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    let displayed = support::texts(&ctx, &mut app);
    assert!(support::has(
        &displayed,
        "Load more to continue browsing Trash."
    ));
    click_label(&ctx, &mut app, "Load More");
    support::wait_until(&ctx, &mut app, idle);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "First result"
    ));

    click_label(&ctx, &mut app, "Load More");
    support::wait_until(&ctx, &mut app, idle);
    let displayed = support::texts(&ctx, &mut app);
    assert_eq!(
        displayed
            .iter()
            .filter(|text| *text == "First result")
            .count(),
        1
    );
    assert!(support::has(&displayed, "Second result"));
    assert!(!support::has(&displayed, "Load More"));
    app.apply_action(UiAction::Trash(TrashAction::LoadMore));
    assert!(idle(&app));
    assert_eq!(
        *requests.lock().unwrap(),
        [None, Some("expired".into()), None, Some("active".into())]
    );
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switching_accounts_clears_trash_confirmation_and_retains_folder_navigation() {
    let owner_drive = support::seed_drive(
        &[
            (
                "project",
                "Discarded project",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("same-id", "Owner draft", "text/plain", "project", b""),
        ],
        0,
        1024,
    );
    let other_drive = support::seed_drive(
        &[("same-id", "Other draft", "text/plain", "root", b"")],
        0,
        1024,
    );
    assert!(owner_drive.trash("project"));
    assert!(other_drive.trash("same-id"));
    let (owner_addr, owner_task) = FakeDriveServer::start(Arc::clone(&owner_drive)).await;
    let (other_addr, other_task) = FakeDriveServer::start(Arc::clone(&other_drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let owner = support::add_acct(&bridge, bridge.engine(), "Owner", owner_addr, 0, 1024);
    let other = support::add_acct(&bridge, bridge.engine(), "Other", other_addr, 0, 1024);
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::new(bridge);

    app.apply_action(UiAction::OpenExplorer(owner.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(owner));
    app.apply_action(UiAction::Trash(TrashAction::OpenFolder("project".into())));
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(owner));
    app.apply_action(UiAction::Trash(TrashAction::RequestDelete(
        "same-id".into(),
    )));
    assert!(matches!(
        app.explorer.modal,
        Some(ExplorerModal::TrashDelete(_))
    ));

    app.apply_action(UiAction::OpenExplorer(other.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(other));
    assert!(app.explorer.modal.is_none());
    assert!(support::has(&support::texts(&ctx, &mut app), "Other draft"));
    app.apply_action(UiAction::Trash(TrashAction::ConfirmDelete));
    assert!(!app.explorer.is_busy(other));

    app.apply_action(UiAction::OpenExplorer(owner.to_string()));
    support::wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(owner));
    let displayed = support::texts(&ctx, &mut app);
    assert!(support::has(&displayed, "Discarded project"));
    assert!(support::has(&displayed, "Owner draft"));
    assert!(!support::has(&displayed, "Other draft"));
    assert!(owner_drive.get_file("same-id").is_some());
    assert!(other_drive.get_file("same-id").is_some());
    owner_task.abort();
    other_task.abort();
}

fn click_label(ctx: &egui::Context, app: &mut ControlCenterApp, label: &str) {
    support::send_frame(ctx, app, vec![]);
    let frame = support::send_frame(ctx, app, vec![]);
    support::click_at(
        ctx,
        app,
        support::text_pos(&frame.shapes, label),
        PointerButton::Primary,
        Modifiers::NONE,
    );
}
