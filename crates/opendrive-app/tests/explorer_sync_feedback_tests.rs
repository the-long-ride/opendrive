mod common_auth_helpers;
mod support;

use eframe::egui;
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::mount_manager::MountManager;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{add_acct, eid, has, seed_drive, texts};
use uuid::Uuid;

#[track_caller]
fn wait_for(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    stage: &str,
    ready: impl Fn(&ControlCenterApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = texts(ctx, app);
        if ready(app) {
            return;
        }
        assert!(Instant::now() < deadline, "{stage}: {:?}", app.notice);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_for_entry(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    account_id: Uuid,
    entry_name: &str,
) {
    wait_for(ctx, app, entry_name, |app| {
        !app.explorer.is_busy(account_id)
            && app
                .explorer
                .sessions
                .get(&account_id)
                .is_some_and(|s| s.loaded && s.entries.iter().any(|e| e.name == entry_name))
    });
}

#[test]
fn explorer_shows_loading_then_discovers_local_files_in_the_open_folder() {
    let temp = std::env::temp_dir().join(format!("od-local-feedback-{}", Uuid::new_v4()));
    let local_folder = temp.join("Alpha").join("Tools");
    std::fs::create_dir_all(&local_folder).unwrap();
    let drive = seed_drive(
        &[
            (
                "tools",
                "Tools",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            (
                "old",
                "older.exe",
                "application/octet-stream",
                "tools",
                b"old",
            ),
        ],
        0,
        1024,
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (addr, server) = rt.block_on(FakeDriveServer::start(Arc::clone(&drive)));
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let mounts = Arc::new(
        MountManager::new(Arc::new(common_auth_helpers::RecordingBackend::default()))
            .with_mount_root(temp.clone()),
    );
    let bridge = bridge.with_mount_manager(Arc::clone(&mounts));
    let account = add_acct(&bridge, &engine, "Alpha", addr, 0, 1024);
    // Complete mounting before any Explorer listing or fault injection.
    mounts
        .sync_now(&bridge.controller_handle(), &engine, bridge.secrets())
        .unwrap();
    assert!(mounts.is_account_mounted(account));
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();

    let home = texts(&ctx, &mut app);
    assert!(has(&home, "Download"));
    assert!(has(&home, "Upload"));
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_for_entry(&ctx, &mut app, account, "Tools");
    let tools = eid(&app, account, "Tools");

    // Keep the actual listing in flight with a retryable response.
    drive.set_forced_error(Some(429));
    app.apply_action(UiAction::ExplorerNavigateNode(tools));
    let loading = texts(&ctx, &mut app);
    assert!(
        has(&loading, "Loading Drive folder..."),
        "rendered {loading:?}"
    );
    drive.set_forced_error(Some(403));
    wait_for(&ctx, &mut app, "failed folder listing", |app| {
        !app.explorer.is_busy(account)
    });
    // An unrelated job must not turn a failed folder back into a loading state.
    app.explorer.inc_busy(account);
    assert!(has(
        &texts(&ctx, &mut app),
        "Folder unavailable. Click Refresh to retry."
    ));
    app.explorer.dec_busy(account);

    drive.set_forced_error(None);
    app.apply_action(UiAction::ExplorerRefresh);
    wait_for_entry(&ctx, &mut app, account, "older.exe");

    std::fs::write(local_folder.join("older.exe"), b"replica").unwrap();
    std::fs::write(local_folder.join("new-installer.exe"), b"installer").unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let rows = texts(&ctx, &mut app);
        if has(&rows, "new-installer.exe") {
            assert_eq!(rows.iter().filter(|s| *s == "older.exe").count(), 1);
            assert!(!has(&rows, "Loading Drive folder..."));
            assert!(has(&rows, "Upload to Drive"));
            break;
        }
        assert!(Instant::now() < deadline, "local file never appeared");
        std::thread::sleep(Duration::from_millis(20));
    }

    app.apply_action(UiAction::ExplorerNavigateBreadcrumb(0));
    assert!(!has(&texts(&ctx, &mut app), "new-installer.exe"));
    wait_for_entry(&ctx, &mut app, account, "Tools");
    app.apply_action(UiAction::ExplorerNavigateNode(tools));
    wait_for_entry(&ctx, &mut app, account, "older.exe");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let rows = texts(&ctx, &mut app);
        if !app.explorer.is_busy(account) && has(&rows, "Upload to Drive") {
            break;
        }
        assert!(Instant::now() < deadline, "local file never reappeared");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Dispatch the rendered control's action without relying on pixel positions.
    let upload = UiAction::ExplorerUploadLocalFile("new-installer.exe".into());
    app.apply_action(upload);
    wait_for_entry(&ctx, &mut app, account, "new-installer.exe");
    assert!(drive
        .list_children("tools")
        .into_iter()
        .any(|file| { file.name == "new-installer.exe" && file.content == b"installer" }));
    drop(app);
    mounts.shutdown_all();
    server.abort();
    std::fs::remove_dir_all(temp).unwrap();
}
