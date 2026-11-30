mod common_auth_helpers;
mod support;

use axum::{extract::State, routing::post, Router};
use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::{AppCommand, Settings};
use opendrive_drive::DriveClient;
use opendrive_fake_drive::FakeDriveServer;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn labels(ctx: &egui::Context, app: &mut ControlCenterApp) -> Vec<String> {
    let mut frame = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1420.0, 820.0))),
            ..Default::default()
        },
        |ui| app.render_root(ui),
    );
    frame.textures_delta.clear();
    support::collect(&frame.shapes)
}

fn wait_for(ctx: &egui::Context, app: &mut ControlCenterApp, expected: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = labels(ctx, app);
        if support::has(&frame, expected) {
            return frame;
        }
        assert!(Instant::now() < deadline, "missing {expected:?}: {frame:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inspector_clears_multi_selection_and_returns_to_the_open_folder() {
    let drive = support::seed_drive(
        &[
            (
                "folder",
                "Projects",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("first", "first.txt", "text/plain", "folder", b"First draft"),
            (
                "second",
                "second.txt",
                "text/plain",
                "folder",
                b"Second draft",
            ),
        ],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(drive).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Selection", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Projects");
    assert!(support::has(
        &labels(&ctx, &mut app),
        "Select a file or folder."
    ));

    let folder = support::eid(&app, account, "Projects");
    app.apply_action(UiAction::ExplorerNavigateNode(folder));
    support::wait_entry(&ctx, &mut app, account, "first.txt");
    let inspected_folder = wait_for(&ctx, &mut app, "Metadata");
    assert!(support::inspector::has_inspector_name(
        &inspected_folder,
        "Projects"
    ));
    assert!(support::has(&inspected_folder, "Preview unavailable"));

    let first = support::eid(&app, account, "first.txt");
    let second = support::eid(&app, account, "second.txt");
    app.apply_action(UiAction::ExplorerSelectEntry(Some(first)));
    wait_for(&ctx, &mut app, "First draft");
    app.apply_action(UiAction::ExplorerToggleSelect(second));
    let multi_selection = wait_for(&ctx, &mut app, "Select a file or folder.");
    assert!(!support::inspector::has_inspector_name(
        &multi_selection,
        "Projects"
    ));
    assert!(!support::inspector::has_inspector_name(
        &multi_selection,
        "first.txt"
    ));
    for stale in ["Metadata", "First draft", "Recent activity"] {
        assert!(!support::has(&multi_selection, stale), "{stale}");
    }

    app.apply_action(UiAction::ExplorerToggleSelect(first));
    let remaining = wait_for(&ctx, &mut app, "Second draft");
    assert!(support::inspector::has_inspector_name(
        &remaining,
        "second.txt"
    ));
    assert!(!support::has(&remaining, "First draft"));
    app.apply_action(UiAction::ExplorerSelectEntry(None));
    let inspected_folder = wait_for(&ctx, &mut app, "Metadata");
    assert!(support::inspector::has_inspector_name(
        &inspected_folder,
        "Projects"
    ));
    assert!(!support::has(&inspected_folder, "Second draft"));
    app.apply_action(UiAction::ExplorerNavigateBreadcrumb(0));
    let root = wait_for(&ctx, &mut app, "Select a file or folder.");
    assert!(!support::inspector::has_inspector_name(&root, "Projects"));
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inspector_shows_metadata_failure_without_stale_content_and_recovers_on_refresh() {
    let drive = support::seed_drive(
        &[
            ("first", "first.txt", "text/plain", "root", b"Old preview"),
            (
                "second",
                "second.txt",
                "text/plain",
                "root",
                b"Recovered preview",
            ),
        ],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Recovery", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "second.txt");
    let first = support::eid(&app, account, "first.txt");
    let second = support::eid(&app, account, "second.txt");
    app.apply_action(UiAction::ExplorerSelectEntry(Some(first)));
    wait_for(&ctx, &mut app, "Old preview");

    drive.set_forced_error(Some(404));
    app.apply_action(UiAction::ExplorerSelectEntry(Some(second)));
    let failed = wait_for(&ctx, &mut app, "not found");
    assert!(support::has(&failed, "second.txt"));
    assert!(!support::inspector::has_inspector_name(
        &failed,
        "first.txt"
    ));
    assert!(!support::has(&failed, "Old preview"));
    assert!(!support::has(&failed, "Recent activity"));

    drive.set_forced_error(None);
    app.apply_action(UiAction::ExplorerRefresh);
    let recovered = wait_for(&ctx, &mut app, "Recovered preview");
    assert!(support::inspector::has_inspector_name(
        &recovered,
        "second.txt"
    ));
    assert!(!support::has(&recovered, "not found"));
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activity_consent_and_results_are_scoped_to_the_active_account() {
    let drive = support::seed_drive(
        &[("shared", "shared.txt", "text/plain", "root", b"Shared note")],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(drive).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/activity", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let activity_router = Router::new()
        .route("/activity", post(record_activity))
        .with_state(Arc::clone(&requests));
    let activity_server = tokio::spawn(async move {
        axum::serve(listener, activity_router).await.unwrap();
    });

    let (bridge, _) = Bridge::new(Settings::default());
    let engine = bridge.engine();
    let granted = support::add_acct(&bridge, engine, "Granted", addr, 0, 1024);
    let ungranted = support::add_acct(&bridge, engine, "Ungranted", addr, 0, 1024);
    let base = format!("http://{addr}/drive/v3");
    for (account, token) in [(granted, "granted"), (ungranted, "ungranted")] {
        engine.set_drive_client(
            account,
            DriveClient::with_base_urls(token.into(), &base, &base)
                .with_activity_endpoint(&endpoint),
        );
    }
    let mut settings = bridge.state_snapshot().settings;
    settings.explorer_activity_accounts.insert(granted);
    bridge.handle_blocking(AppCommand::UpdateSettings(settings));
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();

    for (account, expected) in [
        (granted, "Item: Account-only history"),
        (ungranted, "Authorize Drive Activity"),
        (granted, "Item: Account-only history"),
    ] {
        app.apply_action(UiAction::ExplorerSelectAccount(account.to_string()));
        support::wait_entry(&ctx, &mut app, account, "shared.txt");
        let item = support::eid(&app, account, "shared.txt");
        app.apply_action(UiAction::ExplorerSelectEntry(Some(item)));
        let frame = wait_for(&ctx, &mut app, expected);
        assert!(support::inspector::has_inspector_name(&frame, "shared.txt"));
        assert_eq!(
            support::has(&frame, "Item: Account-only history"),
            account == granted
        );
        assert_eq!(
            support::has(&frame, "Authorize Drive Activity"),
            account == ungranted
        );
    }
    assert_eq!(
        *requests.lock().unwrap(),
        ["Bearer granted", "Bearer granted"]
    );
    activity_server.abort();
    server.abort();
}

async fn record_activity(
    State(requests): State<Arc<Mutex<Vec<String>>>>,
    headers: axum::http::HeaderMap,
    body: String,
) -> String {
    let query: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(query["itemName"], "items/shared");
    assert!(query.get("ancestorName").is_none());
    let token = headers[axum::http::header::AUTHORIZATION].to_str().unwrap();
    requests.lock().unwrap().push(token.to_owned());
    json!({"activities": [{
        "primaryActionDetail": {"rename": {}},
        "targets": [{"driveItem": {"title": "Account-only history"}}]
    }]})
    .to_string()
}
