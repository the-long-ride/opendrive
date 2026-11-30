use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::Store;
use opendrive_sync::{SyncEngine, SyncError};
use std::sync::Arc;
use uuid::Uuid;

#[tokio::test]
async fn selected_clear_preserves_a_replica_when_remote_presence_cannot_be_verified() {
    check_selected_clear(false).await;
}

#[tokio::test]
async fn selected_clear_uploads_a_local_truncation_before_removing_the_replica() {
    check_selected_clear(true).await;
}

async fn check_selected_clear(truncate: bool) {
    let drive = Arc::new(FakeDrive::new());
    drive.add_file(FakeFile {
        id: "selected".into(),
        name: "selected.txt".into(),
        mime_type: "text/plain".into(),
        content: b"contents".to_vec(),
        size: 8,
        parents: vec!["root".into()],
        ..Default::default()
    });
    let (address, service) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let directory = std::env::temp_dir().join(format!("od-selection-{}", Uuid::new_v4()));
    let mounted = directory.join("drive");
    std::fs::create_dir_all(&mounted).unwrap();
    let engine = SyncEngine::new(Store::open_in_memory().unwrap());
    let account = Uuid::new_v4();
    engine.set_drive_client(
        account,
        DriveClient::with_base_urls(
            "test".into(),
            format!("http://{address}/drive/v3"),
            format!("http://{address}/upload/drive/v3"),
        ),
    );
    let root = engine.seed_root_account(account, "Drive").unwrap();
    engine.hydrate_folder(account, root).await.unwrap();
    let node = engine.resolve_remote_path(root, "selected.txt").unwrap();
    engine
        .sync_down_node(account, root, node, Some(&mounted), &directory)
        .await
        .unwrap();
    let local = mounted.join("selected.txt");
    assert_eq!(std::fs::read(&local).unwrap(), b"contents");

    if truncate {
        std::fs::write(&local, []).unwrap();
        engine
            .sync_selected_node(account, root, node, Some(&mounted), true)
            .await
            .unwrap();
        assert!(drive.get_file("selected").unwrap().content.is_empty());
        assert!(!local.exists());
    } else {
        assert!(drive.trash("selected"));
        assert!(matches!(
            engine
                .sync_selected_node(account, root, node, Some(&mounted), true)
                .await,
            Err(SyncError::NotFound)
        ));
        assert_eq!(std::fs::read(&local).unwrap(), b"contents");
        assert!(!engine.get_node(node).unwrap().unwrap().trashed);
    }

    service.abort();
    std::fs::remove_dir_all(directory).unwrap();
}
