use super::{click_label, support};
use eframe::egui;
use opendrive_app::desktop::explorer::{trash::TrashAction, ExplorerScope};
use opendrive_app::desktop::{ControlCenterApp, ExplorerModal, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer};
use std::sync::Arc;
use tokio::task::JoinHandle;
use uuid::Uuid;

pub(super) fn double_click_folder(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    account: Uuid,
    name: &str,
) {
    let frame = support::send_frame(ctx, app, vec![]);
    let parent = support::text_pos(&frame.shapes, name);
    assert!(support::has(&support::collect(&frame.shapes), "Name"));
    click_label(ctx, app, name);
    let selected = support::send_frame(ctx, app, vec![]);
    assert_eq!(support::text_pos(&selected.shapes, name), parent);
    assert!(
        !app.explorer.is_busy(account),
        "one click only selects the folder"
    );
    click_label(ctx, app, name);
}

pub(super) fn right_click_row(ctx: &egui::Context, app: &mut ControlCenterApp, name: &str) {
    let frame = support::send_frame(ctx, app, vec![]);
    support::click_at(
        ctx,
        app,
        support::text_pos(&frame.shapes, name),
        egui::PointerButton::Secondary,
        egui::Modifiers::NONE,
    );
}

async fn fixture() -> (
    Arc<FakeDrive>,
    JoinHandle<()>,
    ControlCenterApp,
    egui::Context,
    Uuid,
) {
    let drive = support::seed_drive(
        &[
            ("active", "Live document", "text/plain", "root", b""),
            ("draft", "Discarded draft", "text/plain", "root", b""),
        ],
        0,
        1024,
    );
    assert!(drive.trash("draft"));
    let (addr, task) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let (bridge, _) = Bridge::new(Settings::default());
    let account = support::add_acct(&bridge, bridge.engine(), "Recovery", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "Live document");
    (drive, task, app, ctx, account)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_listing_failure_can_be_retried_with_refresh() {
    let (drive, task, mut app, ctx, account) = fixture().await;
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    drive.set_forced_error(Some(400));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    let failed = support::texts(&ctx, &mut app);
    assert!(support::has_sub(&failed, "400"));
    assert!(!support::has(&failed, "No items in Trash here."));
    assert!(!support::has(&failed, "Discarded draft"));

    drive.set_forced_error(None);
    click_label(&ctx, &mut app, "Refresh");
    support::wait_until(&ctx, &mut app, idle);
    let recovered = support::texts(&ctx, &mut app);
    assert!(support::has(&recovered, "Discarded draft"));
    assert!(!support::has_sub(&recovered, "400"));
    assert!(!support::has(&recovered, "Live document"));
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restore_rechecks_permissions_changed_after_listing_and_allows_retry() {
    let (drive, task, mut app, ctx, account) = fixture().await;
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Discarded draft"
    ));

    drive.set_trash_capabilities("draft", true, false);
    let restore = UiAction::Trash(TrashAction::Restore("draft".into()));
    app.apply_action(restore.clone());
    support::wait_until(&ctx, &mut app, idle);
    assert!(app
        .notice
        .as_ref()
        .unwrap()
        .message
        .contains("Drive item cannot be restored"));
    assert!(drive.get_file("draft").unwrap().trashed);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Discarded draft"
    ));

    drive.set_trash_capabilities("draft", true, true);
    app.apply_action(restore);
    support::wait_until(&ctx, &mut app, idle);
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("Restored from Google Drive Trash")
    );
    assert!(!drive.get_file("draft").unwrap().trashed);
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "No items in Trash here."
    ));
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_row_menu_and_toolbar_target_the_selected_file_and_require_confirmation() {
    let (drive, task, mut app, ctx, account) = fixture().await;
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    support::wait_until(&ctx, &mut app, idle);
    let name = "Discarded draft";
    right_click_row(&ctx, &mut app, name);
    let mut popup = support::send_frame(&ctx, &mut app, vec![]).shapes;
    popup.reverse();
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&popup, "Delete Permanently"),
        egui::PointerButton::Primary,
        egui::Modifiers::NONE,
    );
    assert!(matches!(
        app.explorer.modal,
        Some(ExplorerModal::TrashDelete(_))
    ));
    assert!(drive.get_file("draft").unwrap().trashed);
    click_label(&ctx, &mut app, "Cancel");

    let row = support::send_frame(&ctx, &mut app, vec![]);
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&row.shapes, name) + egui::vec2(0.0, 100.0),
        egui::PointerButton::Primary,
        egui::Modifiers::NONE,
    );
    assert!(!support::has(&support::texts(&ctx, &mut app), "More"));
    click_label(&ctx, &mut app, "Delete Permanently");
    assert!(app.explorer.modal.is_none());
    click_label(&ctx, &mut app, name);
    click_label(&ctx, &mut app, "Delete Permanently");
    assert!(matches!(
        app.explorer.modal,
        Some(ExplorerModal::TrashDelete(_))
    ));
    assert!(drive.get_file("draft").unwrap().trashed);
    click_label(&ctx, &mut app, "Permanently Delete");
    support::wait_until(&ctx, &mut app, idle);
    assert!(drive.get_file("draft").is_none());
    assert!(drive.get_file("active").is_some());
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_batch_restore_and_delete_keep_the_confirmed_targets() {
    let (drive, task, mut app, ctx, account) = fixture().await;
    drive.add_file(opendrive_fake_drive::FakeFile {
        id: "second".into(),
        name: "Another draft".into(),
        mime_type: "text/plain".into(),
        parents: vec!["root".into()],
        ..Default::default()
    });
    assert!(drive.trash("second"));
    app.apply_action(UiAction::ExplorerSwitchScope(ExplorerScope::Trash));
    let idle = |app: &ControlCenterApp| !app.explorer.is_busy(account);
    support::wait_until(&ctx, &mut app, idle);
    support::tap_key(&ctx, &mut app, egui::Key::A, egui::Modifiers::COMMAND);
    drive.set_trash_capabilities("second", true, false);
    click_label(&ctx, &mut app, "Restore");
    support::wait_until(&ctx, &mut app, idle);
    assert!(!drive.get_file("draft").unwrap().trashed);
    assert!(drive.get_file("second").unwrap().trashed);
    assert!(app
        .notice
        .as_ref()
        .unwrap()
        .message
        .contains("Restored 1 of 2"));

    assert!(drive.trash("draft"));
    click_label(&ctx, &mut app, "Refresh");
    support::wait_until(&ctx, &mut app, idle);
    click_label(&ctx, &mut app, "Another draft");
    let frame = support::send_frame(&ctx, &mut app, vec![]);
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&frame.shapes, "Discarded draft"),
        egui::PointerButton::Primary,
        egui::Modifiers::SHIFT,
    );
    right_click_row(&ctx, &mut app, "Discarded draft");
    let mut popup = support::send_frame(&ctx, &mut app, vec![]).shapes;
    popup.reverse();
    support::click_at(
        &ctx,
        &mut app,
        support::text_pos(&popup, "Delete Permanently"),
        egui::PointerButton::Primary,
        egui::Modifiers::NONE,
    );
    assert!(support::has(
        &support::texts(&ctx, &mut app),
        "Permanently delete 2 items from Google Drive?"
    ));
    app.apply_action(UiAction::Trash(TrashAction::Select(None)));
    click_label(&ctx, &mut app, "Permanently Delete");
    support::wait_until(&ctx, &mut app, idle);
    assert!(drive.get_file("draft").is_none());
    assert!(drive.get_file("second").is_none());
    assert!(drive.get_file("active").is_some());
    task.abort();
}
