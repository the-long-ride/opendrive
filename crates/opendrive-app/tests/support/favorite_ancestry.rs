use super::add_account;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn favorites_reject_invalid_folder_ancestry_and_keep_the_shortcuts() {
    let (bridge, _) = Bridge::new(Settings::default());
    let account = add_account(&bridge, "ancestry", false);
    let drive = Arc::new(FakeDrive::new());
    for (id, parent, mime) in [
        ("cycle-a", "cycle-b", "application/vnd.google-apps.folder"),
        ("cycle-b", "cycle-a", "application/vnd.google-apps.folder"),
        ("non-folder", "root", "text/plain"),
        ("invalid-child", "non-folder", "text/plain"),
    ] {
        drive.add_file(FakeFile {
            id: id.into(),
            name: id.into(),
            mime_type: mime.into(),
            parents: vec![parent.into()],
            ..Default::default()
        });
    }
    drive.add_file(FakeFile {
        id: "parentless".into(),
        name: "Shared parentless folder".into(),
        mime_type: "application/vnd.google-apps.folder".into(),
        ..Default::default()
    });
    drive.mark_shared_with_me("parentless");
    let (addr, server) = FakeDriveServer::start(drive).await;
    bridge.engine().set_drive_client(
        account,
        DriveClient::with_base_urls(
            "fake".into(),
            format!("http://{addr}/drive/v3"),
            format!("http://{addr}/upload/drive/v3"),
        ),
    );
    bridge.explorer_root_node(account).unwrap();
    let engine = bridge.engine();
    let favorites = ["cycle-a", "invalid-child", "parentless"].map(|id| {
        engine
            .store()
            .lock()
            .create_favorite(account, None, id, Some(id))
            .unwrap()
    });
    assert!(bridge
        .explorer_resolve_favorite(account, favorites[0])
        .unwrap_err()
        .contains("Invalid Drive folder ancestry"));
    assert!(bridge
        .explorer_resolve_favorite(account, favorites[1])
        .unwrap_err()
        .contains("no longer available"));
    assert!(engine
        .store()
        .lock()
        .find_by_drive_id(account, "cycle-a")
        .unwrap()
        .is_none());
    let shared = bridge
        .explorer_resolve_favorite(account, favorites[2])
        .unwrap();
    let path = bridge
        .explorer_favorite_breadcrumbs(account, shared.id)
        .unwrap();
    assert_eq!(path[0].1, "Shared with me");
    assert_eq!(path[1], (shared.id, "Shared parentless folder".into()));
    assert_eq!(bridge.explorer_favorites(account).unwrap().len(), 3);
    server.abort();
}
