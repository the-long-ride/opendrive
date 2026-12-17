use super::{click_label, support};
use eframe::egui::{self, Modifiers, PointerButton};
use opendrive_app::desktop::explorer::{favorites::FavoriteAction, ExplorerScope};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::auth_runner::AuthEndpoints;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use std::sync::{Arc, Mutex};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn favorite_selection_supports_group_actions_and_keeps_confirmation_targets() {
    let (addr, task) = FakeDriveServer::start(support::seed_drive(&[], 0, 1024)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Group", addr, 0, 1024);
    for name in ["Alpha", "Beta", "Gamma"] {
        bridge
            .explorer_create_favorite_folder(account, None, name)
            .unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::new(bridge.clone());
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    support::tap_key(&ctx, &mut app, egui::Key::A, Modifiers::COMMAND);
    support::tap_key(&ctx, &mut app, egui::Key::Escape, Modifiers::NONE);
    click_label(&ctx, &mut app, "More");
    assert!(!support::has(&support::texts(&ctx, &mut app), "Move"));

    click_label(&ctx, &mut app, "Alpha");
    let rows = support::send_frame(&ctx, &mut app, vec![]);
    let beta = support::text_pos(&rows.shapes, "Beta");
    support::click_at(
        &ctx,
        &mut app,
        beta,
        PointerButton::Primary,
        Modifiers::CTRL,
    );
    click_label(&ctx, &mut app, "More");
    assert!(!support::has(&support::texts(&ctx, &mut app), "Rename"));
    click_label(&ctx, &mut app, "Move");
    let labels = support::texts(&ctx, &mut app);
    assert!(support::has(&labels, "Move Favorites"));
    click_label(&ctx, &mut app, "Cancel");

    click_label(&ctx, &mut app, "More");
    click_label(&ctx, &mut app, "Remove");
    assert!(support::has_sub(
        &support::texts(&ctx, &mut app),
        "Remove 2 items from Favorites?"
    ));
    assert_eq!(bridge.explorer_favorites(account).unwrap().len(), 3);
    app.apply_action(UiAction::Favorites(FavoriteAction::Select(None)));
    click_label(&ctx, &mut app, "Remove");
    let remaining = bridge.explorer_favorites(account).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].name, "Gamma");
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn favorite_shortcuts_launch_documents_and_open_shared_folders() {
    let drive = support::seed_drive(
        &[
            (
                "brief",
                "Project brief",
                "application/vnd.google-apps.document",
                "root",
                b"",
            ),
            (
                "team",
                "Team folder",
                "application/vnd.google-apps.folder",
                "unavailable-parent",
                b"",
            ),
            ("team-doc", "Team notes", "text/plain", "team", b"notes"),
        ],
        5,
        1024,
    );
    drive.mark_shared_with_me("team");
    let (addr, task) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let dir = tempfile::tempdir().unwrap();
    let mount = dir.path().join("mounted");
    std::fs::create_dir_all(mount.join("Shortcuts")).unwrap();
    let bridge = bridge
        .with_data_dir(dir.path().join("data"))
        .with_mount_manager(Arc::new(
            opendrive_app::runtime::mount_manager::MountManager::new_null().with_mount_root(mount),
        ));
    let account = support::add_acct(&bridge, bridge.engine(), "Shortcuts", addr, 5, 1024);
    tokio::task::block_in_place(|| support::sync_test_mounts(&bridge));
    assert!(bridge.mounts().is_account_mounted(account));
    bridge
        .engine()
        .store()
        .lock()
        .create_favorite(account, None, "Saved team folder", Some("team"))
        .unwrap();
    let launches = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&launches);
    let endpoints = AuthEndpoints {
        item_launcher: Arc::new(move |_, url| {
            capture.lock().unwrap().push(url.to_owned());
            Ok(())
        }),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::with_auth_endpoints(bridge.clone(), endpoints);
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    let switch = UiAction::ExplorerSwitchScope;
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Project brief");
    let frame = support::send_frame(&ctx, &mut app, vec![]);
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&frame.shapes, "Project brief"),
        PointerButton::Secondary,
        Modifiers::NONE,
    );
    click_label(&ctx, &mut app, "Add to Favorites");
    click_label(&ctx, &mut app, "Add Shortcut");
    let shortcut = bridge
        .explorer_favorites(account)
        .unwrap()
        .into_iter()
        .find(|item| item.target_drive_id.as_deref() == Some("brief"))
        .unwrap();

    app.apply_action(switch(ExplorerScope::Favorites));
    support::send_frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Project brief");
    click_label(&ctx, &mut app, "Open");
    support::wait_until(&ctx, &mut app, idle);
    assert_eq!(
        *launches.lock().unwrap(),
        ["https://drive.google.com/open?id=brief"]
    );

    let open = UiAction::Favorites(FavoriteAction::Open(shortcut.id));
    app.apply_action(open.clone());
    app.apply_action(switch(ExplorerScope::MyDrive));
    support::wait_until(&ctx, &mut app, idle);
    assert_eq!(launches.lock().unwrap().len(), 1);
    assert_eq!(
        app.explorer.active_session().unwrap().scope,
        ExplorerScope::MyDrive
    );

    assert!(drive.trash("brief"));
    app.apply_action(switch(ExplorerScope::Favorites));
    app.apply_action(open);
    support::wait_until(&ctx, &mut app, idle);
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("The favorite target is no longer available in Google Drive")
    );
    assert_eq!(launches.lock().unwrap().len(), 1);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Project brief"
    ));

    let frame = support::send_frame(&ctx, &mut app, vec![]);
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&frame.shapes, "Saved team folder"),
        PointerButton::Secondary,
        Modifiers::NONE,
    );
    assert!(support::has(&support::texts(&ctx, &mut app), "Rename"));
    click_label(&ctx, &mut app, "Open");
    support::wait_entry(&ctx, &mut app, account, "Team notes");
    let session = app.explorer.active_session().unwrap();
    assert_eq!(session.scope, ExplorerScope::SharedWithMe);
    assert_eq!(
        session
            .breadcrumbs
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["Shared with me", "Team folder"]
    );
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn duplicate_shortcut_can_be_retried_in_another_favorites_folder() {
    let (addr, task) = FakeDriveServer::start(support::seed_drive(
        &[("notes", "Team notes", "text/plain", "root", b"notes")],
        5,
        1024,
    ))
    .await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Shortcuts", addr, 5, 1024);
    let archive = bridge
        .explorer_create_favorite_folder(account, None, "Archive")
        .unwrap();
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::new(bridge.clone());
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Team notes");
    let node = support::eid(&app, account, "Team notes");
    let shortcut = bridge
        .explorer_add_favorite(account, None, node, "Original shortcut")
        .unwrap();

    app.apply_action(UiAction::Favorites(FavoriteAction::AddShortcut(node)));
    click_label(&ctx, &mut app, "Add Shortcut");
    assert!(support::has_sub(
        &support::texts(&ctx, &mut app),
        "This item is already in that Favorites folder"
    ));
    assert_eq!(bridge.explorer_favorites(account).unwrap().len(), 2);

    click_label(&ctx, &mut app, "Favorites");
    click_label(&ctx, &mut app, "Archive");
    app.apply_action(UiAction::Favorites(FavoriteAction::Save));
    assert!(
        app.explorer.modal.is_none(),
        "current editor: {:?}",
        app.explorer.modal
    );
    let favorites = bridge.explorer_favorites(account).unwrap();
    let original = favorites.iter().find(|item| item.id == shortcut).unwrap();
    assert_eq!(original.name, "Original shortcut");
    assert_eq!(original.parent_id, None);
    let created = favorites
        .iter()
        .find(|item| item.parent_id == Some(archive))
        .unwrap();
    assert_eq!(created.name, "Team notes");
    assert_eq!(created.target_drive_id.as_deref(), Some("notes"));
    task.abort();
}
