mod common_auth_helpers;
#[path = "support/favorite_shortcuts.rs"]
mod favorite_shortcuts;
mod support;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};
use opendrive_app::desktop::explorer::{
    favorites::FavoriteAction, trash::TrashAction, ExplorerScope,
};
use opendrive_app::desktop::{ControlCenterApp, ExplorerModal, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::explorer_trash::TrashMutation;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_creates_nested_favorites_and_navigates_to_the_cloud_target() {
    let drive = support::seed_drive(
        &[
            (
                "projects",
                "Projects",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("item", "Child document", "text/plain", "projects", b"file"),
        ],
        12,
        1024,
    );
    let (addr, task) = FakeDriveServer::start(drive).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(
        &bridge,
        bridge.engine(),
        "Favorites fixture",
        addr,
        12,
        1024,
    );
    bridge
        .controller_handle()
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(account)
        .unwrap()
        .read_only = true;
    let mut app = ControlCenterApp::new(bridge.clone());
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Projects");
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    let create = |app: &mut ControlCenterApp, name| {
        app.apply_action(UiAction::Favorites(FavoriteAction::NewFolder));
        click_label(&ctx, app, "Name");
        support::send_frame(&ctx, app, vec![Event::Text(String::from(name))]);
        click_label(&ctx, app, "Create Folder");
    };
    create(&mut app, "Work");
    let work = bridge.explorer_favorites(account).unwrap()[0].id;
    app.apply_action(UiAction::Favorites(FavoriteAction::Open(work)));
    create(&mut app, "Planning");
    let folders = bridge.explorer_favorites(account).unwrap();
    let planning = folders
        .iter()
        .find(|item| item.name == "Planning")
        .unwrap()
        .id;
    assert_eq!(
        folders
            .iter()
            .find(|item| item.id == planning)
            .unwrap()
            .parent_id,
        Some(work)
    );

    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::MyDrive));
    support::wait_entry(&ctx, &mut app, account, "Projects");
    let target = support::eid(&app, account, "Projects");
    app.apply_action(UiAction::Favorites(FavoriteAction::AddShortcut(target)));
    click_label(&ctx, &mut app, "Favorites");
    click_label(&ctx, &mut app, "Work / Planning");
    click_label(&ctx, &mut app, "Add Shortcut");
    let favorite = bridge
        .explorer_favorites(account)
        .unwrap()
        .into_iter()
        .find(|item| item.target_drive_id.as_deref() == Some("projects"))
        .unwrap();
    assert_eq!(favorite.parent_id, Some(planning));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    app.apply_action(UiAction::Favorites(FavoriteAction::Open(planning)));
    assert!(support::has(&support::texts(&ctx, &mut app), "Projects"));
    app.apply_action(UiAction::Favorites(FavoriteAction::Open(favorite.id)));
    support::wait_entry(&ctx, &mut app, account, "Child document");
    assert_eq!(
        app.explorer.active_session().unwrap().scope,
        ExplorerScope::MyDrive
    );
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn favorite_editors_move_rename_and_remove_only_in_their_account() {
    let (addr, task) = FakeDriveServer::start(support::seed_drive(&[], 0, 1024)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let owner = support::add_acct(&bridge, bridge.engine(), "Owner", addr, 0, 1024);
    let other = support::add_acct(&bridge, bridge.engine(), "Other", addr, 0, 1024);
    let archive = bridge
        .explorer_create_favorite_folder(owner, None, "Archive")
        .unwrap();
    let notes = bridge
        .explorer_create_favorite_folder(owner, Some(archive), "Notes")
        .unwrap();
    let backup = bridge
        .explorer_create_favorite_folder(owner, Some(notes), "Backup")
        .unwrap();
    let ctx = egui::Context::default();
    let mut app = ControlCenterApp::new(bridge.clone());
    let favorite = UiAction::Favorites;
    app.apply_action(UiAction::OpenExplorer(owner.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    support::send_frame(&ctx, &mut app, vec![]);
    let before = support::send_frame(&ctx, &mut app, vec![]);
    let archive_row = support::text_pos(&before.shapes, "Archive");
    click_label(&ctx, &mut app, "Archive");
    let selected = support::send_frame(&ctx, &mut app, vec![]);
    assert_eq!(support::text_pos(&selected.shapes, "Archive"), archive_row);
    assert!(support::has(&support::collect(&selected.shapes), "Type"));
    assert!(!support::has(&support::collect(&selected.shapes), "Notes"));
    support::click_at(
        &ctx,
        &mut app,
        archive_row + egui::vec2(0.0, 100.0),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    let cleared = support::send_frame(&ctx, &mut app, vec![]);
    assert_eq!(support::text_pos(&cleared.shapes, "Archive"), archive_row);
    click_label(&ctx, &mut app, "Open");
    assert!(!support::has(&support::texts(&ctx, &mut app), "Notes"));
    click_label(&ctx, &mut app, "Archive");
    click_label(&ctx, &mut app, "Archive");
    click_label(&ctx, &mut app, "Notes");
    click_label(&ctx, &mut app, "More");
    click_label(&ctx, &mut app, "Rename");
    click_label(&ctx, &mut app, "Notes");
    support::tap_key(&ctx, &mut app, Key::A, Modifiers::COMMAND);
    support::send_frame(&ctx, &mut app, vec![Event::Text("Field notes".into())]);
    click_label(&ctx, &mut app, "Save Name");
    assert!(support::has(&support::texts(&ctx, &mut app), "Field notes"));
    click_label(&ctx, &mut app, "Field notes");
    click_label(&ctx, &mut app, "More");
    click_label(&ctx, &mut app, "Move");
    click_label(&ctx, &mut app, "Archive");
    let menu = support::texts(&ctx, &mut app);
    assert!(!support::has(&menu, "Archive / Field notes"));
    assert!(!support::has(&menu, "Archive / Field notes / Backup"));
    click_label(&ctx, &mut app, "Favorites");
    click_label(&ctx, &mut app, "Move");
    let moved = bridge.explorer_favorites(owner).unwrap();
    assert_eq!(
        moved
            .iter()
            .find(|item| item.id == notes)
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        moved
            .iter()
            .find(|item| item.id == backup)
            .unwrap()
            .parent_id,
        Some(notes)
    );

    app.apply_action(favorite(FavoriteAction::Remove(notes)));
    app.apply_action(UiAction::OpenExplorer(other.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    app.apply_action(favorite(FavoriteAction::Save));
    assert!(app.explorer.modal.is_none());
    assert!(bridge.explorer_favorites(other).unwrap().is_empty());
    assert_eq!(bridge.explorer_favorites(owner).unwrap().len(), 3);

    app.apply_action(UiAction::OpenExplorer(owner.to_string()));
    click_label(&ctx, &mut app, "Root");
    click_label(&ctx, &mut app, "Field notes");
    click_label(&ctx, &mut app, "Open");
    click_label(&ctx, &mut app, "Root");
    app.apply_action(favorite(FavoriteAction::Rename(notes)));
    bridge.explorer_remove_favorite(owner, notes).unwrap();
    click_label(&ctx, &mut app, "Save Name");
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Favorite not found"
    ));
    click_label(&ctx, &mut app, "Cancel");

    app.apply_action(favorite(FavoriteAction::Remove(archive)));
    click_label(&ctx, &mut app, "Remove");
    assert!(bridge.explorer_favorites(owner).unwrap().is_empty());
    assert!(support::has_sub(
        &support::texts(&ctx, &mut app),
        "No favorites here"
    ));
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_browses_folders_restores_files_and_requires_confirmation_for_permanent_delete() {
    let drive = support::seed_drive(
        &[
            (
                "folder",
                "Discarded folder",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("child", "Discarded child", "text/plain", "folder", b"old"),
            ("file", "Restore me", "text/plain", "root", b"old"),
        ],
        12,
        1024,
    );
    assert!(drive.trash("folder"));
    assert!(drive.trash("file"));
    let (addr, task) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Trash fixture", addr, 12, 1024);
    let mut app = ControlCenterApp::new(bridge.clone());
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    support::wait_until(&ctx, &mut app, idle);
    click_label(&ctx, &mut app, "Restore me");
    click_label(&ctx, &mut app, "Restore");
    support::wait_until(&ctx, &mut app, idle);
    assert!(!drive.get_file("file").unwrap().trashed);

    app.apply_action(UiAction::Trash(TrashAction::OpenFolder("folder".into())));
    support::wait_until(&ctx, &mut app, idle);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Discarded child"
    ));
    app.apply_action(UiAction::Trash(TrashAction::Navigate(0)));
    support::wait_until(&ctx, &mut app, idle);
    app.apply_action(UiAction::Trash(TrashAction::ConfirmDelete));
    assert!(drive.get_file("folder").is_some());
    app.apply_action(UiAction::Trash(TrashAction::RequestDelete("folder".into())));
    assert!(matches!(
        app.explorer.modal,
        Some(ExplorerModal::TrashDelete(_))
    ));
    assert!(drive.get_file("folder").is_some());
    app.apply_action(UiAction::ExplorerDismissModal);
    assert!(drive.get_file("folder").is_some());
    app.apply_action(UiAction::Trash(TrashAction::RequestDelete("folder".into())));
    click_label(&ctx, &mut app, "Permanently Delete");
    support::wait_until(&ctx, &mut app, idle);
    assert!(drive.get_file("folder").is_none());
    assert!(drive.get_file("child").is_none());
    bridge
        .controller_handle()
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(account)
        .unwrap()
        .read_only = true;
    assert_eq!(
        bridge
            .change_explorer_trash(account, "file", TrashMutation::DeletePermanently)
            .unwrap_err(),
        "account is read-only"
    );
    assert!(drive.get_file("file").is_some());
    task.abort();
}

fn click_label(ctx: &egui::Context, app: &mut ControlCenterApp, label: &str) {
    support::send_frame(ctx, app, vec![]);
    let mut frame = support::send_frame(ctx, app, vec![]);
    frame.shapes.reverse();
    support::click_at(
        ctx,
        app,
        support::text_pos(&frame.shapes, label),
        PointerButton::Primary,
        Modifiers::NONE,
    );
}
