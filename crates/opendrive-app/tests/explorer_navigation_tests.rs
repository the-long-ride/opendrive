mod common_auth_helpers;
mod support;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use opendrive_app::desktop::{
    explorer::{favorites::FavoriteAction, ExplorerNavigation as Nav, ExplorerScope},
    ControlCenterApp, UiAction,
};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_fake_drive::{FakeDriveServer, FakeFile};
use std::sync::Arc;

fn send(ctx: &egui::Context, app: &mut ControlCenterApp, event: Event) {
    if let Event::Key { key, modifiers, .. } = event {
        support::send_mods(ctx, app, modifiers, vec![event]);
        let mut release = key_event(key, modifiers);
        if let Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        support::send_mods(ctx, app, Modifiers::NONE, vec![release]);
    } else {
        support::send_frame(ctx, app, vec![event]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_restores_nested_folders_in_trash_and_favorites() {
    let drive = support::seed_drive(
        &[
            (
                "folder",
                "Discarded",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
            ("child", "Discarded child", "text/plain", "folder", b""),
        ],
        0,
        1024,
    );
    assert!(drive.trash("folder"));
    let (addr, server) = FakeDriveServer::start(drive).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Virtual scopes", addr, 0, 1024);
    let parent = bridge
        .explorer_create_favorite_folder(account, None, "Saved")
        .unwrap();
    let child = bridge
        .explorer_create_favorite_folder(account, Some(parent), "Nested saved")
        .unwrap();
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);

    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_until(&ctx, &mut app, idle);
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    let output = support::send_frame(&ctx, &mut app, Vec::new());
    let folder = support::text_pos(&output.shapes, "Discarded");
    support::click_at(
        &ctx,
        &mut app,
        folder,
        PointerButton::Secondary,
        Modifiers::NONE,
    );
    let mut popup = support::send_frame(&ctx, &mut app, Vec::new());
    popup.shapes.reverse();
    let open = support::text_pos(&popup.shapes, "Open");
    support::click_at(
        &ctx,
        &mut app,
        open,
        PointerButton::Primary,
        Modifiers::NONE,
    );
    assert!(support::has(
        &support::wait_until(&ctx, &mut app, idle),
        "Discarded child"
    ));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Up));
    assert!(support::has(
        &support::wait_until(&ctx, &mut app, idle),
        "Discarded"
    ));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Back));
    assert!(support::has(
        &support::wait_until(&ctx, &mut app, idle),
        "Discarded child"
    ));

    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    app.apply_action(UiAction::Favorites(FavoriteAction::Navigate(Some(child))));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Up));
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Nested saved"
    ));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Back));
    assert!(support::has_sub(
        &support::texts(&ctx, &mut app),
        "No favorites here"
    ));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Forward));
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Nested saved"
    ));
    server.abort();
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn alt(key: Key) -> Event {
    key_event(key, Modifiers::ALT)
}

fn mouse(button: PointerButton) -> Event {
    Event::PointerButton {
        pos: Pos2::new(450.0, 380.0),
        button,
        pressed: true,
        modifiers: Modifiers::NONE,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn navigation_restores_folder_and_scope_and_drops_forward_on_a_new_visit() {
    let folder = "application/vnd.google-apps.folder";
    let drive = support::seed_drive(
        &[
            ("alpha", "Alpha", folder, "root", b""),
            ("beta", "Beta", folder, "alpha", b""),
        ],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(drive).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Navigation", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Alpha");

    let location = |app: &ControlCenterApp| {
        let session = app.explorer.active_session().unwrap();
        (session.scope, session.breadcrumbs.last().map(|(id, _)| *id))
    };
    let root = location(&app);
    send(&ctx, &mut app, alt(Key::ArrowUp));
    assert_eq!(location(&app), root);

    let alpha = support::eid(&app, account, "Alpha");
    app.apply_action(UiAction::ExplorerNavigateNode(alpha));
    support::wait_entry(&ctx, &mut app, account, "Beta");
    let beta = support::eid(&app, account, "Beta");
    app.apply_action(UiAction::ExplorerNavigateNode(beta));
    send(&ctx, &mut app, alt(Key::ArrowUp));
    assert_eq!(location(&app).1, Some(alpha));
    send(&ctx, &mut app, mouse(PointerButton::Extra1));
    assert_eq!(location(&app).1, Some(beta));
    send(&ctx, &mut app, alt(Key::ArrowRight));
    assert_eq!(location(&app).1, Some(alpha));
    send(&ctx, &mut app, alt(Key::ArrowLeft));
    assert_eq!(location(&app).1, Some(beta));
    send(&ctx, &mut app, mouse(PointerButton::Extra2));
    assert_eq!(location(&app).1, Some(alpha));

    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Favorites));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Back));
    assert_eq!(location(&app), (ExplorerScope::MyDrive, Some(alpha)));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Forward));
    assert_eq!(location(&app), (ExplorerScope::Favorites, None));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Back));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Up));
    app.apply_action(UiAction::ExplorerNavigate(Nav::Forward));
    assert_eq!(location(&app), root);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn f5_refreshes_the_current_folder_and_respects_open_settings() {
    let drive = support::seed_drive(
        &[("first", "first.txt", "text/plain", "root", b"")],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Refresh key", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "first.txt");

    drive.add_file(FakeFile {
        id: "second".into(),
        name: "second.txt".into(),
        mime_type: "text/plain".into(),
        parents: vec!["root".into()],
        ..Default::default()
    });
    app.apply_action(UiAction::ToggleSettings(Some(true)));
    send(&ctx, &mut app, key_event(Key::F5, Modifiers::NONE));
    assert!(!app.explorer.is_busy(account));
    app.apply_action(UiAction::ToggleSettings(Some(false)));
    send(&ctx, &mut app, key_event(Key::F5, Modifiers::NONE));
    support::wait_entry(&ctx, &mut app, account, "second.txt");
    server.abort();
}
