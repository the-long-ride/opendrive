mod common_auth_helpers;
mod support;

use eframe::egui::{self, Modifiers, PointerButton};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::mount_manager::MountManager;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{
    add_acct, click_at, eid, has, seed_drive, send_frame, text_pos, texts, wait_entry, wait_until,
};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_shows_loading_then_discovers_local_files_in_the_open_folder() {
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
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let mounts = Arc::new(
        MountManager::new(Arc::new(common_auth_helpers::RecordingBackend::default()))
            .with_mount_root(temp.clone()),
    );
    let bridge = bridge.with_mount_manager(Arc::clone(&mounts));
    let account = add_acct(&bridge, &engine, "Alpha", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();

    let home = texts(&ctx, &mut app);
    assert!(has(&home, "Download"));
    assert!(has(&home, "Upload"));
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_entry(&ctx, &mut app, account, "Tools");
    let tools = eid(&app, account, "Tools");

    // Keep the actual listing in flight with a retryable response.
    drive.set_forced_error(Some(429));
    app.apply_action(UiAction::ExplorerNavigateNode(tools));
    let loading = texts(&ctx, &mut app);
    assert!(
        has(&loading, "Loading Drive folder..."),
        "rendered {loading:?}"
    );
    drive.set_forced_error(Some(500));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    // An unrelated job must not turn a failed folder back into a loading state.
    app.explorer.inc_busy(account);
    assert!(has(
        &texts(&ctx, &mut app),
        "Folder unavailable. Click Refresh to retry."
    ));
    app.explorer.dec_busy(account);

    drive.set_forced_error(None);
    app.apply_action(UiAction::ExplorerRefresh);
    wait_entry(&ctx, &mut app, account, "older.exe");
    wait_until(&ctx, &mut app, |_| mounts.is_account_mounted(account));

    std::fs::write(local_folder.join("older.exe"), b"replica").unwrap();
    std::fs::write(local_folder.join("new-installer.exe"), b"installer").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let rows = texts(&ctx, &mut app);
        if has(&rows, "new-installer.exe") {
            assert_eq!(rows.iter().filter(|s| *s == "older.exe").count(), 1);
            assert!(!has(&rows, "Loading Drive folder..."));
            assert!(has(&rows, "Upload to Drive"));
            break;
        }
        assert!(Instant::now() < deadline, "local file never appeared");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    app.apply_action(UiAction::ExplorerNavigateBreadcrumb(0));
    assert!(!has(&texts(&ctx, &mut app), "new-installer.exe"));
    app.apply_action(UiAction::ExplorerNavigateNode(tools));
    wait_entry(&ctx, &mut app, account, "older.exe");
    let deadline = Instant::now() + Duration::from_secs(5);
    let upload_position = loop {
        let frame = send_frame(&ctx, &mut app, Vec::new());
        if has(&support::collect(&frame.shapes), "Upload to Drive") {
            break text_pos(&frame.shapes, "Upload to Drive");
        }
        assert!(Instant::now() < deadline, "local file never reappeared");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    click_at(
        &ctx,
        &mut app,
        upload_position,
        PointerButton::Primary,
        Modifiers::NONE,
    );
    wait_entry(&ctx, &mut app, account, "new-installer.exe");
    assert!(drive
        .list_children("tools")
        .into_iter()
        .any(|file| { file.name == "new-installer.exe" && file.content == b"installer" }));
    drop(app);
    std::thread::spawn(move || mounts.shutdown_all())
        .join()
        .unwrap();
    server.abort();
    std::fs::remove_dir_all(temp).unwrap();
}
