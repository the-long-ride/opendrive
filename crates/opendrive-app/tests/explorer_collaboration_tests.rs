use opendrive_app::runtime::explorer_collaboration::InviteRecipients;
use opendrive_app::runtime::ui::build_bridge_in_dirs;
use opendrive_core::{AppController, Settings, UiLanguage};
use opendrive_drive::ShareRole;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::sync::Arc;
use support::{
    add_acct, click_at, eid, has, has_sub, seed_drive, send_frame, text_pos, texts, wait_entry,
    wait_until,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_shows_history_and_owner_and_copies_cloud_link_and_email() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (addr, _) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let account = add_acct(&bridge, &engine, "Test", addr, 1, 1000);
    let mut app = ControlCenterApp::new(bridge.clone());
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_entry(&ctx, &mut app, account, "Notes");
    let node = eid(&app, account, "Notes");
    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(node)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "Owner"));
    assert!(has(&rendered, &drive.about().email));
    assert!(has(&rendered, "Confirm and Send"));
    assert!(drive.granted_permissions().is_empty());

    app.apply_action(action(CollaborationAction::CopyEmail(0)));
    assert!(has_copy_text(
        &run_frame(&ctx, &mut app, vec![]),
        &drive.about().email
    ));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has_sub(&texts(&ctx, &mut app), "Revision rev-1"));
    app.apply_action(action(CollaborationAction::CopyLink(node)));
    let out = (0..100)
        .map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            run_frame(&ctx, &mut app, vec![])
        })
        .any(|frame| has_copy_text(&frame, "https://drive.google.com/open?id=f1"));
    assert!(out);

    drive.set_permission_result("denied@example.test", false);
    let click = |app: &mut ControlCenterApp, label| {
        let frame = send_frame(&ctx, app, vec![]);
        click_at(
            &ctx,
            app,
            text_pos(&frame.shapes, label),
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
    };
    click(&mut app, "Email addresses separated by commas or new lines");
    send_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text(
            "ok@example.test, denied@example.test, last@example.test".into(),
        )],
    );
    click(&mut app, "Viewer");
    click(&mut app, "Editor");
    assert!(drive.granted_permissions().is_empty());
    click(&mut app, "Confirm and Send");
    app.apply_action(UiAction::ExplorerDismissModal);
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has_sub(&rendered, "ok@example.test · Invitation sent"));
    assert!(has_sub(&rendered, "denied@example.test · Access denied"));
    assert_eq!(
        drive.granted_permissions(),
        vec![
            ("f1".into(), "ok@example.test".into(), "writer".into()),
            ("f1".into(), "last@example.test".into(), "writer".into())
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn collaboration_dialog_uses_the_selected_app_language() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (addr, _) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let settings = Settings {
        ui_language: UiLanguage::Spanish,
        ..Settings::default()
    };
    let (bridge, _) = Bridge::new_with_engine(settings, Arc::clone(&engine), None);
    let account = add_acct(&bridge, &engine, "Test", addr, 1, 1000);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_entry(&ctx, &mut app, account, "Notes");
    let node = eid(&app, account, "Notes");
    app.apply_action(UiAction::ExplorerCollaboration(CollaborationAction::Open(
        node,
    )));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));

    let rendered = texts(&ctx, &mut app);
    for label in [
        "Propietario",
        "Historial de versiones",
        "Compartir con personas",
        "Copiar enlace de Drive",
        "Confirmar y enviar",
        "Lector",
        "Cerrar",
    ] {
        assert!(has(&rendered, label), "missing translated label: {label}");
    }
}

#[test]
fn recipients_accept_bulk_input_and_deduplicate_without_losing_the_original_address() {
    let users =
        InviteRecipients::parse("Alice@example.test, bob+docs@example.test;\nALICE@example.test")
            .unwrap();
    assert_eq!(
        users.as_slice(),
        ["Alice@example.test", "bob+docs@example.test"]
    );
    assert!(InviteRecipients::parse("Alice@example.test, invalid").is_err());
    assert!(InviteRecipients::parse(" ; ").is_err());
}

#[test]
fn recipients_reject_invalid_address_parts_and_cap_unique_invites() {
    let invalid_addresses = [
        "@example.test".into(),
        "a..b@example.test".into(),
        "a(b)@example.test".into(),
        "who@.example.test".into(),
        "who@-example.test".into(),
        "who@example-.test".into(),
        "who@exam_ple.test".into(),
        format!("{}@example.test", "a".repeat(65)),
        format!("who@{}.test", "a".repeat(64)),
        format!("who@{}", [(); 4].map(|()| "a".repeat(63)).join(".")),
    ];
    for address in invalid_addresses {
        assert_eq!(
            InviteRecipients::parse(&address).unwrap_err(),
            format!("Invalid email address: {address}")
        );
    }

    let batch = (0..100)
        .map(|i| format!("person{i}@example.test"))
        .collect::<Vec<_>>();
    let input = batch.join(",");
    assert_eq!(
        InviteRecipients::parse(&format!("{input},PERSON0@example.test"))
            .unwrap()
            .as_slice(),
        batch
    );
    assert_eq!(
        InviteRecipients::parse(&format!("{input},extra@example.test")).unwrap_err(),
        "Enter up to 100 email addresses at a time"
    );
}

#[test]
fn bridge_rejects_unwritable_accounts_and_cross_account_targets_before_drive_access() {
    let bridge = build_bridge_in_dirs(AppController::new(Settings::default()), None, None).unwrap();
    let writable = bridge
        .add_account("One".into(), "one@example.test".into(), "one".into(), false)
        .unwrap()
        .accounts[0]
        .id;
    let second = bridge
        .add_account("Two".into(), "two@example.test".into(), "two".into(), true)
        .unwrap()
        .accounts
        .into_iter()
        .find(|a| a.id != writable)
        .unwrap()
        .id;
    let node = bridge.explorer_root_node(second).unwrap();
    let store = bridge.engine().store();
    let mut file = store.lock().get_node(node as i64).unwrap().unwrap();
    file.id = 0;
    file.parent_id = Some(node as i64);
    file.drive_id = "shared-file".into();
    let item = store.lock().upsert_node(&file).unwrap() as u64;
    assert!(bridge
        .explorer_file_details(writable, item)
        .unwrap_err()
        .contains("account"));
    let recipients = InviteRecipients::parse("someone@example.test").unwrap();
    assert_eq!(
        bridge
            .explorer_invite(second, item, &recipients, ShareRole::Viewer)
            .unwrap_err(),
        "account is read-only"
    );
}

mod common_auth_helpers;
mod support;

use common_auth_helpers::{has_copy_text, run_frame};
use eframe::egui;
use opendrive_app::desktop::explorer::collaboration::CollaborationAction;
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
